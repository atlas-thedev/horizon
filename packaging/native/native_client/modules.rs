//! `Modules`: every client module, and `config/native-modules.json` in the
//! game folder (`{id: {enabled, favorite?, x?, y?, settings{...}}}`), the
//! Java mod's file and format.

use super::module::Module;
use serde_json::{Map, Value};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Saved once the keys moved off clashes (see `Modules::migrate_keys`); native-mod writes the same marker.
const KEYS_V2: &str = "keysV2";

pub struct Modules {
    pub all: Vec<Module>,
    file: Option<PathBuf>,
    dirty: Option<Instant>,
    /// A native-modules.json was there at start: the player's own layout, never re-fitted on its own.
    saved_layout: bool,
    /// The HUD size that fits the screen right now ([`screen_fit`]), kept each frame for Reset layout; 0 unknown.
    pub screen_fit: f32,
}

/// The HUD size that fits the screen: Native text about as tall as the game's own text at its GUI scale (which
/// follows the window size), between 1x and 2x. `gui_scale` is the game's, `ui_scale` the Native UI's px per unit.
pub fn screen_fit(gui_scale: f32, ui_scale: f32) -> f32 {
    if !(gui_scale > 0.0 && ui_scale > 0.0) {
        return 0.0;
    }
    ((0.6 * gui_scale / ui_scale * 20.0).round() / 20.0).clamp(1.0, 2.0)
}

/// Changes are written this long after the last one.
const SAVE_AFTER: Duration = Duration::from_millis(800);

impl Modules {
    pub fn new(game_dir: Option<PathBuf>) -> Self {
        let mut all = Vec::new();
        all.extend(super::hud_modules::all());
        all.extend(super::status_modules::all());
        all.extend(super::extra_modules::all());
        all.extend(super::qol_modules::all());
        all.extend(super::gameplay_modules::all());
        all.extend(super::gameplay_modules::late());
        all.extend(super::overlay_modules::all());
        all.extend(super::discord_module::all());
        all.extend(super::music_modules::all());
        all.extend(super::voice_modules::all());
        all.extend(super::waypoints_module::all());
        all.extend(super::markers_module::all());
        all.extend(super::world_modules::all());
        all.extend(super::emotes_module::all(super::uiconfig::UiConfig::load(game_dir.as_deref()).emote_key));
        // The order the Java mod registers them in: it is the order of the menu's grid.
        const ORDER: &[&str] = &[
            "fps", "cps", "keystrokes", "coords", "direction", "clock", "memory", "ping", "server", "speed", "scoreboard", "bossbar",
            "togglesprint", "zoom", "fullbright", "bgfps", "effects", "armor", "inventory", "crosshair", "hitbox-colours",
            "critical-colours", "watermark", "nether-coords", "moon-phase", "day-night", "totem-counter", "item-counter", "playtime",
            "reach", "combo", "cooldowns", "stopwatch", "timer", "durability-alert", "block-overlay", "low-fire", "damage-tint", "freelook", "no-hurt-cam", "motion-blur",
            "time-changer", "weather-changer", "voice", "voice-overlay", "now-playing", "discord-rpc", "emotes", "waypoints", "markers",
            "day-counter", "pack-display", "chunk-borders", "scroll-tooltips",
        ];
        let rank = |id: &str| ORDER.iter().position(|o| *o == id).unwrap_or(ORDER.len());
        all.sort_by_key(|m| rank(m.state.id));
        let mut modules = Modules {
            all,
            file: game_dir.map(|d| d.join("config").join("native-modules.json")),
            dirty: None,
            saved_layout: false,
            screen_fit: 0.0,
        };
        modules.load();
        modules
    }

    #[allow(dead_code)]
    pub fn get(&self, id: &str) -> Option<&Module> {
        self.all.iter().find(|m| m.state.id == id)
    }

    #[allow(dead_code)]
    pub fn get_mut(&mut self, id: &str) -> Option<&mut Module> {
        self.all.iter_mut().find(|m| m.state.id == id)
    }

