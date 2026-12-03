//! `ChatMedia`: pictures and animated GIFs shown inside chat messages:
//! downloaded off-thread, decoded, cached (newest 80).
#![allow(dead_code)]

use super::gif;
use super::net;
use horizon_client::native_ui::Image;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

/// A picture is shrunk to this width when it is wider.
const MAX_WIDTH: u32 = 640;

/// One picture: a single frame, or the frames of a GIF with their delays.
pub struct Media {
    pub frames: Vec<Arc<Image>>,
    pub delays: Vec<u32>,
    pub failed: bool,
    pub width: u32,
    pub height: u32,
    total: u32,
}

impl Media {
    fn failed() -> Media {
        Media { frames: Vec::new(), delays: Vec::new(), failed: true, width: 0, height: 0, total: 0 }
    }

    /// The frame showing at `now_ms`.
    pub fn frame(&self, now_ms: f64) -> Option<&Arc<Image>> {
        if self.frames.len() <= 1 || self.total == 0 {
            return self.frames.first();
        }
        let mut t = (now_ms as u64 % u64::from(self.total)) as i64;
        for (i, d) in self.delays.iter().enumerate() {
            t -= i64::from(*d);
            if t < 0 {
                return self.frames.get(i);
            }
        }
        self.frames.first()
    }

    pub fn animated(&self) -> bool {
        self.frames.len() > 1
    }
}

enum Slot {
    Loading,
    Ready(Arc<Media>),
}

#[derive(Default)]
struct Cache {
    generation: u64,
    map: HashMap<String, Slot>,
    order: VecDeque<String>,
    locals: HashMap<String, Arc<Media>>,
}

fn cache() -> MutexGuard<'static, Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    let mut cache = CACHE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    let generation = net::generation();
    if cache.generation != generation {
        *cache = Cache { generation, ..Default::default() };
    }
    cache
}

pub fn relay_path(url: &str) -> Option<&str> {
    let path = if url.starts_with('/') {
        url
    } else {
        let (_, after_scheme) = url.split_once("://")?;
        &after_scheme[after_scheme.find('/')?..]
    };
    let path = path.split(['?', '#']).next()?;
    let (thread, file) = path.strip_prefix("/v1/mod/relay-media/")?.split_once('/')?;
    let (id, ext) = file.split_once('.')?;
    (!thread.is_empty()
        && thread.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        && !id.is_empty()
        && id.bytes().all(|b| b.is_ascii_digit())
        && matches!(ext, "png" | "jpg" | "jpeg" | "gif")).then_some(path)
}

static IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);
static DISK_WRITES: AtomicUsize = AtomicUsize::new(0);
const MAX_DISK_FILES: usize = 250;

fn media_dir() -> Option<std::path::PathBuf> {
    if cfg!(test) {
        return None;
    }
    super::game_dir().map(|d| d.join(".native").join("relay-media"))
}

fn normalize_target(url: &str, api: &str) -> String {
    let mut target = url.to_owned();
    if public_host(url).is_some_and(|host| host.ends_with(".giphy.com")) {
        target = target.replace("/giphy.gif", "/200w.gif");
    }
    if target.starts_with('/') && !api.is_empty() {
        target = format!("{}{target}", api.trim_end_matches('/'));
    }
    target
}

fn disk_file(target: &str) -> Option<std::path::PathBuf> {
    use sha2::{Digest, Sha256};
    let dir = media_dir()?;
    let hash = format!("{:x}", Sha256::digest(target.as_bytes()));
    Some(dir.join(format!("{hash}.bin")))
}

fn read_disk(target: &str) -> Option<Vec<u8>> {
    let path = disk_file(target)?;
    let meta = std::fs::metadata(&path).ok()?;
    if meta.len() == 0 || meta.len() > 10 * 1024 * 1024 {
        return None;
    }
    std::fs::read(&path).ok()
}

fn write_disk(target: &str, bytes: &[u8]) {
    if bytes.is_empty() || bytes.len() > 10 * 1024 * 1024 {
        return;
    }
    let Some(path) = disk_file(target) else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = path.with_extension("bin.tmp");
    if std::fs::write(&tmp, bytes).is_ok() && std::fs::rename(&tmp, &path).is_ok() {
        if DISK_WRITES.fetch_add(1, Ordering::Relaxed).is_multiple_of(20)
            && let Some(dir) = path.parent()
        {
            prune_disk(dir);
        }
    } else {
        let _ = std::fs::remove_file(&tmp);
    }
}

