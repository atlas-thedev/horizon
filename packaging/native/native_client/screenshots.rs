//! `ScreenshotsView`: the Screenshots page of the Native menu: every picture
//! in the game's screenshots folder as a grid of thumbnails (newest first), a
//! viewer for one picture, and open-folder / copy-path / delete. Pictures are
//! decoded off the render thread, only for the rows on screen.
#![allow(dead_code)]

use super::menu::empty;
use super::scroll::Scroll;
use super::ui::{self, Ui};
use horizon_client::native_ui::{Canvas, Image, font, icons, theme};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;

const MAX_SHOTS: usize = 600;

/// One screenshot file.
#[derive(Clone, Debug, PartialEq)]
pub struct Shot {
    pub path: PathBuf,
    pub name: String,
    pub when: String,
    pub size: String,
    pub modified: u64,
}

impl Shot {
    fn new(path: PathBuf, modified: u64, bytes: u64) -> Shot {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let size = if bytes >= 1_048_576 {
            format!("{:.1} MB", bytes as f64 / 1_048_576.0)
        } else {
            format!("{} KB", (bytes / 1024).max(1))
        };
        Shot { when: date_time(modified), path, name, size, modified }
    }

    fn key(&self) -> String {
        format!("{}@{}", self.name, self.modified)
    }
}

/// "5 Nov 2026, 14:03" (UTC, or `NATIVE_UTC_OFFSET` seconds from it).
fn date_time(unix_ms: u64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let offset: i64 = std::env::var("NATIVE_UTC_OFFSET").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let secs = (unix_ms / 1000) as i64 + offset;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{day} {} {year}, {:02}:{:02}", MONTHS[(month - 1) as usize], rem / 3600, rem % 3600 / 60)
}

/// Files of the screenshots folder, newest first.
pub fn list(dir: &Path) -> Vec<Shot> {
    let Ok(read) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<Shot> = read
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let name = path.file_name()?.to_string_lossy().to_lowercase();
            if !(name.ends_with(".png") || name.ends_with(".jpg") || name.ends_with(".jpeg")) {
                return None;
            }
            let meta = e.metadata().ok()?;
            if !meta.is_file() {
                return None;
            }
            let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_millis() as u64;
            Some(Shot::new(path, modified, meta.len()))
        })
        .collect();
    out.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.name.cmp(&b.name)));
    out.truncate(MAX_SHOTS);
    out
}

#[derive(Default)]
struct Shared {
    shots: Option<Vec<Shot>>,
    thumbs: Vec<(String, Arc<Image>)>,
    big: Option<(String, Option<Arc<Image>>)>,
    share_done: Option<(Option<String>, String)>,
}

pub struct Screenshots {
    scroll: Scroll,
    shared: Arc<Mutex<Shared>>,
    shots: Vec<Shot>,
    loaded: bool,
    scanned_at: f64,
    thumbs: HashMap<String, Arc<Image>>,
    pending: HashSet<String>,
    open: Option<Shot>,
    big: Option<Arc<Image>>,
    big_loading: bool,
    confirm: Option<String>,
    relay_picker: bool,
    sharing: bool,
    note: Option<(String, f64)>,
    dir: Option<PathBuf>,
}

impl Default for Screenshots {
    fn default() -> Self {
        Self::new()
    }
}

impl Screenshots {
    pub fn new() -> Self {
        Screenshots {
            scroll: Scroll::new("shots"),
            shared: Arc::default(),
            shots: Vec::new(),
            loaded: false,
            scanned_at: 0.0,
            thumbs: HashMap::new(),
            pending: HashSet::new(),
            open: None,
            big: None,
            big_loading: false,
            confirm: None,
            relay_picker: false,
            sharing: false,
            note: None,
            dir: None,
        }
    }

    /// The page was opened (or the menu came back): rescan the folder.
    pub fn refresh(&mut self, now: f64) {
        self.scanned_at = now;
        let (shared, dir) = (self.shared.clone(), self.dir.clone());
        std::thread::Builder::new()
            .name("Native screenshots".into())
            .spawn(move || {
                let shots = dir.map(|d| list(&d)).unwrap_or_default();
                shared.lock().unwrap_or_else(|e| e.into_inner()).shots = Some(shots);
            })
            .ok();
    }

    /// Esc: closes the viewer first. True when it was consumed.
    pub fn escape(&mut self) -> bool {
        if self.relay_picker {
            self.relay_picker = false;
            return true;
        }
        if self.confirm.take().is_some() {
            return true;
        }
        if self.open.is_some() {
            self.close();
            return true;
        }
        false
    }

