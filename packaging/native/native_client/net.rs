//! `Session` and `Http`: the game's sign-in to Native, shared by Relay, the
//! locker and the music page, and the little HTTP layer they use. The launcher
//! writes a short-lived game ticket to `.native/session.json` and keeps it
//! fresh while the game runs. This checks the ticket, retries when the
//! network is down, notices a refreshed ticket on disk, and reports a rejected
//! one instead of silently dropping to guest mode.
#![allow(dead_code)]

use horizon_client::native_ui::Image;
use serde_json::Value;
use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

pub const DEFAULT_API: &str = "https://cdn.playnative.net";
const WATCH: Duration = Duration::from_secs(15);
const RECHECK: Duration = Duration::from_secs(600);
const RENEW_EVERY: Duration = Duration::from_secs(3 * 3600);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// No ticket from the launcher (started outside the Native Client, or an offline account).
    Guest,
    /// Checking the ticket with Native.
    Checking,
    SignedIn,
    /// Native refused the ticket and the launcher has not written a new one yet.
    Expired,
    /// Native could not be reached; retrying.
    Offline,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Account {
    pub id: Option<String>,
    pub name: Option<String>,
    pub uuid: Option<String>,
    pub model: Option<String>,
}

struct SessionState {
    status: Status,
    ticket: Option<String>,
    account: Option<Account>,
    generation: u64,
    active_uuid: Option<String>,
    active_online: bool,
    active_switched: bool,
    api: String,
    dir: Option<PathBuf>,
    stamp: Option<SystemTime>,
    verified_at: Option<Instant>,
    renewed_at: Option<Instant>,
    next_try: Instant,
    failures: u32,
    started: bool,
    standalone: bool,
}

fn state() -> &'static (Mutex<SessionState>, Condvar) {
    static STATE: OnceLock<(Mutex<SessionState>, Condvar)> = OnceLock::new();
    STATE.get_or_init(|| {
        (
            Mutex::new(SessionState {
                status: Status::Guest,
                ticket: None,
                account: None,
                generation: 0,
                active_uuid: None,
                active_online: false,
                active_switched: false,
                api: DEFAULT_API.to_owned(),
                dir: None,
                stamp: None,
                verified_at: None,
                renewed_at: None,
                next_try: Instant::now(),
                failures: 0,
                started: false,
                standalone: false,
            }),
            Condvar::new(),
        )
    })
}

fn lock() -> std::sync::MutexGuard<'static, SessionState> {
    state().0.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn status() -> Status {
    lock().status
}

pub fn signed_in() -> bool {
    status() == Status::SignedIn
}

/// The ticket to send, or `None` when there is none worth sending (guest or rejected).
pub fn ticket() -> Option<String> {
    let s = lock();
    match s.status {
        Status::Guest | Status::Expired => None,
        _ => s.ticket.clone(),
    }
}

pub fn api() -> String {
    lock().api.clone()
}

/// The Native account the ticket belongs to (`None` until it has been checked once).
pub fn account() -> Option<Account> {
    lock().account.clone()
}

/// Monotonic counter bumped whenever the active session ticket or verified account changes.
pub fn generation() -> u64 {
    lock().generation
}

/// Records the active in-game account identity after a title-screen account switch.
pub fn set_active_identity(uuid: Option<String>, online: bool) {
    let mut s = lock();
    s.active_uuid = uuid;
    s.active_online = online;
    s.active_switched = true;
}

pub fn active_identity() -> (bool, Option<String>, bool) {
    let s = lock();
    (s.active_switched, s.active_uuid.clone(), s.active_online)
}

/// Immediately re-reads the launcher's hand-off file after an in-game account switch.
pub fn reload_handoff() {
    let mut s = lock();
    if s.standalone {
        return;
    }
    let dir = s.dir.clone();
    if let Some(dir) = dir.as_deref() {
        s.stamp = stamp(dir);
        let fresh = read_handoff(dir);
        adopt(&mut s, fresh);
    } else {
        adopt(&mut s, None);
    }
    drop(s);
    wake();
}

/// Only Native over https (or loopback http for development) may receive the ticket.
pub fn api_allowed(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    let parsed = lower
        .strip_prefix("http://")
        .map(|rest| (rest, true))
        .or_else(|| lower.strip_prefix("https://").map(|rest| (rest, false)));
    let Some((rest, plain)) = parsed else { return false };
    let authority = rest.split('/').next().unwrap_or("");
    if authority.contains('@') {
        return false;
    }
    let host = authority.split(':').next().unwrap_or("");
    let loopback = host == "localhost" || host == "127.0.0.1";
    if plain {
        return loopback;
    }
    loopback || host == "playnative.net" || host.ends_with(".playnative.net")
}