    /// Something changed: written to disk shortly after.
    /// The wheel turned by `dy` in the world: true when an enabled module took it.
    pub fn on_scroll(&mut self, held: &std::collections::HashSet<i32>, dy: f64) -> bool {
        let g = super::module::GameView { keys_down: held.iter().copied().collect(), playing: true, ..Default::default() };
        let mut taken = false;
        for m in &mut self.all {
            if m.state.enabled && m.behaviour.on_scroll(&m.state, &g, dy) {
                taken = true;
            }
        }
        taken
    }

    pub fn enabled(&self, id: &str) -> bool {
        self.all.iter().any(|m| m.state.id == id && m.state.enabled)
    }

    /// True when an enabled module reads the player's health, effects or items.
    pub fn needs_vitals(&self) -> bool {
        self.all.iter().any(|m| m.state.enabled && m.behaviour.needs_vitals())
    }

    pub fn changed(&mut self) {
        if self.dirty.is_none() {
            self.dirty = Some(Instant::now());
        }
    }

    /// Once a frame: saves pending changes after a short quiet period.
    pub fn tick(&mut self) {
        if self.dirty.is_some_and(|at| at.elapsed() > SAVE_AFTER) {
            self.save();
        }
    }

    pub fn had_saved_layout(&self) -> bool {
        self.saved_layout
    }

    /// Sizes every HUD module to `fit` (see [`screen_fit`]); false (nothing changed) when it is unknown.
    pub fn fit_to_screen(&mut self, fit: f32) -> bool {
        if fit <= 0.0 {
            return false;
        }
        for m in &mut self.all {
            if let Some(s) = m.state.hud.as_mut().and_then(|h| h.get_mut(super::module::SCALE)) {
                s.set_num(fit);
            }
        }
        self.changed();
        true
    }

    pub fn reset_positions(&mut self) {
        for m in &mut self.all {
            if let Some(h) = m.state.hud.as_mut() {
                h.reset_position();
            }
        }
        self.changed();
    }