    fn close(&mut self) {
        self.open = None;
        self.big = None;
        self.big_loading = false;
        self.confirm = None;
        self.relay_picker = false;
    }

    /// The page was opened again: look at the folder again.
    pub fn stale(&mut self) {
        self.scanned_at = 0.0;
    }

    fn say(&mut self, text: &str, now: f64) {
        self.note = Some((text.to_owned(), now));
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, ui: &mut Ui, c: &mut Canvas, game_dir: Option<&Path>, x: f32, y: f32, w: f32, h: f32) {
        let dir = game_dir.map(|d| d.join("screenshots"));
        if dir != self.dir {
            self.dir = dir;
            self.loaded = false;
            self.scanned_at = 0.0;
        }
        let now = ui.now;
        if (!self.loaded && self.scanned_at == 0.0) || (now - self.scanned_at > 6000.0 && self.open.is_none()) {
            self.refresh(now);
        }
        {
            let mut shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(shots) = shared.shots.take() {
                self.shots = shots;
                self.loaded = true;
            }
            for (key, img) in shared.thumbs.drain(..) {
                self.pending.remove(&key);
                self.thumbs.insert(key, img);
            }
            if let Some((key, img)) = shared.big.take()
                && self.open.as_ref().is_some_and(|s| s.key() == key)
            {
                self.big = img;
                self.big_loading = false;
            }
        }
        if self.open.is_some() {
            self.viewer(ui, c, x, y, w, h);
            return;
        }
        let tb = 36.0;
        let count = if !self.loaded {
            "Looking for screenshots...".to_owned()
        } else if self.shots.is_empty() {
            "No screenshots yet".to_owned()
        } else {
            format!("{} {}", self.shots.len(), if self.shots.len() == 1 { "screenshot" } else { "screenshots" })
        };
        let lh = c.line_height(font::MEDIUM, 12.0);
        c.text(font::MEDIUM, 12.0, &count, x + 2.0, y + (tb - lh) / 2.0, theme::text_secondary());
        let bw = 130.0;
        let bx = x + w - bw;
        if ui.button(c, "shots:folder", bx, y, bw, 32.0, "Open folder", theme::I_LAYERS, ui::BTN_GHOST) {
            self.open_folder();
        }
        if ui.icon_button(c, "shots:refresh", bx - 38.0, y, 32.0, theme::I_REFRESH, Some("Rescan the folder")) {
            self.refresh(now);
        }
        if let Some((note, at)) = &self.note
            && now - at < 3500.0
        {
            let nw = c.text_width(font::MEDIUM, 11.5, note);
            let nh = c.line_height(font::MEDIUM, 11.5);
            c.text(font::MEDIUM, 11.5, note, bx - 52.0 - nw, y + (tb - nh) / 2.0, theme::ONLINE);
        }
        let (gy, gh) = (y + tb + 8.0, h - tb - 8.0);
        if self.loaded && self.shots.is_empty() {
            empty(c, x, gy, w, gh, icons::CAMERA, "No screenshots yet", "Press F2 in game to take one: it will show up here.");
            return;
        }
        let gap = 14.0;
        let cols = (((w - 6.0 + gap) / (210.0 + gap)) as usize).max(1);
        let cw = (w - 6.0 - gap * (cols - 1) as f32) / cols as f32;
        let ch = cw * 9.0 / 16.0 + 34.0;
        let off = self.scroll.begin(ui, c, x, gy, w + 6.0, gh);
        let rows = self.shots.len().div_ceil(cols);
        let mut picked = None;
        for i in 0..self.shots.len() {
            let cx = x + (i % cols) as f32 * (cw + gap);
            let cy = gy + (i / cols) as f32 * (ch + gap) - off;
            if cy + ch < gy - 2.0 || cy > gy + gh + 2.0 {
                continue;
            }
            if self.card(ui, c, i, cx, cy, cw, ch) {
                picked = Some(i);
            }
        }
        self.scroll.end(ui, c, rows as f32 * (ch + gap));
        if let Some(i) = picked {
            let shot = self.shots[i].clone();
            self.big = None;
            self.confirm = None;
            self.load_big(&shot);
            self.open = Some(shot);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn card(&mut self, ui: &mut Ui, c: &mut Canvas, index: usize, x: f32, y: f32, w: f32, h: f32) -> bool {
        let shot = self.shots[index].clone();
        let id = format!("shots:card:{index}");
        let over = ui.hover(c, x, y, w, h);
        let hv = ui.anim_on(&format!("{id}#h"), over, 14.0);
        c.round(x, y, w, h, 12.0, theme::mix(theme::surface(), theme::panel_hover(), hv));
        c.outline(x, y, w, h, 12.0, 1.0, theme::mix(theme::hairline(), theme::hairline_strong(), hv));
        let (ix, iy, iw, ih) = (x + 5.0, y + 5.0, w - 10.0, w * 9.0 / 16.0 - 4.0);
        match self.thumbs.get(&shot.key()).cloned() {
            None => {
                self.load_thumb(&shot);
                c.round(ix, iy, iw, ih, 8.0, theme::subtle());
                c.icon(icons::CAMERA, 18.0, ix + iw / 2.0, iy + ih / 2.0, theme::text_muted());
            }
            Some(t) => {
                c.push_clip(ix, iy, iw, ih);
                c.image_cover(&t, ix, iy, iw, ih, 1.0, 0.0, 0.0, 0xFFFFFFFF);
                c.pop_clip();
            }
        }
        let ty = iy + ih + 6.0;
        let name = c.ellipsize(font::MEDIUM, 11.0, &shot.name, w - 18.0);
        c.text(font::MEDIUM, 11.0, &name, x + 10.0, ty, theme::text());
        c.text(font::REGULAR, 10.0, &format!("{}  \u{b7}  {}", shot.when, shot.size), x + 10.0, ty + 15.0, theme::text_muted());
        if over {
            ui.cursor_hand = true;
        }
        ui.clicked(c, &id, x, y, w, h)
    }

    fn load_thumb(&mut self, shot: &Shot) {
        let key = shot.key();
        if self.pending.contains(&key) || self.pending.len() >= 6 {
            return;
        }
        self.pending.insert(key.clone());
        let (shared, path) = (self.shared.clone(), shot.path.clone());
        std::thread::Builder::new()
            .name("Native thumbnails".into())
            .spawn(move || {
                let thumb = std::fs::read(&path).ok().and_then(|b| Image::decode(&b)).map(|full| {
                    let tw = 360;
                    if full.width <= tw {
                        full
                    } else {
                        full.scaled(tw, (full.height * tw / full.width.max(1)).max(1))
                    }
                });
                let thumb = thumb.unwrap_or_else(|| Image::new(1, 1, vec![0x22FFFFFF]));
                shared.lock().unwrap_or_else(|e| e.into_inner()).thumbs.push((key, thumb));
            })
            .ok();
    }

    fn load_big(&mut self, shot: &Shot) {
        self.big_loading = true;
        let (shared, path, key) = (self.shared.clone(), shot.path.clone(), shot.key());
        std::thread::Builder::new()
            .name("Native screenshot".into())
            .spawn(move || {
                let img = std::fs::read(&path).ok().and_then(|b| Image::decode(&b)).map(|full| {
                    let max = 1920;
                    if full.width <= max {
                        full
                    } else {
                        full.scaled(max, (full.height * max / full.width.max(1)).max(1))
                    }
                });
                shared.lock().unwrap_or_else(|e| e.into_inner()).big = Some((key, img));
            })
            .ok();
    }

    fn viewer(&mut self, ui: &mut Ui, c: &mut Canvas, x: f32, y: f32, w: f32, h: f32) {
        let share_done = self.shared.lock().unwrap_or_else(|e| e.into_inner()).share_done.take();
        if let Some((url, msg)) = share_done {
            self.sharing = false;
            if let Some(link) = url {
                ui.clip_out = Some(link);
            }
            self.say(&msg, ui.now);
        }
        let Some(shot) = self.open.clone() else { return };
        if ui.button(c, "shots:back", x, y, 92.0, 32.0, "Back", theme::I_ARROW_LEFT, ui::BTN_GHOST) {
            self.close();
            return;
        }
        let name = c.ellipsize(font::SEMIBOLD, 13.0, &shot.name, (w - 710.0).max(80.0));
        c.text(font::SEMIBOLD, 13.0, &name, x + 106.0, y + 2.0, theme::text_strong());
        let active_note = self.note.as_ref().filter(|(_, at)| ui.now - at < 4000.0).map(|(m, _)| m.as_str());
        if let Some(msg) = active_note {
            c.text(font::REGULAR, 10.5, msg, x + 106.0, y + 19.0, theme::accent());
        } else {
            c.text(font::REGULAR, 10.5, &format!("{}  \u{b7}  {}", shot.when, shot.size), x + 106.0, y + 19.0, theme::text_muted());
        }
        let mut bx = x + w - 92.0;
        if self.confirm.is_some() {
            if ui.button(c, "shots:yes", bx - 20.0, y, 112.0, 32.0, "Delete it", theme::I_TRASH, ui::BTN_DANGER) {
                self.delete(&shot, ui.now);
                return;
            }
            bx -= 118.0;
            if ui.button(c, "shots:no", bx, y, 90.0, 32.0, "Keep", theme::I_X, ui::BTN_GHOST) {
                self.confirm = None;
            }
            let ask = "Delete this screenshot for good?";
            let aw = c.text_width(font::MEDIUM, 11.5, ask);
            c.text(font::MEDIUM, 11.5, ask, bx - 14.0 - aw, y + 8.0, theme::DANGER);
        } else {
            if ui.button(c, "shots:del", bx, y, 92.0, 32.0, "Delete", theme::I_TRASH, ui::BTN_GHOST) {
                self.confirm = Some(shot.name.clone());
                self.relay_picker = false;
            }
            bx -= 104.0;
            if ui.button(c, "shots:path", bx, y, 98.0, 32.0, "Copy path", theme::I_HASH, ui::BTN_GHOST) {
                ui.clip_out = Some(shot.path.to_string_lossy().into_owned());
                self.say("Path copied", ui.now);
            }
            bx -= 94.0;
            if ui.button(c, "shots:folder2", bx, y, 88.0, 32.0, "Folder", theme::I_LAYERS, ui::BTN_GHOST) {
                self.open_folder();
            }
            bx -= 120.0;
            let rstyle = if self.relay_picker { ui::BTN_PRIMARY } else { ui::BTN_GLASS };
            if ui.button(c, "shots:relay", bx, y, 114.0, 32.0, "Send to Relay", theme::I_MESSAGE, rstyle) {
                self.relay_picker = !self.relay_picker;
            }
            bx -= 114.0;
            let slabel = if self.sharing { "Sharing..." } else { "Share Link" };
            if ui.button(c, "shots:link", bx, y, 108.0, 32.0, slabel, theme::I_SEND, ui::BTN_PRIMARY) && !self.sharing {
                self.share_web(&shot, ui.now);
            }
        }
        let (py, ph) = (y + 46.0, h - 46.0);
        c.round(x, py, w, ph, 12.0, theme::panel());
        c.outline(x, py, w, ph, 12.0, 1.0, theme::hairline());
        if let Some(img) = self.big.clone() {
            let pad = 10.0;
            let (aw, ah) = (w - pad * 2.0, ph - pad * 2.0);
            let k = (aw / img.width as f32).min(ah / img.height as f32);
            let (iw, ih) = (img.width as f32 * k, img.height as f32 * k);
            c.image(&img, x + (w - iw) / 2.0, py + (ph - ih) / 2.0, iw, ih, [0.0, 0.0, 1.0, 1.0], 0xFFFFFFFF);
        } else {
            let t = if self.big_loading { "Loading..." } else { "This picture can't be shown" };
            let tw = c.text_width(font::MEDIUM, 12.0, t);
            c.text(font::MEDIUM, 12.0, t, x + (w - tw) / 2.0, py + ph / 2.0 - 8.0, theme::text_muted());
        }
        if self.relay_picker {
            self.draw_relay_picker(ui, c, &shot, x + w - 280.0, y + 38.0, 272.0);
        }
    }

    fn draw_relay_picker(&mut self, ui: &mut Ui, c: &mut Canvas, shot: &Shot, px: f32, py: f32, pw: f32) {
        let snap = super::relay::snapshot();
        let total = (snap.friends.len() + snap.groups.len()).min(8);
        let ph = if total == 0 { 74.0 } else { 34.0 + total as f32 * 34.0 + 10.0 };
        c.shadow(px, py + 4.0, pw, ph, 12.0, 16.0, 0x88000000);
        c.round(px, py, pw, ph, 12.0, theme::panel());
        c.outline(px, py, pw, ph, 12.0, 1.0, theme::hairline_strong());
        c.text(font::SEMIBOLD, 12.0, "Send screenshot to Relay", px + 12.0, py + 10.0, theme::text_strong());
        if !super::net::signed_in() {
            c.text(font::REGULAR, 11.0, "Sign in to Native to share.", px + 12.0, py + 38.0, theme::text_muted());
            return;
        }
        if total == 0 {
            c.text(font::REGULAR, 11.0, "No friends or groups yet.", px + 12.0, py + 38.0, theme::text_muted());
            return;
        }
        let mut ry = py + 34.0;
        let mut shown = 0usize;
        for f in &snap.friends {
            if shown >= 8 { break; }
            if ui.button(c, &format!("shots:rpick:dm:{}", f.id), px + 8.0, ry, pw - 16.0, 30.0, f.display(), theme::I_MESSAGE, ui::BTN_GHOST) {
                self.send_to_relay(shot, &format!("dm:{}", f.id), f.display(), ui.now);
                self.relay_picker = false;
            }
            ry += 34.0;
            shown += 1;
        }
        for g in &snap.groups {
            if shown >= 8 { break; }
            if ui.button(c, &format!("shots:rpick:g:{}", g.id), px + 8.0, ry, pw - 16.0, 30.0, &g.name, theme::I_USERS, ui::BTN_GHOST) {
                self.send_to_relay(shot, &format!("g:{}", g.id), &g.name, ui.now);
                self.relay_picker = false;
            }
            ry += 34.0;
            shown += 1;
        }
    }

    fn send_to_relay(&mut self, shot: &Shot, key: &str, target: &str, now: f64) {
        let (path, key, target) = (shot.path.clone(), key.to_owned(), target.to_owned());
        let mime = if shot.name.to_lowercase().ends_with(".jpg") || shot.name.to_lowercase().ends_with(".jpeg") {
            "image/jpeg"
        } else {
            "image/png"
        };
        let shared = self.shared.clone();
        self.say(&format!("Sending to {target}..."), now);
        std::thread::Builder::new()
            .name("Native shot relay".into())
            .spawn(move || {
                let msg = match std::fs::read(&path) {
                    Ok(bytes) => {
                        super::relay::send_image(&key, bytes, mime, "", None);
                        format!("Sent to {target}")
                    }
                    Err(_) => "Could not read screenshot".to_owned(),
                };
                shared.lock().unwrap_or_else(|e| e.into_inner()).share_done = Some((None, msg));
            })
            .ok();
    }

    fn share_web(&mut self, shot: &Shot, now: f64) {
        let Some(ticket) = super::net::ticket() else {
            self.say("Sign in to Native to share links", now);
            return;
        };
        let api = super::net::api();
        let path = shot.path.clone();
        let mime = if shot.name.to_lowercase().ends_with(".jpg") || shot.name.to_lowercase().ends_with(".jpeg") {
            "image/jpeg"
        } else {
            "image/png"
        };
        let shared = self.shared.clone();
        self.sharing = true;
        self.say("Uploading...", now);
        std::thread::Builder::new()
            .name("Native shot share".into())
            .spawn(move || {
                let res = std::fs::read(&path).ok().and_then(|bytes| {
                    let data = format!("data:{mime};base64,{}", super::relay::base64(&bytes));
                    let body = serde_json::json!({ "data": data, "edition": "rust" });
                    super::net::post_json(&format!("{api}/v1/screenshots/share"), Some(&ticket), &body).ok()
                });
                let url = res
                    .as_ref()
                    .and_then(|v| v.get("url"))
                    .and_then(serde_json::Value::as_str)
                    .filter(|u| !u.is_empty())
                    .map(str::to_owned);
                let msg = if url.is_some() { "Link copied!".to_owned() } else { "Upload failed".to_owned() };
                shared.lock().unwrap_or_else(|e| e.into_inner()).share_done = Some((url, msg));
            })
            .ok();
    }

    fn delete(&mut self, shot: &Shot, now: f64) {
        self.confirm = None;
        let ok = std::fs::remove_file(&shot.path).is_ok();
        self.say(if ok { "Deleted" } else { "Could not delete it" }, now);
        self.close();
        self.refresh(now);
    }

    fn open_folder(&self) {
        let Some(dir) = self.dir.clone() else { return };
        std::thread::Builder::new()
            .name("Native open folder".into())
            .spawn(move || {
                let _ = std::fs::create_dir_all(&dir);
                let cmd = if cfg!(windows) {
                    "explorer"
                } else if cfg!(target_os = "macos") {
                    "open"
                } else {
                    "xdg-open"
                };
                let _ = std::process::Command::new(cmd).arg(&dir).spawn();
            })
            .ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_read_like_the_java_mod() {
        // 2026-11-05 14:03:00 UTC.
        assert_eq!(date_time(1_793_887_380_000), "5 Nov 2026, 14:03");
        assert_eq!(date_time(0), "1 Jan 1970, 00:00");
    }

    #[test]
    fn the_folder_lists_pictures_newest_first() {
        let dir = std::env::temp_dir().join(format!("native-shots-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.png"), [0u8; 10]).unwrap();
        std::fs::write(dir.join("notes.txt"), "x").unwrap();
        let shots = list(&dir);
        assert_eq!(shots.len(), 1);
        assert_eq!(shots[0].name, "a.png");
        assert_eq!(shots[0].size, "1 KB");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