struct Handoff {
    ticket: String,
    api: String,
    account: Option<Account>,
}

fn session_file(dir: &std::path::Path) -> PathBuf {
    let file = dir.join(".native").join("session.json");
    if file.is_file() { file } else { dir.join(".noctra").join("session.json") }
}

fn read_handoff(dir: &std::path::Path) -> Option<Handoff> {
    let file = session_file(dir);
    if std::fs::metadata(&file).ok()?.len() > 16 * 1024 {
        return None;
    }
    let value: Value = serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
    let ticket = value.get("ticket")?.as_str()?.trim().to_owned();
    if !ticket.starts_with("nmt1.") {
        return None;
    }
    let api = value.get("api").and_then(Value::as_str).unwrap_or(DEFAULT_API).trim().trim_end_matches('/').to_owned();
    let account = value.get("account").and_then(Value::as_object).and_then(|a| {
        let id = a.get("id").and_then(Value::as_str).map(str::to_owned);
        let name = a.get("name").and_then(Value::as_str).map(str::to_owned);
        let uuid = a.get("uuid").and_then(Value::as_str).map(str::to_owned);
        let model = a.get("model").and_then(Value::as_str).map(str::to_owned);
        (id.is_some() || name.is_some() || uuid.is_some()).then_some(Account { id, name, uuid, model })
    });
    api_allowed(&api).then_some(Handoff { ticket, api, account })
}

fn stamp(dir: &std::path::Path) -> Option<SystemTime> {
    std::fs::metadata(session_file(dir)).ok()?.modified().ok()
}

fn adopt(s: &mut SessionState, handoff: Option<Handoff>) {
    s.generation = s.generation.wrapping_add(1);
    match handoff {
        None => {
            s.account = None;
            s.ticket = None;
            s.status = Status::Guest;
        }
        Some(h) => {
            s.account = h.account;
            s.ticket = Some(h.ticket);
            s.api = h.api;
            s.status = Status::Checking;
            s.failures = 0;
            s.next_try = Instant::now();
        }
    }
}

fn wake() {
    state().1.notify_all();
}

/// Starts checking the hand-off the launcher left (idempotent).
pub fn start(dir: Option<PathBuf>) {
    let Some(dir) = dir else { return };
    {
        let mut s = lock();
        if s.started {
            return;
        }
        s.started = true;
        s.stamp = stamp(&dir);
        let handoff = read_handoff(&dir);
        adopt(&mut s, handoff);
        s.dir = Some(dir);
    }
    let _ = std::thread::Builder::new().name("Native session".into()).spawn(run);
}

/// Use the title's game ticket independently of the launcher's hand-off file.
pub fn use_standalone_ticket(ticket: Option<String>) {
    let mut s = lock();
    s.standalone = true;
    let handoff = ticket.map(|ticket| Handoff { ticket, api: s.api.clone(), account: None });
    adopt(&mut s, handoff);
    s.account = None;
    drop(s);
    wake();
}

/// Called by anything that got HTTP 401 with `used`. Looks for a newer ticket from the launcher first;
/// only when there is none is the session marked expired.
pub fn rejected(used: &str) {
    let mut s = lock();
    if s.ticket.as_deref() != Some(used) {
        return; // An older ticket: the current one is already being handled.
    }
    let fresh = if s.standalone { None } else { s.dir.as_deref().and_then(read_handoff) };
    s.stamp = s.dir.as_deref().and_then(stamp);
    match fresh {
        Some(h) if h.ticket != used => adopt(&mut s, Some(h)),
        _ => {
            if s.status != Status::Expired {
                s.status = Status::Expired;
                s.account = None;
            }
        }
    }
    drop(s);
    wake();
}

/// Called by anything whose request failed for network reasons while signed in.
pub fn unreachable() {
    let mut s = lock();
    if s.status == Status::SignedIn && s.verified_at.is_none_or(|v| v.elapsed() > Duration::from_secs(30)) {
        s.status = Status::Checking;
        s.next_try = Instant::now();
        drop(s);
        wake();
    }
}