fn prune_disk(dir: &std::path::Path) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(std::time::SystemTime, std::path::PathBuf)> = rd
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension().and_then(|s| s.to_str()) != Some("bin") {
                return None;
            }
            let t = e.metadata().ok()?.modified().unwrap_or(std::time::SystemTime::UNIX_EPOCH);
            Some((t, p))
        })
        .collect();
    if files.len() <= MAX_DISK_FILES {
        return;
    }
    files.sort_by_key(|(t, _)| *t);
    for (_, p) in files.iter().take(files.len() - MAX_DISK_FILES) {
        let _ = std::fs::remove_file(p);
    }
}

fn is_gif(bytes: &[u8]) -> bool {
    bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")
}

/// Reuse an acknowledged upload under its final message URL for this account.
pub fn remember(url: &str, local_key: &str, generation: u64, bytes: &[u8]) {
    if relay_path(url).is_none() || is_gif(bytes) || net::generation() != generation {
        return;
    }
    let media = local(local_key).unwrap_or_else(|| Arc::new(decode(bytes)));
    let mut c = cache();
    if !media.failed && c.generation == generation {
        if !c.map.contains_key(url) {
            reserve(&mut c, url);
        }
        c.map.insert(url.to_owned(), Slot::Ready(media));
    }
}

fn public_host(url: &str) -> Option<&str> {
    let authority = url.strip_prefix("https://")?.split(['/', '?', '#']).next()?;
    (!authority.contains('@')).then_some(authority)
}

/// Only Native uploads and Giphy are ever fetched.
pub fn allowed(url: &str, api: &str) -> bool {
    if relay_path(url).is_some() || url.starts_with("/v1/social/media/") {
        return net::api_allowed(api);
    }
    let api = api.trim_end_matches('/');
    (net::api_allowed(api) && url.strip_prefix(api).is_some_and(|rest| rest.starts_with('/')))
        || public_host(url).is_some_and(|host| host.ends_with(".giphy.com") || host.ends_with(".nativelaunch.net"))
}

fn decode(bytes: &[u8]) -> Media {
    let shrink = |img: Arc<Image>| -> Arc<Image> {
        if img.width > MAX_WIDTH { img.scaled(MAX_WIDTH, (img.height * MAX_WIDTH / img.width.max(1)).max(1)) } else { img }
    };
    if let Some(g) = gif::decode(bytes) {
        let frames: Vec<Arc<Image>> = g.frames.iter().map(|(px, _)| shrink(Image::new(g.width, g.height, px.clone()))).collect();
        let delays: Vec<u32> = g.frames.iter().map(|f| f.1).collect();
        let (width, height) = frames.first().map_or((0, 0), |f| (f.width, f.height));
        let total = delays.iter().sum();
        return Media { frames, delays, failed: false, width, height, total };
    }
    match Image::decode(bytes) {
        Some(img) => {
            let img = shrink(img);
            Media { width: img.width, height: img.height, frames: vec![img], delays: vec![0], failed: false, total: 0 }
        }
        None => Media::failed(),
    }
}

/// A picture the player just pasted, shown while it uploads.
pub fn put_local(key: &str, bytes: Vec<u8>) {
    let key = key.to_owned();
    let generation = net::generation();
    let _ = std::thread::Builder::new().name("Native media".into()).spawn(move || {
        let media = decode(&bytes);
        let mut cache = cache();
        if cache.generation != generation {
            return;
        }
        if cache.locals.len() >= 16 {
            cache.locals.clear();
        }
        cache.locals.insert(key, Arc::new(media));
    });
}

pub fn local(key: &str) -> Option<Arc<Media>> {
    cache().locals.get(key).cloned()
}

/// The picture for a URL if it is already cached (or loading); never starts a download.
pub fn peek(url: &str) -> Option<Arc<Media>> {
    match cache().map.get(url) {
        Some(Slot::Ready(m)) => Some(m.clone()),
        _ => None,
    }
}

fn reserve(cache: &mut Cache, url: &str) {
    while cache.order.len() >= 80 {
        if let Some(old) = cache.order.pop_front() {
            cache.map.remove(&old);
        }
    }
    cache.map.insert(url.to_owned(), Slot::Loading);
    cache.order.push_back(url.to_owned());
}