    fn load(&mut self) {
        let Some(file) = &self.file else { return };
        let Ok(text) = std::fs::read_to_string(file) else { return };
        let root: Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(e) => {
                log::warn!("Native: could not read {} ({e}), using defaults", file.display());
                return;
            }
        };
        self.saved_layout = true;
        let keys_v2 = root.get(KEYS_V2).is_some();
        for m in &mut self.all {
            let Some(o) = root.get(m.state.id).filter(|o| o.is_object()) else {
                continue;
            };
            if let Some(on) = o.get("enabled").and_then(Value::as_bool) {
                m.state.enabled = on;
            }
            // Old configurations have no toggle binding.
            m.state.toggle_key.reset();
            if let Some(f) = o.get("favorite").and_then(Value::as_bool) {
                m.state.favorite = f;
            }
            if let Some(h) = m.state.hud.as_mut() {
                if let Some(x) = o.get("x").and_then(Value::as_f64) {
                    h.fx = (x as f32).clamp(0.0, 1.0);
                }
                if let Some(y) = o.get("y").and_then(Value::as_f64) {
                    h.fy = (y as f32).clamp(0.0, 1.0);
                }
            }
            if let Some(s) = o.get("settings").and_then(Value::as_object) {
                for st in m.state.all_settings_mut() {
                    if let Some(v) = s.get(st.id) {
                        st.load(v);
                    }
                }
            }
            if m.state.id == "emotes" {
                m.state.toggle_key.reset();
            }
        }
        if !keys_v2 {
            self.migrate_keys();
            self.changed();
        }
    }

    /// Configurations from before the keys moved off clashes (adding a waypoint was N, also "decline the call"; push to
    /// talk was B, also the emote wheel): the old defaults become J and Z, once. The Java mod reads the same marker.
    fn migrate_keys(&mut self) {
        for (module, setting, from, to) in [("waypoints", "add", 78, 74), ("voice", "ptt", 66, 90)] {
            if let Some(s) = self.get_mut(module).and_then(|m| m.state.settings.iter_mut().find(|s| s.id == setting))
                && s.as_key() == from
            {
                s.set_key(to);
            }
        }
    }

    pub fn save(&mut self) {
        self.dirty = None;
        let Some(file) = &self.file else { return };
        let mut root = Map::new();
        for m in &self.all {
            let mut o = Map::new();
            o.insert("enabled".into(), Value::Bool(m.state.enabled));
            if m.state.favorite {
                o.insert("favorite".into(), Value::Bool(true));
            }
            if let Some(h) = &m.state.hud {
                o.insert("x".into(), serde_json::json!(h.fx));
                o.insert("y".into(), serde_json::json!(h.fy));
            }
            let settings: Map<String, Value> = m.state.all_settings().map(|s| (s.id.to_owned(), s.save())).collect();
            o.insert("settings".into(), Value::Object(settings));
            root.insert(m.state.id.to_owned(), Value::Object(o));
        }
        root.insert(KEYS_V2.to_owned(), Value::Bool(true));
        let text = serde_json::to_string_pretty(&Value::Object(root)).unwrap_or_default();
        let write = || -> std::io::Result<()> {
            std::fs::create_dir_all(file.parent().unwrap_or(file))?;
            let temp = file.with_extension("json.tmp");
            std::fs::write(&temp, text.as_bytes())?;
            std::fs::rename(&temp, file)
        };
        if let Err(e) = write() {
            log::warn!("Native: could not save {} ({e})", file.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hud_fits_the_screen_once_and_never_shrinks() {
        // 1080p at the game's automatic GUI scale (4): Native UI 1.42 px per unit, a 1.7x HUD
        assert_eq!(screen_fit(4.0, 1080.0 / 760.0), 1.7);
        // a GUI scale picked smaller than the screen: never below the default size
        assert_eq!(screen_fit(2.0, 1080.0 / 760.0), 1.0);
        // 4K at its automatic GUI scale (9): capped at 2x
        assert_eq!(screen_fit(9.0, 2160.0 / 760.0), 1.9);
        assert_eq!(screen_fit(12.0, 1.0), 2.0);
        // unknown
        assert_eq!(screen_fit(0.0, 1.4), 0.0);

        let dir = std::env::temp_dir().join(format!("native-modules-fit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut m = Modules::new(Some(dir.clone()));
        assert!(!m.had_saved_layout());
        assert!(m.fit_to_screen(1.7));
        let fps = m.get("fps").and_then(|f| f.state.hud.as_ref()).map(|h| h.scale());
        assert!(fps.is_some_and(|s| (s - 1.7).abs() < 1e-4), "{fps:?}");
        m.save();
        assert!(Modules::new(Some(dir.clone())).had_saved_layout());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn choices_survive_a_save_and_a_load() {
        let dir = std::env::temp_dir().join(format!("native-modules-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut m = Modules::new(Some(dir.clone()));
        // The Java mod's defaults: FPS, Keystrokes, Scoreboard, Boss Bar, Lag Free, the watermark, Voice Chat, the Voice
        // Overlay, Now Playing, Discord RPC, Emotes and Waypoints on (Markers hidden from the mod menu for now).
        let on: Vec<_> = m.all.iter().filter(|m| m.state.enabled).map(|m| m.state.id).collect();
        assert_eq!(
            on,
            vec!["fps", "keystrokes", "scoreboard", "bossbar", "bgfps", "watermark", "voice", "voice-overlay", "now-playing", "discord-rpc", "emotes", "waypoints"]
        );
        let fps = m.get_mut("fps").unwrap();
        fps.state.enabled = false;
        fps.state.hud.as_mut().unwrap().fx = 0.75;
        m.save();
        let text = std::fs::read_to_string(dir.join("config/native-modules.json")).unwrap();
        assert!(text.contains("\"style\": \"Card\""));
        let back = Modules::new(Some(dir.clone()));
        let fps = back.get("fps").unwrap();
        assert!(!fps.state.enabled);
        assert_eq!(fps.state.hud.as_ref().unwrap().fx, 0.75);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