/// "Try again" in the UI.
pub fn retry() {
    let mut s = lock();
    let fresh = if s.standalone { None } else { s.dir.as_deref().and_then(read_handoff) };
    s.stamp = s.dir.as_deref().and_then(stamp);
    if let Some(h) = fresh
        && (s.ticket.as_deref() != Some(h.ticket.as_str()) || s.status != Status::Expired)
    {
        adopt(&mut s, Some(h));
    }
    s.failures = 0;
    s.next_try = Instant::now();
    drop(s);
    wake();
}

pub fn lock_title() -> &'static str {
    match status() {
        Status::Checking => "Signing in\u{2026}",
        Status::Expired => "Your Native sign-in expired",
        Status::Offline => "Can't reach Native",
        _ => "Not signed in",
    }
}

pub fn lock_body() -> &'static str {
    match status() {
        Status::Checking => "Connecting this game to your Native account.",
        Status::Expired => "Sign in again from the title screen or the Native Client.",
        Status::Offline => "Check your connection. Retrying automatically.",
        _ => "Sign in with a Native or Microsoft account from the title screen.",
    }
}

fn run() {
    loop {
        {
            let mut s = lock();
            // The launcher rewrote session.json (a fresh ticket, another account, or signed out).
            if !s.standalone && let Some(dir) = s.dir.clone() {
                let now = stamp(&dir);
                if now != s.stamp {
                    s.stamp = now;
                    let fresh = read_handoff(&dir);
                    if fresh.as_ref().map(|h| h.ticket.as_str()) != s.ticket.as_deref() {
                        adopt(&mut s, fresh);
                    }
                }
            }
            let due = match s.status {
                Status::Checking | Status::Offline => true,
                Status::SignedIn => s.verified_at.is_none_or(|v| v.elapsed() > RECHECK),
                _ => false,
            };
            let renew_due = s.status == Status::SignedIn
                && s.renewed_at.is_some_and(|r| r.elapsed() >= RENEW_EVERY);
            if renew_due && Instant::now() >= s.next_try {
                let (used, api) = (s.ticket.clone(), s.api.clone());
                drop(s);
                if let Some(used) = used {
                    renew(&used, &api);
                }
            } else if due && Instant::now() >= s.next_try {
                let (used, api) = (s.ticket.clone(), s.api.clone());
                drop(s);
                if let Some(used) = used {
                    verify(&used, &api);
                }
            }
        }
        let guard = lock();
        let wait = if guard.status == Status::Checking { Duration::from_secs(1) } else { WATCH };
        let _ = state().1.wait_timeout(guard, wait);
    }
}

fn verify(used: &str, api: &str) {
    let result = get_json(&format!("{api}/v1/mod/me"), Some(used));
    let mut s = lock();
    if s.ticket.as_deref() != Some(used) {
        return; // Replaced while we were asking.
    }
    match result {
        Ok(root) => {
            let a = root.get("account");
            let text = |k: &str| a.and_then(|a| a.get(k)).and_then(Value::as_str).map(str::to_owned);
            let next_acc = Account { id: text("id"), name: text("name"), uuid: text("uuid"), model: text("model") };
            let changed = s.status != Status::SignedIn || s.account.as_ref() != Some(&next_acc);
            s.account = Some(next_acc);
            s.verified_at = Some(Instant::now());
            if s.renewed_at.is_none() {
                s.renewed_at = Some(Instant::now());
            }
            s.failures = 0;
            s.status = Status::SignedIn;
            if changed {
                s.generation = s.generation.wrapping_add(1);
            }
        }
        Err(HttpError::Unauthorized) => {
            drop(s);
            rejected(used);
        }
        Err(_) => {
            s.failures += 1;
            // 5 s, 10 s, 20 s ... capped at a minute.
            let back = (5u64 << (s.failures - 1).min(4)).min(60);
            s.next_try = Instant::now() + Duration::from_secs(back);
            if s.status != Status::SignedIn || s.failures > 1 {
                s.status = Status::Offline;
            }
        }
    }
}

fn renew(used: &str, api: &str) {
    let result = post_json(&format!("{api}/v1/mod/session/renew"), Some(used), &serde_json::json!({}));
    let mut s = lock();
    if s.ticket.as_deref() != Some(used) {
        return;
    }
    match result {
        Ok(root) => {
            if let Some(fresh) = root.get("ticket").and_then(Value::as_str).filter(|t| !t.is_empty()) {
                s.ticket = Some(fresh.to_owned());
            }
            s.renewed_at = Some(Instant::now());
            s.verified_at = Some(Instant::now());
            s.failures = 0;
        }
        Err(HttpError::Unauthorized) => {
            drop(s);
            rejected(used);
        }
        Err(_) => {
            s.next_try = Instant::now() + Duration::from_secs(60);
        }
    }
}