/// The picture for a URL; `None` while it loads (the first call starts it). Never blocks.
pub fn get(url: &str, api: &str) -> Option<Arc<Media>> {
    let mut c = cache();
    match c.map.get(url) {
        Some(Slot::Ready(m)) => return Some(m.clone()),
        Some(Slot::Loading) => return None,
        None => {}
    }
    if !allowed(url, api) {
        let m = Arc::new(Media::failed());
        return Some(m);
    }
    if IN_FLIGHT.load(Ordering::Relaxed) >= 3 {
        return None;
    }
    let private = relay_path(url);
    let ticket = if private.is_some() { Some(net::ticket()?) } else { None };
    let generation = c.generation;
    if net::generation() != generation {
        return None;
    }
    reserve(&mut c, url);
    IN_FLIGHT.fetch_add(1, Ordering::Relaxed);
    drop(c);
    let target = private.map_or_else(|| normalize_target(url, api), |path| format!("{}{path}", api.trim_end_matches('/')));
    let disk = private.is_none() && !target.split(['?', '#']).next().is_some_and(|path| path.to_ascii_lowercase().ends_with(".gif"));
    let url = url.to_owned();
    let spawned = std::thread::Builder::new().name("Native media".into()).spawn({
        let url = url.clone();
        move || {
            let cached = disk.then(|| read_disk(&target)).flatten()
                .filter(|bytes| !is_gif(bytes))
                .map(|bytes| decode(&bytes))
                .filter(|media| !media.failed);
            let media = cached.unwrap_or_else(|| {
                let download = match ticket.as_deref() {
                    Some(ticket) => net::get_private_media(&target, ticket, 10 * 1024 * 1024),
                    None => net::get_bytes(&target, None, 10 * 1024 * 1024),
                };
                match download {
                    Ok(b) => {
                        let m = decode(&b);
                        if disk && !m.failed && !is_gif(&b) {
                            write_disk(&target, &b);
                        }
                        m
                    }
                    Err(_) => Media::failed(),
                }
            });
            let mut c = cache();
            if c.generation == generation && matches!(c.map.get(&url), Some(Slot::Loading)) {
                c.map.insert(url, Slot::Ready(Arc::new(media)));
            }
            IN_FLIGHT.fetch_sub(1, Ordering::Relaxed);
        }
    });
    if spawned.is_err() {
        IN_FLIGHT.fetch_sub(1, Ordering::Relaxed);
        let mut c = cache();
        if c.generation == generation {
            c.map.remove(&url);
            c.order.retain(|entry| entry != &url);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_native_and_giphy_pictures_are_fetched() {
        let api = "https://api.playnative.net";
        assert!(allowed("https://api.playnative.net/v1/social/media/x.png", api));
        assert!(allowed("https://media2.giphy.com/media/abc/giphy.gif", api));
        assert!(!allowed("https://evil.example/a.png", api));
        assert!(!allowed("ftp://media.giphy.com/a.gif", api));
    }

    #[test]
    fn private_path_recognizes_the_attachment_without_the_original_host() {
        let path = "/v1/mod/relay-media/dm_3-ab/174.jpg";
        assert_eq!(relay_path(path), Some(path));
        assert_eq!(relay_path("https://old.example/v1/mod/relay-media/dm_3-ab/174.jpg?x=1"), Some(path));
        assert_eq!(relay_path("/v1/mod/relay-media/../174.jpg"), None);
        assert_eq!(relay_path("/v1/mod/relay-media/dm_3-ab/174.jpg/secret"), None);
        assert!(!allowed(path, "https://evil.example"));
    }

    #[test]
    fn an_animation_shows_the_frame_for_the_time() {
        let img = || Image::new(1, 1, vec![0xFF000000]);
        let m = Media { frames: vec![img(), img()], delays: vec![100, 300], failed: false, width: 1, height: 1, total: 400 };
        assert!(Arc::ptr_eq(m.frame(50.0).unwrap(), &m.frames[0]));
        assert!(Arc::ptr_eq(m.frame(150.0).unwrap(), &m.frames[1]));
        assert!(Arc::ptr_eq(m.frame(450.0).unwrap(), &m.frames[0]));
        assert!(m.animated());
    }
}