// ── HTTP ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub enum HttpError {
    Unauthorized,
    Status(u16, Option<String>),
    TooLarge,
    Other(String),
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HttpError::Unauthorized => write!(f, "401"),
            HttpError::Status(c, Some(m)) => write!(f, "{m} (HTTP {c})"),
            HttpError::Status(c, None) => write!(f, "HTTP {c}"),
            HttpError::TooLarge => write!(f, "too large"),
            HttpError::Other(e) => write!(f, "{e}"),
        }
    }
}

fn agent(read: Duration) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(8))
        .timeout_read(read)
        .user_agent("NativeClient (Rust engine)")
        .build()
}

fn finish(result: Result<ureq::Response, ureq::Error>, limit: u64) -> Result<Vec<u8>, HttpError> {
    match result {
        Ok(response) => {
            let mut body = Vec::new();
            response
                .into_reader()
                .take(limit + 1)
                .read_to_end(&mut body)
                .map_err(|e| HttpError::Other(e.to_string()))?;
            if body.len() as u64 > limit { Err(HttpError::TooLarge) } else { Ok(body) }
        }
        Err(ureq::Error::Status(401, _)) => Err(HttpError::Unauthorized),
        Err(ureq::Error::Status(code, response)) => Err(HttpError::Status(code, api_message(code, response))),
        Err(e) => Err(HttpError::Other(e.to_string())),
    }
}

/// The server's own error text (`{"error": "Already friends."}`) of a 4xx reply.
fn api_message(code: u16, response: ureq::Response) -> Option<String> {
    if !(400..500).contains(&code) {
        return None;
    }
    let mut body = Vec::new();
    response.into_reader().take(16 * 1024).read_to_end(&mut body).ok()?;
    let value: Value = serde_json::from_slice(&body).ok()?;
    value.get("error").and_then(Value::as_str).map(str::to_owned)
}

fn with_auth(request: ureq::Request, ticket: Option<&str>) -> ureq::Request {
    match ticket {
        Some(t) => request.set("Authorization", &format!("Bearer {t}")),
        None => request,
    }
}

/// GET `url` (with the ticket when given), at most `limit` bytes.
pub fn get_bytes(url: &str, ticket: Option<&str>, limit: u64) -> Result<Vec<u8>, HttpError> {
    finish(with_auth(agent(Duration::from_secs(15)).get(url), ticket).call(), limit)
}

/// Private Relay images use the verified API origin. Never forward the ticket through a redirect.
pub(super) fn get_private_media(url: &str, ticket: &str, limit: u64) -> Result<Vec<u8>, HttpError> {
    let client = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(8))
        .timeout_read(Duration::from_secs(15))
        .redirects(0)
        .build();
    finish(with_auth(client.get(url), Some(ticket)).call(), limit)
}

pub fn get_json(url: &str, ticket: Option<&str>) -> Result<Value, HttpError> {
    let body = get_bytes(url, ticket, 8 * 1024 * 1024)?;
    serde_json::from_slice(&body).map_err(|e| HttpError::Other(e.to_string()))
}

pub fn post_json(url: &str, ticket: Option<&str>, body: &Value) -> Result<Value, HttpError> {
    let request = with_auth(agent(Duration::from_secs(15)).post(url), ticket).set("Content-Type", "application/json");
    let bytes = finish(request.send_string(&body.to_string()), 8 * 1024 * 1024)?;
    if bytes.is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_slice(&bytes).map_err(|e| HttpError::Other(e.to_string()))
}

pub fn delete(url: &str, ticket: Option<&str>) -> Result<(), HttpError> {
    finish(with_auth(agent(Duration::from_secs(15)).delete(url), ticket).call(), 1024 * 1024).map(|_| ())
}

/// A request whose reply is read as it comes (Server-Sent Events).
pub fn open_stream(url: &str, ticket: Option<&str>) -> Result<Box<dyn Read + Send + Sync>, HttpError> {
    let request = with_auth(agent(Duration::from_secs(70)).get(url), ticket).set("Accept", "text/event-stream");
    match request.call() {
        Ok(response) => Ok(Box::new(response.into_reader())),
        Err(ureq::Error::Status(401, _)) => Err(HttpError::Unauthorized),
        Err(ureq::Error::Status(code, _)) => Err(HttpError::Status(code, None)),
        Err(e) => Err(HttpError::Other(e.to_string())),
    }
}

// ── images ───────────────────────────────────────────────────────────────

#[derive(Clone)]
pub enum Pic {
    Loading,
    Ready(Arc<Image>),
    Failed,
}

fn pics() -> &'static Mutex<HashMap<String, Pic>> {
    static PICS: OnceLock<Mutex<HashMap<String, Pic>>> = OnceLock::new();
    PICS.get_or_init(Default::default)
}

// The launcher cache uses SHA-256 filenames. Never trust disk or network bytes without
// checking the name, and don't delete a launcher's file while it may be rewriting it.
fn texture_file(url: &str) -> Option<(PathBuf, String)> {
    // Only Native's content-addressed endpoint promises that the URL is a byte hash;
    // Mojang and other image URLs can also end in a 64-character identifier.
    if !url.contains("/csl/textures/") { return None; }
    let name = url.split('?').next()?.rsplit('/').next()?;
    let hash = name.strip_suffix(".png").unwrap_or(name);
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) { return None; }
    let dir = texture_dir()?;
    Some((dir.join(format!("{hash}.png")), hash.to_owned()))
}

/// Where textures are kept on disk: the launcher's shared cache when it names one, else `<game>/.native/textures`.
pub fn texture_dir() -> Option<PathBuf> {
    let game = std::env::var_os("NATIVE_GAME_DIR").map(PathBuf::from).or_else(|| std::env::current_dir().ok())?;
    let info = [game.join(".native/launcher.json"), game.join(".noctra/launcher.json")]
        .into_iter().find_map(|p| std::fs::metadata(&p).ok().filter(|m| m.len() < 16384)
            .and_then(|_| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice::<Value>(&b).ok()));
    Some(info.and_then(|v| v["textureCache"].as_str().map(PathBuf::from))
        .filter(|p| p.is_absolute()).unwrap_or_else(|| game.join(".native/textures")))
}

/// A picture's bytes: a Native texture comes from the disk cache when it is there (and is kept after a download).
pub fn texture_bytes(url: &str, limit: u64) -> Option<Vec<u8>> {
    image_bytes(url, limit)
}
/// Where to download a Native texture from: `/csl/textures/<hash>` with ".png" on the end. Cloudflare keeps only files
/// whose name ends in a known type, so the bare hash went all the way to the API every time (about half a second);
/// with ".png" it comes from Cloudflare's copy nearby. Same bytes: the hash is still checked.
pub fn cdn_url(url: &str) -> String {
    let (path, query) = url.split_once('?').map_or((url, None), |(p, q)| (p, Some(q)));
    let hash = path.rsplit('/').next().unwrap_or("");
    if !path.contains("/csl/textures/") || hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return url.to_owned();
    }
    match query {
        Some(q) => format!("{path}.png?{q}"),
        None => format!("{path}.png"),
    }
}

/// One connection pool for every picture: after the first, a download skips the TLS handshake (about 0.3 s).
fn image_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| agent(Duration::from_secs(15)))
}

fn image_bytes(url: &str, limit: u64) -> Option<Vec<u8>> {
    use sha2::{Digest, Sha256};
    let cached = texture_file(url);
    let valid = |bytes: &[u8], hash: &str| bytes.len() as u64 <= limit && format!("{:x}", Sha256::digest(bytes)) == hash;
    if let Some((path, hash)) = &cached
        && std::fs::metadata(path).is_ok_and(|m| m.len() <= limit)
        && let Ok(bytes) = std::fs::read(path)
        && valid(&bytes, hash)
    { return Some(bytes); }
    let bytes = finish(image_agent().get(&cdn_url(url)).call(), limit).ok()?;
    if let Some((path, hash)) = cached {
        if !valid(&bytes, &hash) { return None; }
        if !path.exists() && let Some(parent) = path.parent() {
            static NEXT_FILE: AtomicUsize = AtomicUsize::new(0);
            let serial = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
            let tmp = path.with_extension(format!("{}.{}.tmp", std::process::id(), serial));
            if std::fs::create_dir_all(parent).is_ok() {
                if std::fs::write(&tmp, &bytes).is_err() || std::fs::rename(&tmp, &path).is_err() {
                    let _ = std::fs::remove_file(tmp);
                }
            }
        }
    }
    Some(bytes)
}

static IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);

/// The picture at `url`, fetched on a background thread the first time it is asked for (at most eight at once).
pub fn image(url: &str, limit: u64) -> Pic {
    if url.is_empty() {
        return Pic::Failed;
    }
    let url = url.to_owned();
    load_image(url.clone(), move || image_bytes(&url, limit))
}

pub(super) fn saved_skin_image(id: &str) -> Pic {
    if id.len() != 36 || !id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
        return Pic::Failed;
    }
    let scope = generation();
    let Some(ticket) = ticket() else { return Pic::Failed };
    let api = api();
    if generation() != scope || !api_allowed(&api) {
        return Pic::Failed;
    }
    let url = format!("{}/v1/mod/wardrobe/skins/{id}.png", api.trim_end_matches('/'));
    load_image(format!("private:{scope}:{url}"), move || {
        if generation() != scope {
            return None;
        }
        get_private_media(&url, &ticket, 512 * 1024).ok().filter(|_| generation() == scope)
    })
}

fn load_image(key: String, load: impl FnOnce() -> Option<Vec<u8>> + Send + 'static) -> Pic {
    {
        let mut cache = pics().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(p) = cache.get(&key) {
            return p.clone();
        }
        if IN_FLIGHT.load(Ordering::Relaxed) >= 8 {
            return Pic::Loading;
        }
        if cache.len() > 400 {
            cache.retain(|_, p| matches!(p, Pic::Loading));
        }
        cache.insert(key.clone(), Pic::Loading);
        IN_FLIGHT.fetch_add(1, Ordering::Relaxed);
    }
    let spawned = std::thread::Builder::new().name("Native image".into()).spawn({
        let key = key.clone();
        move || {
            let result = load().and_then(|b| Image::decode(&b));
            let pic = result.map_or(Pic::Failed, Pic::Ready);
            pics().lock().unwrap_or_else(|e| e.into_inner()).insert(key, pic);
            IN_FLIGHT.fetch_sub(1, Ordering::Relaxed);
        }
    });
    if spawned.is_err() {
        IN_FLIGHT.fetch_sub(1, Ordering::Relaxed);
        pics().lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
    }
    Pic::Loading
}

/// Forget what failed, so the next ask tries again.
pub fn forget_failed() {
    pics().lock().unwrap_or_else(|e| e.into_inner()).retain(|_, p| !matches!(p, Pic::Failed));
}

/// `{base}/{hash}`, the texture directory's way to name a file.
pub fn hash_url(base: &str, hash: &str) -> String {
    format!("{}/{}", base.trim_end_matches('/'), hash)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_native_may_get_the_ticket() {
        assert!(api_allowed("https://api.playnative.net"));
        assert!(api_allowed("http://localhost:8080"));
        assert!(!api_allowed("http://api.playnative.net"));
        assert!(!api_allowed("https://playnative.net.evil.com"));
        assert!(!api_allowed("https://user@api.playnative.net"));
    }

    #[test]
    fn a_hand_off_needs_a_native_ticket() {
        let dir = std::env::temp_dir().join(format!("native-handoff-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".native")).unwrap();
        std::fs::write(dir.join(".native/session.json"), r#"{"ticket":"nmt1.abc","api":"https://api.playnative.net/"}"#).unwrap();
        let h = read_handoff(&dir).unwrap();
        assert_eq!((h.ticket.as_str(), h.api.as_str()), ("nmt1.abc", "https://api.playnative.net"));
        std::fs::write(dir.join(".native/session.json"), r#"{"ticket":"other"}"#).unwrap();
        assert!(read_handoff(&dir).is_none());
        std::fs::write(dir.join(".native/session.json"), r#"{"ticket":"nmt1.x","api":"https://evil.example"}"#).unwrap();
        assert!(read_handoff(&dir).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn texture_downloads_use_the_cacheable_png_address() {
        let h = "a".repeat(64);
        assert_eq!(cdn_url(&format!("https://x/csl/textures/{h}")), format!("https://x/csl/textures/{h}.png"));
        assert_eq!(cdn_url(&format!("https://x/csl/textures/{h}?v=2")), format!("https://x/csl/textures/{h}.png?v=2"));
        assert_eq!(cdn_url("https://x/v1/emotes/posters/p.png?v=2"), "https://x/v1/emotes/posters/p.png?v=2");
        assert_eq!(cdn_url(&format!("https://textures.minecraft.net/texture/{h}")), format!("https://textures.minecraft.net/texture/{h}"));
    }

    #[test]
    fn hash_urls_join_cleanly() {
        assert_eq!(hash_url("https://t.example/csl/", "abc"), "https://t.example/csl/abc");
    }
}
