//! `MenuView`: the Native menu (Right Shift): a floating icon rail on the
//! left, a small toolbar and one big panel with the client mods, the
//! cosmetics locker and the UI settings. Same glass look as the launcher.
#![allow(dead_code)]

mod name_style;
mod appearance;

use super::module::{GameView, Module, label};
use super::modules::Modules;
use super::locker::{Locker, LockerAct};
use super::screenshots::Screenshots;
use super::music_view::MusicView;
use super::scroll::Scroll;
use super::setting::{Kind, Setting};
use super::textfield::TextField;
use super::ui::{self, Ui};
use super::uiconfig::UiConfig;
use super::widgets::Widgets;
use horizon_client::native_ui::{Canvas, Image, assets, font, icons, theme};
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

pub const TABS: [&str; 7] = ["Mods", "Wardrobe", "Emotes", "Settings", "Screenshots", "Music", "Waypoints"];
/// The order the nav bar shows the tabs in (Emotes & Cosmetics are unified inside Wardrobe; the TAB_* numbers stay stable).
const NAV_ORDER: [usize; 6] = [0, 1, 6, 3, 4, 5];
const TAB_ICONS: [u32; 7] = [
    theme::I_NAV_MODS,
    theme::I_NAV_LOCKER,
    theme::I_SMILE,
    theme::I_NAV_SETTINGS,
    icons::CAMERA,
    icons::MUSIC,
    theme::I_MAP_PIN,
];
pub const TAB_MODS: usize = 0;
pub const TAB_LOCKER: usize = 1;
pub const TAB_COSMETICS: usize = 1;
pub const TAB_EMOTES: usize = 2;
pub const TAB_SETTINGS: usize = 3;
pub const TAB_SHOTS: usize = 4;
pub const TAB_MUSIC: usize = 5;
pub const TAB_WAYPOINTS: usize = 6;
const CHIPS: [&str; 7] = ["All", "New", "Favorites", "HUD", "Mechanic", "Visual", "Settings"];
const CHIP_ICONS: [u32; 7] = [theme::I_GRID, theme::I_SPARKLES, theme::I_HEART, theme::I_LAYOUT, theme::I_MOUSE, theme::I_EYE, theme::I_SLIDERS];
/// Mods new in this version: a NEW badge on their card and the New category.
const NEW_MODS: [&str; 6] = ["waypoints", "damage-tint", "hitbox-colours", "no-hurt-cam", "voice", "emotes"];
const NEW_RED: u32 = 0xFFEF4444;
pub const PANEL_BG: u32 = 0xFF101010;
pub const CARD: u32 = 0xFF0A0A0A;
pub const CARD_HOVER: u32 = 0xFF202020;
/// Card state colours (everything else stays monochrome like the rest of the Native UI).
const ON: u32 = 0xFF22C55E;
const OFF: u32 = 0xFFEF4444;
const LOGO_KEY: u64 = 0x4D45_4E55_4C4F_474F;

/// What the menu asks the game to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    Close,
    EditHud,
    /// Open the menu on a tab.
    OpenMenu(usize),
    /// Open a module's own page in the menu.
    OpenMod(String),
    OpenRelay,
    OpenOnboarding,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Keybind,
    Options,
    Appearance,
}

#[derive(Clone, Debug)]
struct SavedProfile {
    name: String,
    modules: Map<String, Value>,
}

struct Profiles {
    loaded: bool,
    active: String,
    list: Vec<SavedProfile>,
    renaming: Option<usize>,
    rename_field: TextField,
    scroll: Scroll,
}

impl Default for Profiles {
    fn default() -> Self {
        let mut rename_field = TextField::new("menu:profile:rename");
        rename_field.max_length = 24;
        rename_field.bare = true;
        Profiles {
            loaded: false,
            active: "Default".to_owned(),
            list: vec![SavedProfile { name: "Default".to_owned(), modules: Map::new() }],
            renaming: None,
            rename_field,
            scroll: Scroll::new("menu:profiles"),
        }
    }
}

impl Profiles {
    fn file(game_dir: Option<&std::path::Path>) -> Option<PathBuf> {
        game_dir.map(|d| d.join("config").join("native-profiles.json"))
    }

    fn ensure_loaded(&mut self, game_dir: Option<&std::path::Path>, mods: &Modules) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        if let Some(path) = Self::file(game_dir)
            && let Ok(text) = std::fs::read_to_string(path)
            && let Ok(root) = serde_json::from_str::<Value>(&text)
        {
            let mut loaded_list = Vec::new();
            if let Some(arr) = root.get("profiles").and_then(Value::as_array) {
                for entry in arr {
                    if let Some(name) = entry.get("name").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
                        let modules = entry.get("modules").and_then(Value::as_object).cloned().unwrap_or_default();
                        loaded_list.push(SavedProfile { name: name.to_owned(), modules });
                    }
                }
            }
            if !loaded_list.is_empty() {
                // The first row is the base profile whatever it is called (it can be renamed, never deleted), so a
                // list without one named "Default" is fine: adding one back would duplicate a renamed Default.
                self.list = loaded_list;
                if let Some(act) = root.get("active").and_then(Value::as_str)
                    && self.list.iter().any(|p| p.name == act)
                {
                    self.active = act.to_owned();
                } else {
                    self.active = self.list[0].name.clone();
                }
                return;
            }
        }
        self.list = vec![SavedProfile { name: "Default".to_owned(), modules: snapshot_modules(mods) }];
        self.active = "Default".to_owned();
    }

    fn save(&self, game_dir: Option<&std::path::Path>) {
        let Some(path) = Self::file(game_dir) else { return };
        let profiles: Vec<Value> = self
            .list
            .iter()
            .map(|p| json!({ "name": p.name, "modules": Value::Object(p.modules.clone()) }))
            .collect();
        let text = serde_json::to_string_pretty(&json!({ "version": 1, "active": self.active, "profiles": profiles })).unwrap_or_default();
        let tmp = path.with_extension("json.tmp");
        let _ = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|_| std::fs::write(&tmp, text))
            .and_then(|_| std::fs::rename(&tmp, &path));
    }

    fn update_active(&mut self, mods: &Modules) {
        let snap = snapshot_modules(mods);
        if let Some(p) = self.list.iter_mut().find(|p| p.name == self.active) {
            p.modules = snap;
        }
    }

    fn switch_to(&mut self, idx: usize, mods: &mut Modules, game_dir: Option<&std::path::Path>) {
        if idx >= self.list.len() {
            return;
        }
        self.update_active(mods);
        let target_name = self.list[idx].name.clone();
        let target_data = self.list[idx].modules.clone();
        self.active = target_name;
        if !target_data.is_empty() {
            apply_modules(mods, &target_data);
            mods.changed();
        }
        self.save(game_dir);
    }

    fn create_from_current(&mut self, mods: &Modules, game_dir: Option<&std::path::Path>) {
        self.update_active(mods);
        let name = (1..)
            .map(|n| format!("Profile {n}"))
            .find(|cand| !self.list.iter().any(|p| p.name.eq_ignore_ascii_case(cand)))
            .unwrap_or_else(|| "Profile".to_owned());
        self.list.push(SavedProfile { name: name.clone(), modules: snapshot_modules(mods) });
        self.active = name;
        self.save(game_dir);
    }

    fn delete(&mut self, idx: usize, mods: &mut Modules, game_dir: Option<&std::path::Path>) {
        if idx == 0 || idx >= self.list.len() {
            return;
        }
        let was_active = self.list[idx].name == self.active;
        self.list.remove(idx);
        if self.renaming == Some(idx) {
            self.renaming = None;
        }
        if was_active {
            self.active = self.list[0].name.clone();
            if !self.list[0].modules.is_empty() {
                apply_modules(mods, &self.list[0].modules);
                mods.changed();
            }
        }
        self.save(game_dir);
    }

    fn commit_rename(&mut self, idx: usize, game_dir: Option<&std::path::Path>) {
        if idx >= self.list.len() {
            self.renaming = None;
            return;
        }
        let typed = self.rename_field.value().trim().to_owned();
        if !typed.is_empty() && !self.list.iter().enumerate().any(|(i, p)| i != idx && p.name.eq_ignore_ascii_case(&typed)) {
            if self.list[idx].name == self.active {
                self.active = typed.clone();
            }
            self.list[idx].name = typed;
            self.save(game_dir);
        }
        self.renaming = None;
    }
}

fn snapshot_modules(mods: &Modules) -> Map<String, Value> {
    let mut root = Map::new();
    for m in &mods.all {
        let mut o = Map::new();
        o.insert("enabled".into(), Value::Bool(m.state.enabled));
        if m.state.favorite {
            o.insert("favorite".into(), Value::Bool(true));
        }
        if let Some(h) = &m.state.hud {
            o.insert("x".into(), json!(h.fx));
            o.insert("y".into(), json!(h.fy));
        }
        let settings: Map<String, Value> = m.state.all_settings().map(|s| (s.id.to_owned(), s.save())).collect();
        o.insert("settings".into(), Value::Object(settings));
        root.insert(m.state.id.to_owned(), Value::Object(o));
    }
    root
}

fn apply_modules(mods: &mut Modules, data: &Map<String, Value>) {
    for m in &mut mods.all {
        let Some(o) = data.get(m.state.id).and_then(Value::as_object) else {
            continue;
        };
        if let Some(on) = o.get("enabled").and_then(Value::as_bool) {
            m.set_enabled(on);
        }
        m.state.favorite = o.get("favorite").and_then(Value::as_bool).unwrap_or(false);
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
    }
}


pub struct Menu {
    pub tab: usize,
    chip: usize,
    result_key: String,
    list_view: bool,
    profiles_open: bool,
    selected: Option<String>,
    search: TextField,
    grid: Scroll,
    detail: Scroll,
    prefs: Scroll,
    pub widgets: Widgets,
    shown_at: f64,
    page_at: f64,
    grid_at: f64,
    first: bool,
    sample: GameView,
    folded: HashSet<String>,
    logo: Option<Arc<Image>>,
    backdrop: Option<Arc<Image>>,
    confirm_reset: bool,
    shots: Screenshots,
    music: MusicView,
    locker: Locker,
    waypoints: super::waypoints_view::WaypointsView,
    /// The menu is over a world (the Emotes page can play an emote there).
    in_world: bool,
    who: String,
    /// The instance folder (screenshots live under it).
    pub game_dir: Option<std::path::PathBuf>,
    s_notify: Setting,
    s_activity: Setting,
    s_scale: Setting,
    s_menu: Setting,
    s_chat: Setting,
    s_emote: Setting,
    s_play: Setting,
    s_next: Setting,
    s_prev: Setting,
    scale_dragged: bool,
    /// Saved module setups (config/native-profiles.json).
    profiles: Profiles,
    name_style: name_style::Editor,
    appearance: appearance::Editor,
    /// Enabled mods first in the grid.
    sort_enabled: bool,
    /// Full-colour artwork: the Emotes button and the Markers pin.
    art_emotes: Option<Arc<Image>>,
    art_markers: Option<Arc<Image>>,
}

impl Default for Menu {
    fn default() -> Self {
        Self::new()
    }
}

impl Menu {
    /// A menu for the instance in `game_dir`.
    pub fn new_in(game_dir: Option<std::path::PathBuf>) -> Self {
        let mut menu = Self::new();
        menu.game_dir = game_dir;
        menu
    }

    pub fn new() -> Self {
        let mut search = TextField::new("menu:search");
        search.max_length = 64;
        search.bare = true;
        Menu {
            tab: TAB_MODS,
            chip: 0,
            result_key: String::new(),
            list_view: false,
            profiles_open: false,
            selected: None,
            search,
            grid: Scroll::new("grid"),
            detail: Scroll::new("detail"),
            prefs: Scroll::new("prefs"),
            widgets: Widgets::default(),
            shown_at: 0.0,
            page_at: 0.0,
            grid_at: 0.0,
            first: true,
            sample: GameView::sample(),
            folded: HashSet::new(),
            logo: Image::decode(assets::LOGO),
            backdrop: Image::decode(assets::HUD_BACKGROUND),
            confirm_reset: false,
            shots: Screenshots::new(),
            music: MusicView::new(),
            locker: Locker::new(),
            waypoints: super::waypoints_view::WaypointsView::new(),
            in_world: false,
            who: String::new(),
            game_dir: None,
            s_notify: Setting::bool("notify", "Message notifications in game", true),
            s_activity: Setting::bool("activity", "Show friends what I'm playing", true),
            s_scale: Setting::num("scale", "UI size", 1.0, 0.75, 1.5, 0.05, "x"),
            s_menu: Setting::key("menukey", "Menu key", 344),
            s_chat: Setting::key("chatkey", "Chat key", 89),
            s_emote: Setting::key("emotekey", "Emote wheel", 66),
            s_play: Setting::key("musicplay", "Music: play / pause", -1),
            s_next: Setting::key("musicnext", "Music: next song", -1),
            s_prev: Setting::key("musicprev", "Music: previous song", -1),
            scale_dragged: false,
            profiles: Profiles::default(),
            name_style: name_style::Editor::new(),
            appearance: appearance::Editor::new(),
            sort_enabled: true,
            art_emotes: Image::decode(assets::ICON_EMOTES),
            art_markers: Image::decode(assets::ICON_MARKER_NORMAL),
        }
    }

    /// Called when the menu opens: the intro animation plays again.
    pub fn opened(&mut self, now: f64) {
        self.shown_at = now;
        self.page_at = now;
        self.grid_at = now;
        self.widgets.listening = None;
        self.confirm_reset = false;
        self.first = false;
        self.profiles.renaming = None;
    }

    /// Esc: closes the innermost thing first. True when it was consumed (the menu stays open).
    pub fn escape(&mut self, ui: &mut Ui) -> bool {
        if self.tab == TAB_SETTINGS && (self.name_style.close_input(ui) || self.appearance.close_input(ui)) {
            return true;
        }
        if self.widgets.escape() {
            return true;
        }
        if self.profiles.renaming.take().is_some() {
            ui.focus = None;
            return true;
        }
        if self.tab == TAB_LOCKER && self.locker.escape(ui) {
            return true;
        }
        if self.search.focused(ui) {
            ui.focus = None;
            if !self.search.is_empty() {
                self.search.clear();
            }
            return true;
        }
        if self.profiles_open && self.tab == TAB_MODS && self.selected.is_none() {
            self.profiles_open = false;
            return true;
        }
        if self.confirm_reset {
            self.confirm_reset = false;
            return true;
        }
        if self.tab == TAB_SHOTS && self.shots.escape() {
            return true;
        }
        if self.tab == TAB_MUSIC && self.music.escape(ui) {
            return true;
        }
        if self.tab == TAB_WAYPOINTS && self.waypoints.escape(ui) {
            return !self.waypoints.consume_close_host();
        }
        if self.selected.is_some() {
            self.selected = None;
            self.page_at = ui.now;
            return true;
        }
        false
    }

    /// A click on this page may need the clipboard (Waypoints: Paste coordinates).
    pub fn wants_clipboard(&self) -> bool {
        self.tab == TAB_WAYPOINTS
    }

    pub fn open_tab(&mut self, t: usize, now: f64) {
        self.waypoints.cancel_quick_create();
        self.set_tab(t, now);
    }

    /// Opens the floating "Create A Waypoint" modal directly over the live world.
    pub fn open_waypoint_create(&mut self, pos: [f64; 3], dim: &str, now: f64) {
        self.tab = TAB_WAYPOINTS;
        self.selected = None;
        self.widgets.listening = None;
        self.confirm_reset = false;
        self.profiles.renaming = None;
        self.shown_at = now;
        self.waypoints.open_quick_create(pos, dim);
    }

    /// Jumps to a module's own page (settings + live preview) in the mods tab.
    pub fn open_mod(&mut self, id: &str, now: f64) {
        self.waypoints.cancel_quick_create();
        self.set_tab(TAB_MODS, now);
        self.selected = Some(id.to_owned());
        self.detail.reset();
        self.page_at = now;
        self.widgets.listening = None;
    }

    fn set_tab(&mut self, t: usize, now: f64) {
        let mut t = t;
        if t == TAB_EMOTES {
            t = TAB_LOCKER;
            self.locker.open_emotes(now);
        }
        if self.tab == t {
            return;
        }
        self.tab = t;
        if t == TAB_SHOTS {
            self.shots.stale();
        }
        if t == TAB_LOCKER {
            self.locker.opened();
        }
        if t == TAB_WAYPOINTS {
            self.waypoints.opened();
        }
        self.selected = None;
        self.widgets.listening = None;
        self.confirm_reset = false;
        self.page_at = now;
        self.grid_at = now;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, ui: &mut Ui, c: &mut Canvas, mods: &mut Modules, cfg: &mut UiConfig, who: Option<&str>, in_world: bool) -> Action {
        let mut action = Action::None;
        self.who = who.unwrap_or("").to_owned();
        self.in_world = in_world;
        self.profiles.ensure_loaded(self.game_dir.as_deref(), mods);
        let (w_all, h_all) = (c.width(), c.height());
        if self.tab == TAB_WAYPOINTS && self.waypoints.is_quick_modal() {
            if self.waypoints.draw_quick_modal(ui, c, w_all, h_all) {
                return Action::Close;
            }
            return Action::None;
        }
        c.fill(0.0, 0.0, w_all, h_all, theme::page());
        let margin = (w_all * 0.027).clamp(12.0, 38.0);
        let width = (w_all - 2.0 * margin).max(0.0);
        let top_action = self.draw_top_bar(ui, c, margin, width, who);
        if top_action != Action::None {
            return top_action;
        }

        let page_y = self.draw_navigation(ui, c, margin, 66.0, width) + 13.0;
        let page_h = h_all - page_y - margin;
        if page_h < 32.0 {
            return Action::None;
        }
        let pe = ease(clamp01(((ui.now - self.page_at) / 220.0) as f32));
        c.push_alpha(pe);
        match self.tab {
            TAB_MODS => {
                if let Some(id) = self.selected.clone() {
                    let a = self.mod_page(ui, c, mods, cfg, &id, margin, page_y, width, page_h);
                    if a != Action::None {
                        action = a;
                    }
                } else {
                    self.draw_mods_page(ui, c, mods, margin, page_y, width, page_h);
                }
            }
            TAB_LOCKER | TAB_SHOTS | TAB_MUSIC | TAB_WAYPOINTS => {
                let a = self.other_tab(ui, c, cfg, mods, margin, page_y, width, page_h);
                if a != Action::None {
                    action = a;
                }
            }
            _ => {
                let a = self.settings(ui, c, mods, cfg, who, margin, page_y, width, page_h);
                if a != Action::None {
                    action = a;
                }
            }
        }
        c.pop_alpha();
        action
    }

    fn draw_top_bar(&mut self, ui: &mut Ui, c: &mut Canvas, x: f32, width: f32, who: Option<&str>) -> Action {
        c.fill(0.0, 0.0, c.width(), 60.0, theme::surface());
        c.fill(0.0, 59.0, c.width(), 1.0, theme::hairline());
        c.icon(icons::for_module("watermark", u32::MAX), 28.0, x + 14.0, 30.0, theme::text_strong());
        c.text(font::BOLD, 18.0, "Native", x + 39.0, 19.0, theme::text_strong());
        let right = x + width;
        let close = super::servers_view::tr("gui.close", "Close");
        if ui.icon_button(c, "menu:close", right - 44.0, 8.0, 44.0, theme::I_X, Some(&close)) {
            return Action::Close;
        }
        if ui.button(c, "menu:tb:hud", right - 176.0, 8.0, 120.0, 44.0, "Edit HUD", theme::I_MOVE, ui::BTN_GLASS) {
            return Action::EditHud;
        }
        if width >= 490.0
            && let Some(who) = who
        {
            avatar(c, who, right - 216.0, 14.0, 32.0, 7.0);
            if ui.hover(c, right - 216.0, 14.0, 32.0, 32.0) {
                ui.tip(who);
            }
        }
        Action::None
    }

    fn draw_navigation(&mut self, ui: &mut Ui, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let count = NAV_ORDER.len();
        let compact = w < count as f32 * 120.0;
        let (gap, h) = if compact { (4.0, 54.0) } else { (6.0, 47.0) };
        let cell = (w - (count - 1) as f32 * gap) / count as f32;
        for (i, &item) in NAV_ORDER.iter().enumerate() {
            let bx = x + i as f32 * (cell + gap);
            let tab_name = if compact && cell < 85.0 && item == TAB_SHOTS { "Shots" } else { TABS[item] };
            let clicked = if compact {
                compact_tab(ui, c, &format!("menu:tab:{item}"), bx, y, cell, h, TAB_ICONS[item], tab_name, self.tab == item)
            } else {
                nav_tab(ui, c, &format!("menu:tab:{item}"), bx, y, cell, h, TAB_ICONS[item], tab_name, self.tab == item)
            };
            if clicked {
                self.set_tab(item, ui.now);
            }
        }
        let end = y + h + gap;
        c.fill(x, end, w, 1.0, theme::hairline());
        end
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_mods_page(&mut self, ui: &mut Ui, c: &mut Canvas, mods: &mut Modules, x: f32, y: f32, w: f32, h: f32) {
        let (size, gap) = (42.0, 6.0);
        let tools_w = size * 4.0 + gap * 3.0;
        let right = x + w - tools_w;
        self.draw_search(ui, c, x, y, (right - x - 12.0).max(80.0), size);
        if pill_icon(ui, c, "menu:tb:grid", right, y, size, theme::I_GRID, !self.list_view, Some("Grid")) {
            self.list_view = false;
        }
        if pill_icon(ui, c, "menu:tb:list", right + size + gap, y, size, theme::I_LIST, self.list_view, Some("List")) {
            self.list_view = true;
        }
        let sort_tip = if self.sort_enabled { "Enabled first" } else { "Default order" };
        if pill_icon(ui, c, "menu:tb:sort", right + 2.0 * (size + gap), y, size, theme::I_SLIDERS, self.sort_enabled, Some(sort_tip)) {
            self.sort_enabled = !self.sort_enabled;
        }
        if pill_icon(ui, c, "menu:tb:profiles", right + 3.0 * (size + gap), y, size, theme::I_LAYERS, self.profiles_open, Some("Profiles")) {
            self.profiles_open = !self.profiles_open;
        }
        let filters_y = y + size + 12.0;
        if self.profiles_open {
            self.profiles_list(ui, c, mods, x, filters_y + 10.0, w, (y + h - filters_y - 10.0).max(40.0));
            return;
        }
        let grid_y = self.filters(ui, c, x, filters_y, w) + 13.0;
        if grid_y < y + h {
            self.mods_grid(ui, c, mods, x, grid_y, (w - 6.0).max(0.0), y + h - grid_y);
        }
    }

    /// The tabs another part of the port draws (locker, screenshots, music, waypoints).
    fn other_tab(&mut self, ui: &mut Ui, c: &mut Canvas, cfg: &mut UiConfig, mods: &mut Modules, x: f32, y: f32, w: f32, h: f32) -> Action {
        if self.tab == TAB_MUSIC {
            self.music.draw(ui, c, cfg, x, y, w, h);
            return Action::None;
        }
        if self.tab == TAB_SHOTS {
            self.shots.draw(ui, c, self.game_dir.as_deref(), x, y, w, h);
            return Action::None;
        }
        if self.tab == TAB_LOCKER {
            let who = self.who.clone();
            return if matches!(self.locker.draw(ui, c, &who, self.page_at, x, y, w, h, self.in_world), LockerAct::Close) {
                Action::Close
            } else {
                Action::None
            };
        }
        if self.tab == TAB_WAYPOINTS {
            self.waypoints.draw(ui, c, mods, x, y, w, h);
            return Action::None;
        }
        empty(c, x, y, w, h.min(260.0), theme::I_SPARKLES, "Coming soon", "This page is still being ported to the Rust Edition.");
        Action::None
    }

    fn draw_search(&mut self, ui: &mut Ui, c: &mut Canvas, x: f32, y: f32, w: f32, h: f32) {
        let f = self.search.focused(ui);
        let fa = ui.anim_on("menu:search#f", f, 14.0);
        c.round(x, y, w, h, h / 2.0, theme::mix(theme::surface(), theme::panel_hover(), fa));
        c.outline(x, y, w, h, h / 2.0, 1.0, theme::mix(theme::hairline_strong(), theme::border_hover(), fa));
        c.icon(theme::I_SEARCH, 17.0, x + 19.0, y + h / 2.0, theme::text_muted());
        let clear = !self.search.is_empty();
        if ui.pressed && ui.hover(c, x, y, w - if clear { 32.0 } else { 0.0 }, h) {
            self.search.focus(ui);
            ui.focus_claimed = true;
        }
        self.search.draw(ui, c, x + 29.0, y, w - if clear { 61.0 } else { 34.0 }, h, "Search modules", 14.0);
        if clear && ui.icon_button(c, "menu:search:clear", x + w - 30.0, y + (h - 24.0) / 2.0, 24.0, theme::I_X, None) {
            self.search.clear();
            self.search.focus(ui);
            ui.focus_claimed = true;
        }
    }

    fn in_chip(m: &Module, chip: usize) -> bool {
        match chip {
            0 => true,
            1 => NEW_MODS.contains(&m.state.id),
            2 => m.state.favorite,
            _ => m.state.category == CHIPS[chip],
        }
    }

    /// `ModuleSearch.matches`.
    pub fn query_matches(m: &Module, q: &str) -> bool {
        let q = normalize(q);
        if q.is_empty() {
            return true;
        }
        let hay = format!("{} {} {}", m.state.id, label(m.state.name), label(m.state.description)).to_lowercase();
        q.split(' ').all(|word| hay.contains(word))
    }

    /// Mods hidden from the mod menu for now (stay registered so config & icon font indices remain stable).
    fn hidden(m: &Module) -> bool {
        m.state.id == "markers"
    }

    fn filtered(&self, mods: &Modules) -> Vec<usize> {
        let q = self.search.value();
        let mut out: Vec<usize> = mods
            .all
            .iter()
            .enumerate()
            .filter(|(_, m)| !Self::hidden(m) && Self::in_chip(m, self.chip) && Self::query_matches(m, &q))
            .map(|(i, _)| i)
            .collect();
        if self.sort_enabled {
            // stable: the default order within enabled and within disabled
            out.sort_by_key(|&i| !mods.all[i].state.enabled);
        }
        out
    }

    // ── Mods ─────────────────────────────────────────────────────────────

    #[allow(clippy::too_many_arguments)]
    fn mods_grid(&mut self, ui: &mut Ui, c: &mut Canvas, mods: &mut Modules, x: f32, y: f32, w: f32, h: f32) {
        let list = self.filtered(mods);
        let mut key = format!("{}:{}:{}:{}", normalize(&self.search.value()), self.chip, self.list_view, self.sort_enabled);
        for i in &list {
            key.push(':');
            key.push_str(mods.all[*i].state.id);
        }
        if key != self.result_key {
            self.result_key = key;
            self.grid.reset(); // Reset BEFORE drawing, even for an empty result set.
        }
        if list.is_empty() {
            if self.chip == 2 && self.search.value().trim().is_empty() {
                empty(c, x, y, w, h.min(260.0), theme::I_HEART, "No favorites yet", "Tap the heart on a mod to pin it here.");
            } else {
                empty(c, x, y, w, h.min(260.0), theme::I_SEARCH, "No mods found", "Try another search or category.");
            }
            return;
        }
        let gap = 12.0;
        let (cols, card_w, card_h);
        if self.list_view {
            cols = if w > 640.0 { 2 } else { 1 };
            card_w = (w - gap * (cols - 1) as f32) / cols as f32;
            card_h = 68.0;
        } else {
            cols = (((w + gap) / (205.0 + gap)) as usize).clamp(1, 6);
            card_w = (w - gap * (cols - 1) as f32) / cols as f32;
            card_h = 148.0;
        }
        let off = self.grid.begin(ui, c, x, y, w + 6.0, h);
        let mut opened: Option<String> = None;
        for (n, mi) in list.iter().enumerate() {
            let px = x + (n % cols) as f32 * (card_w + gap);
            let py = y + (n / cols) as f32 * (card_h + gap) - off;
            if py + card_h < y - 4.0 || py > y + h + 4.0 {
                continue;
            }
            let clicked = if self.list_view {
                self.list_row(ui, c, mods, *mi, px, py, card_w, card_h, n)
            } else {
                self.card(ui, c, mods, *mi, px, py, card_w, card_h, n)
            };
            if clicked {
                opened = Some(mods.all[*mi].state.id.to_owned());
            }
        }
        let rows = list.len().div_ceil(cols);
        self.grid.end(ui, c, rows as f32 * (card_h + gap) - gap);
        if let Some(id) = opened {
            self.open_mod(&id, ui.now);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn card(&mut self, ui: &mut Ui, c: &mut Canvas, mods: &mut Modules, mi: usize, x: f32, y: f32, w: f32, h: f32, index: usize) -> bool {
        let art = self.art_for(mods.all[mi].state.id);
        let m = &mut mods.all[mi];
        let id = format!("menu:card:{}", m.state.id);
        let e = ease(clamp01(((ui.now - self.grid_at - 20.0 - index.min(15) as f64 * 14.0) / 260.0) as f32));
        c.push_alpha(e);
        let y = y + (1.0 - e) * 8.0;
        let over = ui.hover(c, x, y, w, h);
        let hover = ui.anim_on(&format!("{id}#h"), over, 14.0);
        c.round(x, y, w, h, 12.0, theme::mix(theme::surface(), theme::panel_hover(), hover));
        c.outline(x, y, w, h, 12.0, 1.0, theme::mix(theme::hairline(), theme::hairline_strong(), hover));
        c.round(x + 12.0, y + 11.0, 37.0, 37.0, 8.0, theme::panel_pressed());
        let enabled = m.state.enabled;
        module_icon(
            c,
            art.as_ref(),
            &m.state,
            21.0,
            x + 30.5,
            y + 29.5,
            if enabled { theme::text_strong() } else { theme::text_secondary() },
        );
        let mut open = ui.clicked(c, &id, x, y, w - 35.0, h - 33.0);
        if heart(ui, c, &format!("{id}:fav"), &mut m.state.favorite, x + w - 34.0, y + 9.0, true) {
            open = false;
            mods.changed();
        }
        let m = &mut mods.all[mi];
        let name = c.ellipsize(font::SEMIBOLD, 15.0, &label(m.state.name), w - 24.0);
        c.text(font::SEMIBOLD, 15.0, &name, x + 12.0, y + 53.0, theme::text_strong());
        let desc = c.ellipsize(font::REGULAR, 12.0, &label(m.state.description), w - 24.0);
        c.text(font::REGULAR, 12.0, &desc, x + 12.0, y + 76.0, theme::text_secondary());
        c.fill(x + 11.0, y + h - 35.0, w - 22.0, 1.0, theme::hairline());
        if ui.icon_button(c, &format!("{id}:settings"), x + 7.0, y + h - 31.0, 27.0, theme::I_SETTINGS, Some("Module settings")) {
            open = true;
        }
        let enabled = m.state.enabled;
        if ui.toggle(c, &format!("{id}:toggle"), x + w - 45.0, y + h - 28.0, enabled) {
            m.set_enabled(!enabled);
            mods.changed();
        }
        c.pop_alpha();
        open
    }

    #[allow(clippy::too_many_arguments)]
    fn list_row(&mut self, ui: &mut Ui, c: &mut Canvas, mods: &mut Modules, mi: usize, x: f32, y: f32, w: f32, h: f32, index: usize) -> bool {
        let art = self.art_for(mods.all[mi].state.id);
        let m = &mut mods.all[mi];
        let id = format!("menu:row:{}", m.state.id);
        let e = ease(clamp01(((ui.now - self.grid_at - 40.0 - index as f64 * 18.0) / 280.0) as f32));
        c.push_alpha(e);
        let y = y + (1.0 - e) * 10.0;
        let over = ui.hover(c, x, y, w, h);
        let click = ui.clicked(c, &id, x, y, w - 96.0, h);
        let hv = ui.anim_on(&format!("{id}#h"), over, 14.0);
        let on = ui.anim_on(&format!("{id}#on"), m.state.enabled, 14.0);
        c.round(x, y, w, h, 12.0, theme::mix(theme::surface(), theme::panel_hover(), hv));
        c.outline(x, y, w, h, 12.0, 1.0, theme::mix(theme::hairline(), theme::border_hover(), hv));
        c.round(x + 12.0, y + 12.0, 36.0, 36.0, 10.0, theme::panel_pressed());
        c.outline(x + 12.0, y + 12.0, 36.0, 36.0, 10.0, 1.0, theme::mix(theme::hairline(), theme::hairline_strong(), on));
        module_icon(c, art.as_ref(), &m.state, 17.0, x + 30.0, y + 30.0, theme::mix(theme::text_secondary(), theme::text_strong(), on));
        let tw = w - 160.0;
        let name = c.ellipsize(font::SEMIBOLD, 13.0, &label(m.state.name), tw);
        c.text(font::SEMIBOLD, 13.0, &name, x + 60.0, y + 12.0, theme::text_strong());
        let desc = c.ellipsize(font::REGULAR, 11.0, &label(m.state.description), tw);
        c.text(font::REGULAR, 11.0, &desc, x + 60.0, y + 31.0, theme::text_muted());
        let mut fav_changed = heart(ui, c, &format!("{id}:fav"), &mut m.state.favorite, x + w - 84.0, y + 18.0, true);
        let enabled = m.state.enabled;
        let toggled = ui.toggle(c, &format!("{id}:t"), x + w - 46.0, y + 20.0, enabled);
        if toggled {
            m.set_enabled(!enabled);
            fav_changed = true;
        }
        if fav_changed {
            mods.changed();
        }
        c.pop_alpha();
        click && !fav_changed
    }

    /// Category tabs keep their labels on one row, with icons on wider windows.
    fn filters(&mut self, ui: &mut Ui, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let compact = w < CHIPS.len() as f32 * 106.0;
        let (gap, h) = (if compact { 4.0 } else { 6.0 }, 39.0);
        let cols = CHIPS.len();
        let item_w = (w - (cols - 1) as f32 * gap) / cols as f32;
        for (i, &name) in CHIPS.iter().enumerate() {
            let bx = x + (i % cols) as f32 * (item_w + gap);
            let by = y + (i / cols) as f32 * (h + gap);
            let selected = self.chip == i;
            let clicked = if compact {
                ui.button(
                    c,
                    &format!("menu:cat:{i}"),
                    bx,
                    by,
                    item_w,
                    h,
                    name,
                    0,
                    if selected { ui::BTN_PRIMARY } else { ui::BTN_GHOST },
                )
            } else {
                nav_tab(ui, c, &format!("menu:cat:{i}"), bx, by, item_w, h, CHIP_ICONS[i], name, selected)
            };
            if clicked && !selected {
                self.chip = i;
                self.grid.reset();
                self.grid_at = ui.now;
            }
        }
        y + CHIPS.len().div_ceil(cols) as f32 * (h + gap)
    }

    /// The colour artwork of a module, if it has one (Emotes: the masks, Markers: the pin).
    fn art_for(&self, id: &str) -> Option<Arc<Image>> {
        match id {
            "emotes" => self.art_emotes.clone(),
            "markers" => self.art_markers.clone(),
            _ => None,
        }
    }

    /// Saved module setups: switch with a click, rename / delete on hover, "+" saves the current setup as a new one.
    #[allow(clippy::too_many_arguments)]
    fn profiles_list(&mut self, ui: &mut Ui, c: &mut Canvas, mods: &mut Modules, x: f32, y: f32, w: f32, h: f32) {
        c.fill(x + 6.0, y - 8.0, w - 12.0, 1.0, theme::hairline());
        c.text(font::SEMIBOLD, 10.0, "PROFILES", x + 6.0, y + 6.0, theme::text_muted());
        let gd = self.game_dir.clone();
        if ui.icon_button(c, "menu:prof:new", x + w - 28.0, y, 24.0, theme::I_PLUS, Some("Save as new profile")) {
            self.profiles.create_from_current(mods, gd.as_deref());
        }
        let (ly, lh, rh) = (y + 30.0, h - 30.0, 30.0);
        let off = self.profiles.scroll.begin(ui, c, x, ly, w, lh);
        let (mut switch, mut delete, mut commit) = (None, None, None);
        let count = self.profiles.list.len();
        for i in 0..count {
            let ry = ly + i as f32 * (rh + 2.0) - off;
            if ry + rh < ly - 2.0 || ry > ly + lh + 2.0 {
                continue;
            }
            let name = self.profiles.list[i].name.clone();
            let is_act = name == self.profiles.active;
            let id = format!("menu:prof:{i}");
            let over = ui.hover(c, x, ry, w, rh);
            let hv = ui.anim_on(&format!("{id}#h"), over, 14.0);
            let on = ui.anim_on(&format!("{id}#on"), is_act, 16.0);
            c.round(x, ry, w, rh, 9.0, theme::mix(theme::alpha(theme::subtle_hover(), hv * 0.7), theme::panel_pressed(), on));
            if on > 0.01 {
                c.round(x - 5.0, ry + (rh - 14.0 * on) / 2.0, 3.0, 14.0 * on, 1.5, theme::alpha(theme::accent(), on));
            }
            if self.profiles.renaming == Some(i) {
                let done = self.profiles.rename_field.draw(ui, c, x + 8.0, ry + 2.0, w - 16.0, rh - 4.0, "Profile name", 12.0);
                if done || (ui.pressed && !ui.hover(c, x, ry, w, rh)) {
                    commit = Some(i);
                }
                continue;
            }
            let fg = theme::mix(theme::mix(theme::text_secondary(), theme::text_strong(), hv), theme::text_strong(), on);
            let icons_w = if over { if i == 0 { 26.0 } else { 50.0 } } else { 8.0 };
            c.icon(theme::I_LAYERS, 13.0, x + 20.0, ry + rh / 2.0, fg);
            let shown = c.ellipsize(font::SEMIBOLD, 12.0, &name, w - 40.0 - icons_w);
            let th = c.line_height(font::SEMIBOLD, 12.0);
            c.text(font::SEMIBOLD, 12.0, &shown, x + 36.0, ry + (rh - th) / 2.0, fg);
            let mut took = false;
            if over {
                let px = x + w - 26.0;
                if ui.icon_button(c, &format!("{id}:ren"), px, ry + 3.0, 24.0, theme::I_PENCIL, Some("Rename")) {
                    self.profiles.renaming = Some(i);
                    self.profiles.rename_field.set(&name);
                    self.profiles.rename_field.select_all();
                    self.profiles.rename_field.focus(ui);
                    took = true;
                }
                if i > 0 && ui.icon_button(c, &format!("{id}:del"), px - 24.0, ry + 3.0, 24.0, theme::I_TRASH, Some("Delete")) {
                    delete = Some(i);
                    took = true;
                }
            }
            if !took && ui.clicked(c, &id, x, ry, w - icons_w, rh) && !is_act {
                switch = Some(i);
            }
        }
        self.profiles.scroll.end(ui, c, count as f32 * (rh + 2.0) - 2.0);
        if let Some(i) = commit {
            self.profiles.commit_rename(i, gd.as_deref());
            ui.focus = None;
        }
        if let Some(i) = delete {
            self.profiles.delete(i, mods, gd.as_deref());
        } else if let Some(i) = switch {
            self.profiles.switch_to(i, mods, gd.as_deref());
        }
    }

    // ── A module's page ──────────────────────────────────────────────────

    /// A mod's settings on a dedicated full page: header with back button, enable switch, live preview, settings, and appearance.
    #[allow(clippy::too_many_arguments)]
    fn mod_page(&mut self, ui: &mut Ui, c: &mut Canvas, mods: &mut Modules, cfg: &mut UiConfig, id: &str, x: f32, y: f32, w: f32, h: f32) -> Action {
        let Some(mi) = mods.all.iter().position(|m| m.state.id == id) else {
            self.selected = None;
            return Action::None;
        };
        let mut action = Action::None;
        let hh = 60.0;

        // Top header bar.
        let (back_w, back_h) = (92.0, 34.0);
        let (back_x, back_y) = (x + 20.0, y + (hh - back_h) / 2.0);
        if ui.button(c, "menu:page:back", back_x, back_y, back_w, back_h, "Back", theme::I_ARROW_LEFT, ui::BTN_GHOST) {
            self.selected = None;
            self.page_at = ui.now;
            return Action::None;
        }
        let div_x = back_x + back_w + 14.0;
        c.fill(div_x, y + 16.0, 1.0, hh - 32.0, theme::hairline());

        let (name, category, icon, icon_tint, enabled, is_hud) = {
            let m = &mods.all[mi];
            (label(m.state.name), m.state.category, m.state.icon, m.state.icon_tint(), m.state.enabled, m.is_hud())
        };
        let ic = 36.0;
        let (ix, iy) = (div_x + 16.0, y + (hh - ic) / 2.0);
        if let Some(art) = self.art_for(id) {
            c.round(ix, iy, ic, ic, 10.0, theme::panel());
            c.outline(ix, iy, ic, ic, 10.0, 1.0, if enabled { theme::hairline_strong() } else { theme::hairline() });
            let s = 24.0;
            c.image(&art, ix + (ic - s) / 2.0, iy + (ic - s) / 2.0, s, s, [0.0, 0.0, 1.0, 1.0], icon_tint.unwrap_or(0xFFFFFFFF));
        } else {
            c.round(ix, iy, ic, ic, 10.0, theme::panel());
            c.outline(ix, iy, ic, ic, 10.0, 1.0, if enabled { theme::hairline_strong() } else { theme::hairline() });
            let ink = icon_tint.unwrap_or_else(|| if enabled { theme::text_strong() } else { theme::text_secondary() });
            c.icon(icon, 18.0, ix + ic / 2.0, iy + ic / 2.0, ink);
        }
        let tx = ix + ic + 12.0;
        c.text(font::SEMIBOLD, 15.0, &name, tx, y + 15.0, theme::text_strong());
        c.text(font::MEDIUM, 10.0, &category.to_uppercase(), tx, y + 34.0, theme::text_muted());
        let heart_x = tx + c.text_width(font::SEMIBOLD, 15.0, &name) + 12.0;
        if heart(ui, c, "menu:page:fav", &mut mods.all[mi].state.favorite, heart_x, y + 18.0, true) {
            mods.changed();
        }

        // Header action buttons (right aligned).
        let pad = 20.0;
        let (state_w, state_h) = (104.0, 34.0);
        let (state_x, state_y) = (x + w - pad - state_w, y + (hh - state_h) / 2.0);
        if state_button(ui, c, &format!("menu:page:on:{id}"), state_x, state_y, state_w, state_h, enabled, 10.0) {
            mods.all[mi].set_enabled(!enabled);
            mods.changed();
        }
        let mut cur_right = state_x;
        if is_hud {
            let hud_w = 116.0;
            let hud_x = cur_right - 10.0 - hud_w;
            if ui.button(c, "menu:page:hud", hud_x, state_y, hud_w, state_h, "Edit HUD", theme::I_MOVE, ui::BTN_PRIMARY) {
                if !mods.all[mi].state.enabled {
                    mods.all[mi].set_enabled(true);
                    mods.changed();
                }
                action = Action::EditHud;
            }
            cur_right = hud_x;
        }
        let reset_w = 138.0;
        let reset_x = cur_right - 10.0 - reset_w;
        if ui.button(c, "menu:page:reset", reset_x, state_y, reset_w, state_h, "Reset Settings", theme::I_RESET, ui::BTN_GHOST) {
            mods.all[mi].reset_settings();
            if mods.all[mi].state.id == "emotes" {
                let k = super::emotes_module::raw_wheel_key(mods, cfg);
                if cfg.emote_key != k {
                    cfg.emote_key = k;
                    cfg.save();
                }
                mods.save();
            } else {
                mods.changed();
            }
        }

        // Content: settings on the left, a tall live preview on the right (stacked on narrow windows).
        let (bx, by, bw, bh) = (x + pad, y + hh + 4.0, w - pad * 2.0, h - hh - 20.0);
        let gap = 16.0;
        if !mods.all[mi].has_preview() {
            // Nothing to preview: the options fill the page edge to edge, lined up with the header.
            self.settings_panel(ui, c, mods, cfg, mi, bx, by, bw, bh);
        } else if bw >= 640.0 {
            let lw = (bw * 0.56).clamp(340.0, 600.0).min(bw - 200.0).max(340.0);
            self.settings_panel(ui, c, mods, cfg, mi, bx, by, lw, bh);
            self.stage(ui, c, mods, mi, bx + lw + gap, by, bw - lw - gap, bh);
        } else {
            let stage_h = (bh * 0.38).clamp(120.0, 200.0);
            self.stage(ui, c, mods, mi, bx, by, bw, stage_h);
            self.settings_panel(ui, c, mods, cfg, mi, bx, by + stage_h + gap, bw, bh - stage_h - gap);
        }
        action
    }

    /// The live preview: the module drawn large over a game scene, inside its own card.
    #[allow(clippy::too_many_arguments)]
    fn stage(&mut self, ui: &mut Ui, c: &mut Canvas, mods: &mut Modules, mi: usize, x: f32, y: f32, w: f32, h: f32) {
        c.round(x, y, w, h, 12.0, theme::surface());
        c.outline(x, y, w, h, 12.0, 1.0, theme::hairline());
        let inset = 6.0;
        let (ix, iy, iw, ih) = (x + inset, y + inset, w - inset * 2.0, h - inset * 2.0);
        c.push_clip(ix, iy, iw, ih);
        if let Some(bg) = self.backdrop.clone() {
            c.image_cover(&bg, ix, iy, iw, ih, 1.0, 0.5, 0.5, 0xFFFFFFFF);
            c.fill(ix, iy, iw, ih, 0x40000000);
        } else {
            c.fill(ix, iy, iw, ih, 0xFF0B0C10);
        }
        let sample = self.sample.clone();
        let m = &mut mods.all[mi];
        let enabled = m.state.enabled;
        if m.is_hud() {
            let keep = hud_scale(m);
            let sz = m.measure(c, &sample);
            let k = 2.2f32.min(((iw - 48.0) / sz[0].max(1.0)).min((ih - 56.0) / sz[1].max(1.0)));
            set_hud_scale(m, (keep * k).max(0.5));
            let mut sz = m.measure(c, &sample);
            let fit = 1.0f32.min(((iw - 24.0) / sz[0].max(1.0)).min((ih - 40.0) / sz[1].max(1.0)));
            if fit < 1.0 {
                let s = hud_scale(m);
                set_hud_scale(m, (s * fit).max(0.3));
                sz = m.measure(c, &sample);
            }
            c.push_alpha(if enabled { 1.0 } else { 0.4 });
            m.paint(c, ix + (iw - sz[0]) / 2.0, iy + (ih - sz[1]) / 2.0, &sample);
            c.pop_alpha();
            set_hud_scale(m, keep);
        } else if !m.behaviour.preview(&m.state, c, &sample, ui.now, ix, iy, iw, ih) {
            let cy = iy + ih / 2.0;
            c.circle(ix + iw / 2.0, cy, 32.0, theme::panel());
            c.outline(ix + iw / 2.0 - 32.0, cy - 32.0, 64.0, 64.0, 32.0, 1.0, if enabled { theme::hairline_strong() } else { theme::hairline() });
            c.icon(m.state.icon, 24.0, ix + iw / 2.0, cy, if enabled { theme::text_strong() } else { theme::text_secondary() });
        }
        c.pop_clip();
        // Tag in the corner.
        let tag = if enabled { "LIVE PREVIEW" } else { "PREVIEW  \u{b7}  OFF" };
        let tw = c.text_width(font::SEMIBOLD, 9.5, tag) + 18.0;
        c.round(ix + 10.0, iy + 10.0, tw, 20.0, 10.0, 0xB0000000);
        c.outline(ix + 10.0, iy + 10.0, tw, 20.0, 10.0, 1.0, 0x29FFFFFF);
        let lh = c.line_height(font::SEMIBOLD, 9.5);
        c.text(font::SEMIBOLD, 9.5, tag, ix + 19.0, iy + 10.0 + (20.0 - lh) / 2.0, theme::WHITE);
    }

    /// What the module does, then its options in foldable sections (like a game client's module screen).
    #[allow(clippy::too_many_arguments)]
    fn settings_panel(&mut self, ui: &mut Ui, c: &mut Canvas, mods: &mut Modules, cfg: &mut UiConfig, mi: usize, x: f32, y: f32, w: f32, h: f32) {
        c.round(x, y, w, h, 12.0, theme::surface());
        c.outline(x, y, w, h, 12.0, 1.0, theme::hairline());
        let pad = 18.0;
        let desc = label(mods.all[mi].state.description);
        let text_w = w - pad * 2.0 - 26.0;
        let desc_h = wrap_height(c, font::REGULAR, 11.5, &desc, text_w, 16.0, 2);
        let info_h = 34.0f32.max(desc_h + 20.0);
        let iy = y + info_h / 2.0;
        c.circle(x + pad + 8.0, iy, 8.0, theme::subtle_hover());
        let iw = c.text_width(font::BOLD, 10.0, "i");
        let ih = c.line_height(font::BOLD, 10.0);
        c.text(font::BOLD, 10.0, "i", x + pad + 8.0 - iw / 2.0, iy - ih / 2.0, theme::text_secondary());
        wrap(c, font::REGULAR, 11.5, &desc, x + pad + 26.0, y + (info_h - desc_h) / 2.0, text_w, 16.0, theme::text_secondary(), 2);
        c.fill(x + 1.0, y + info_h, w - 2.0, 1.0, theme::hairline());

        let top = y + info_h + 1.0;
        let ph = h - info_h - 2.0;
        let off = self.detail.begin(ui, c, x + 1.0, top, w - 2.0, ph);
        let mut cy = top - off + 6.0;
        cy = self.section(ui, c, mods, cfg, mi, "Keybind", Part::Keybind, x, cy, w);
        cy = self.section(ui, c, mods, cfg, mi, "Options", Part::Options, x, cy, w);
        cy = self.section(ui, c, mods, cfg, mi, "Appearance", Part::Appearance, x, cy, w);
        self.detail.end(ui, c, cy - (top - off) + 8.0);
    }

    /// One foldable group: a header row (chevron, title, option count) and, when open, the option rows. Returns the y below it.
    #[allow(clippy::too_many_arguments)]
    fn section(&mut self, ui: &mut Ui, c: &mut Canvas, mods: &mut Modules, cfg: &mut UiConfig, mi: usize, title: &str, part: Part, x: f32, y: f32, w: f32) -> f32 {
        let mod_id = mods.all[mi].state.id;
        let is_emotes = mod_id == "emotes";
        let rows: Vec<usize> = match part {
            Part::Keybind if is_emotes => mods.all[mi]
                .state
                .settings
                .iter()
                .position(|s| s.id == "wheel")
                .into_iter()
                .collect(),
            Part::Keybind => vec![0],
            Part::Options if is_emotes => mods.all[mi]
                .shown_settings()
                .into_iter()
                .filter(|&i| mods.all[mi].state.settings[i].id != "wheel")
                .collect(),
            Part::Options => mods.all[mi].shown_settings(),
            Part::Appearance => mods.all[mi].shown_appearance(),
        };
        let has_icon_color = part == Part::Appearance;
        if rows.is_empty() && !has_icon_color {
            return y;
        }
        let key = format!("{mod_id}:{title}");
        let open = !self.folded.contains(&key);
        let (pad, hh) = (18.0, 34.0);
        let id = format!("menu:sec:{key}");
        let over = ui.hover(c, x + 6.0, y, w - 12.0, hh);
        let hv = ui.anim_on(&format!("{id}#h"), over, 14.0);
        if hv > 0.01 {
            c.round(x + 6.0, y + 1.0, w - 12.0, hh - 2.0, 8.0, theme::alpha(theme::text_strong(), 0.04 * hv));
        }
        let rot = ui.anim_on(&format!("{id}#o"), open, 14.0);
        c.icon(
            if rot > 0.5 { theme::I_CHEVRON_DOWN } else { theme::I_CHEVRON_RIGHT },
            12.0,
            x + pad + 6.0,
            y + hh / 2.0,
            theme::mix(theme::text_muted(), theme::text_strong(), hv),
        );
        let lh = c.line_height(font::SEMIBOLD, 12.5);
        c.text(font::SEMIBOLD, 12.5, title, x + pad + 22.0, y + (hh - lh) / 2.0, theme::text_strong());
        let n = rows.len() + usize::from(has_icon_color);
        let count = format!("{n} {}", if n == 1 { "option" } else { "options" });
        let cw = c.text_width(font::REGULAR, 10.5, &count);
        let ch = c.line_height(font::REGULAR, 10.5);
        c.text(font::REGULAR, 10.5, &count, x + w - pad - 8.0 - cw, y + (hh - ch) / 2.0, theme::text_muted());
        if over {
            ui.cursor_hand = true;
        }
        if ui.clicked(c, &id, x + 6.0, y, w - 12.0, hh) && !self.folded.remove(&key) {
            self.folded.insert(key);
        }
        let mut y = y + hh;
        if !open {
            return y + 4.0;
        }
        let (rx, rw) = (x + pad + 4.0, w - pad * 2.0 - 14.0);
        if has_icon_color {
            let color = &mut mods.all[mi].state.icon_color;
            let rh = Widgets::row_height(color);
            if self.widgets.row(ui, c, &format!("menu:set:{mod_id}:iconColor"), rx, y, rw, color, None) {
                mods.changed();
            }
            y += rh;
        }
        for (n, si) in rows.iter().enumerate() {
            if n > 0 || has_icon_color {
                c.fill(rx, y, rw, 1.0, theme::hairline());
            }
            let current = match part {
                Part::Keybind if is_emotes => mods.all[mi].state.settings.get(*si),
                Part::Keybind => Some(&mods.all[mi].state.toggle_key),
                Part::Options => mods.all[mi].state.settings.get(*si),
                Part::Appearance => None,
            };
            let warning = current.and_then(|s| super::emotes_module::conflict(mods, s, cfg));
            let (changed, save_now, synced_wheel, rh) = {
                let m = &mut mods.all[mi];
                let s = match part {
                    Part::Keybind if is_emotes => &mut m.state.settings[*si],
                    Part::Keybind => &mut m.state.toggle_key,
                    Part::Options => &mut m.state.settings[*si],
                    Part::Appearance => match m.state.hud.as_mut() {
                        Some(h) => &mut h.appearance[*si],
                        None => continue,
                    },
                };
                let sid = s.id;
                let rid = format!("menu:set:{mod_id}:{sid}");
                let rh = Widgets::row_height(s);
                let ch = self.widgets.row(ui, c, &rid, rx, y, rw, s, warning.as_deref());
                let save_now = ch && matches!(s.kind, Kind::Key { .. } | Kind::Binding { .. });
                let synced_wheel = (ch && is_emotes && sid == "wheel").then(|| s.as_key());
                (ch, save_now, synced_wheel, rh)
            };
            if let Some(wheel) = synced_wheel {
                if cfg.emote_key != wheel {
                    cfg.emote_key = wheel;
                    cfg.save();
                }
            }
            if save_now {
                mods.save();
            } else if changed {
                mods.changed();
            }
            y += rh;
        }
        y + 10.0
    }

    // ── Settings ─────────────────────────────────────────────────────────

    #[allow(clippy::too_many_arguments)]
    fn settings(&mut self, ui: &mut Ui, c: &mut Canvas, mods: &mut Modules, cfg: &mut UiConfig, who: Option<&str>, x: f32, y: f32, w: f32, h: f32) -> Action {
        let mut action = Action::None;
        self.s_notify.set_bool(cfg.notifications);
        self.s_activity.set_bool(cfg.share_activity);
        // While the slider is held (and on the frame it is let go) the slider owns the value.
        let scale_held = ui.is_pressing("menu:pref:scale");
        if !scale_held && !self.scale_dragged {
            self.s_scale.set_num(cfg.scale);
        }
        let wheel_before = super::emotes_module::raw_wheel_key(mods, cfg);
        self.s_menu.set_key(cfg.menu_key);
        self.s_chat.set_key(cfg.relay_key);
        self.s_emote.set_key(wheel_before);
        self.s_play.set_key(cfg.music_play_key);
        self.s_next.set_key(cfg.music_next_key);
        self.s_prev.set_key(cfg.music_prev_key);

        let wide = w >= 760.0 && h >= 370.0;
        let side_w = if wide { 320.0f32.min(w * 0.36) } else { 0.0 };
        let lw = if wide { w - side_w - 20.0 } else { w };
        let off = self.prefs.begin(ui, c, x, y, lw + 8.0, h);
        let mut ry = y - off;
        let cw = lw - 6.0;
        let appearance = super::servers_view::tr("native.settings.appearance", "Appearance");
        let ah = self.appearance.height(cw);
        card_frame(ui, c, "menu:pref:appearance", x, ry, cw, ah);
        card_head(c, x, ry, cw, theme::I_PALETTE, &appearance, "Theme colors sync with the launcher.");
        self.appearance.draw(ui, c, cfg, [x + 18.0, ry + 62.0, cw - 36.0]);
        ry += ah + 12.0;

        let screens = super::servers_view::tr("native.settings.screens", "Screens");
        let sh = 62.0 + super::onboarding::screen_choices_height() + 18.0;
        card_frame(ui, c, "menu:pref:card:screens", x, ry, cw, sh);
        card_head(c, x, ry, (cw - 240.0).max(160.0), theme::I_LAYOUT, &screens, "Native's screens or Minecraft's own, one by one");
        let mut sc_changed = super::onboarding::screen_choices_shortcuts(ui, c, "menu:pref:screens", cfg, x + cw - 18.0, ry + 16.0);
        sc_changed |= super::onboarding::screen_choices_rows(ui, c, "menu:pref:screens", cfg, x + 18.0, ry + 62.0, cw - 36.0);
        if sc_changed {
            cfg.save();
        }
        ry += sh + 16.0;

        ry = self.group(ui, c, "general", x, ry, cw, theme::I_SLIDERS, "General", "How Native looks and talks to you", Group::General);
        let name_style = super::servers_view::tr("native.plus.nameStyle", "Native+ name style");
        let nh = self.name_style.prepare();
        card_frame(ui, c, "menu:pref:name-style", x, ry, cw, nh);
        card_head(c, x, ry, cw, theme::I_USER, &name_style, "");
        self.name_style.draw(ui, c, [x + 14.0, ry + 54.0, cw - 28.0]);
        ry += nh + 16.0;
        ry = self.group(ui, c, "keys", x, ry, cw, theme::I_KEYBOARD, "Controls", "Click a key, then press the one you want", Group::Keys);
        let (y2, a) = self.hud_card(ui, c, mods, x, ry, cw);
        ry = y2;
        if a != Action::None {
            action = a;
        }
        if !wide {
            ry = self.profile_card(ui, c, mods, who, x, ry, cw) + 16.0;
            ry = self.about_card(ui, c, x, ry, cw) + 16.0;
        }
        let guide = super::servers_view::tr("native.settings.replaySetup", "Replay the guide");
        if ui.button(c, "menu:pref:guide", x, ry, cw.min(186.0), 35.0, &guide, theme::I_PALETTE, ui::BTN_GLASS) {
            action = Action::OpenOnboarding;
        }
        ry += 46.0;
        self.prefs.end(ui, c, ry + off - y);

        if wide {
            let sx = x + w - side_w;
            let sy = self.profile_card(ui, c, mods, who, sx, y, side_w);
            self.about_card(ui, c, sx, sy + 16.0, side_w);
        }

        // Write back.
        let mut save = false;
        if self.s_notify.as_bool() != cfg.notifications {
            cfg.notifications = self.s_notify.as_bool();
            save = true;
        }
        if self.s_activity.as_bool() != cfg.share_activity {
            cfg.share_activity = self.s_activity.as_bool();
            save = true;
        }
        let scale = self.s_scale.as_f32();
        if scale_held {
            self.scale_dragged = true;
        } else if self.scale_dragged {
            self.scale_dragged = false;
            if (scale - cfg.scale).abs() > 0.001 {
                cfg.scale = scale; // Applied on release so the window doesn't jump under the cursor.
                save = true;
            }
        } else if (scale - cfg.scale).abs() > 0.001 {
            cfg.scale = scale; // The reset button.
            save = true;
        }
        if self.s_menu.as_key() != cfg.menu_key && self.s_menu.as_key() != -1 {
            cfg.menu_key = self.s_menu.as_key();
            save = true;
        }
        if self.s_chat.as_key() != cfg.relay_key && self.s_chat.as_key() != -1 {
            cfg.relay_key = self.s_chat.as_key();
            save = true;
        }
        let wheel_now = super::emotes_module::raw_wheel_key(mods, cfg);
        if self.s_emote.as_key() != wheel_before {
            if super::emotes_module::set_wheel_key(mods, cfg, self.s_emote.as_key()) {
                mods.save();
                save = true;
            }
        } else if wheel_now != wheel_before && cfg.emote_key != wheel_now {
            cfg.emote_key = wheel_now;
            save = true;
        }
        if self.s_play.as_key() != cfg.music_play_key
            || self.s_next.as_key() != cfg.music_next_key
            || self.s_prev.as_key() != cfg.music_prev_key
        {
            cfg.music_play_key = self.s_play.as_key();
            cfg.music_next_key = self.s_next.as_key();
            cfg.music_prev_key = self.s_prev.as_key();
            save = true;
        }
        if save {
            cfg.save();
        }
        action
    }

    /// A settings card: icon tile, title and a hint on top, then the rows. Returns the y below it.
    #[allow(clippy::too_many_arguments)]
    fn group(&mut self, ui: &mut Ui, c: &mut Canvas, id: &str, x: f32, y: f32, w: f32, icon: u32, title: &str, hint: &str, which: Group) -> f32 {
        let head = 62.0;
        let rows: Vec<&mut Setting> = match which {
            Group::General => vec![&mut self.s_notify, &mut self.s_activity, &mut self.s_scale],
            Group::Keys => vec![&mut self.s_menu, &mut self.s_chat, &mut self.s_emote, &mut self.s_play, &mut self.s_next, &mut self.s_prev],
        };
        let rh: f32 = rows.iter().map(|s| Widgets::row_height(s)).sum();
        let h = head + rh + 8.0;
        card_frame(ui, c, &format!("menu:pref:card:{id}"), x, y, w, h);
        card_head(c, x, y, w, icon, title, hint);
        let mut cy = y + head;
        for s in rows {
            c.fill(x + 18.0, cy, w - 36.0, 1.0, theme::hairline());
            let sid = s.id;
            let rh = Widgets::row_height(s);
            self.widgets.row(ui, c, &format!("menu:pref:{sid}"), x + 18.0, cy, w - 36.0, s, None);
            cy += rh;
        }
        y + h + 16.0
    }

    fn hud_card(&mut self, ui: &mut Ui, c: &mut Canvas, mods: &mut Modules, x: f32, y: f32, w: f32) -> (f32, Action) {
        let mut action = Action::None;
        let h = 62.0 + 74.0 + 14.0;
        card_frame(ui, c, "menu:pref:card:hud", x, y, w, h);
        card_head(c, x, y, w, theme::I_LAYOUT, "HUD", "Where your HUD mods sit on screen");
        let ty = y + 62.0;
        let gap = 10.0;
        let tw = (w - 36.0 - gap * 2.0) / 3.0;
        let th = 74.0;
        if self.tile(ui, c, "menu:pref:edit", x + 18.0, ty, tw, th, theme::I_MOVE, "Edit layout", "Drag and resize", false) {
            action = Action::EditHud;
        }
        if self.tile(ui, c, "menu:pref:positions", x + 18.0 + tw + gap, ty, tw, th, theme::I_RESET, "Reset positions", "Back to defaults", false) {
            mods.reset_positions();
        }
        let label = if self.confirm_reset { "Click to confirm" } else { "Reset all mods" };
        let hint = if self.confirm_reset { "Settings + on/off" } else { "Every setting" };
        if self.tile(ui, c, "menu:pref:reset", x + 18.0 + (tw + gap) * 2.0, ty, tw, th, theme::I_POWER, label, hint, true) {
            if self.confirm_reset {
                for m in &mut mods.all {
                    m.reset_settings();
                    let on = m.state.default_enabled;
                    m.set_enabled(on);
                }
                mods.reset_positions();
                mods.changed();
                self.confirm_reset = false;
            } else {
                self.confirm_reset = true;
            }
        }
        if self.confirm_reset && ui.pressed && !ui.hover(c, x + 18.0 + (tw + gap) * 2.0, ty, tw, th) {
            self.confirm_reset = false; // Clicking anywhere else cancels.
        }
        (y + h + 16.0, action)
    }

    /// A square-ish action tile with an icon, a title and a hint.
    #[allow(clippy::too_many_arguments)]
    fn tile(&mut self, ui: &mut Ui, c: &mut Canvas, id: &str, x: f32, y: f32, w: f32, h: f32, icon: u32, title: &str, hint: &str, danger: bool) -> bool {
        let over = ui.hover(c, x, y, w, h);
        let click = ui.clicked(c, id, x, y, w, h);
        let hv = ui.anim_on(&format!("{id}#h"), over, 14.0);
        let pressing = ui.is_pressing(id);
        let pr = ui.anim_on(&format!("{id}#p"), pressing, 20.0);
        let armed = danger && self.confirm_reset;
        let bg = if armed {
            theme::mix(0x26EF4444, 0x40EF4444, hv)
        } else {
            theme::mix(theme::subtle(), theme::subtle_hover(), hv)
        };
        let sy = y + pr * 1.5;
        c.round(x, sy, w, h, 12.0, bg);
        c.outline(
            x,
            sy,
            w,
            h,
            12.0,
            1.0,
            if armed { 0x4DEF4444 } else { theme::mix(theme::hairline(), theme::hairline_strong(), hv) },
        );
        let danger_fg = theme::readable_text(theme::DANGER, theme::surface());
        let fg = if armed {
            danger_fg
        } else if danger {
            theme::mix(theme::text_secondary(), danger_fg, hv)
        } else {
            theme::text_strong()
        };
        c.icon(icon, 15.0, x + 22.0, sy + 22.0, fg);
        let t = c.ellipsize(font::SEMIBOLD, 12.0, title, w - 24.0);
        c.text(font::SEMIBOLD, 12.0, &t, x + 12.0, sy + h - 36.0, fg);
        let hnt = c.ellipsize(font::REGULAR, 10.5, hint, w - 24.0);
        c.text(font::REGULAR, 10.5, &hnt, x + 12.0, sy + h - 19.0, theme::text_muted());
        if over {
            ui.cursor_hand = true;
        }
        click
    }

    #[allow(clippy::too_many_arguments)]
    fn profile_card(&mut self, ui: &mut Ui, c: &mut Canvas, mods: &Modules, who: Option<&str>, x: f32, y: f32, w: f32) -> f32 {
        let h = 196.0;
        card_frame(ui, c, "menu:pref:card:me", x, y, w, h);
        glow(c, x, y, w, 90.0, 16.0, theme::alpha(theme::text_strong(), 0.06));
        let name = who.unwrap_or("Player");
        let av = 56.0;
        avatar(c, name, x + 18.0, y + 18.0, av, 12.0);
        c.circle(x + 18.0 + av - 4.0, y + 18.0 + av - 4.0, 7.0, theme::surface());
        c.circle(x + 18.0 + av - 4.0, y + 18.0 + av - 4.0, 5.0, theme::ONLINE);
        let tx = x + 18.0 + av + 14.0;
        let n = c.ellipsize(font::SEMIBOLD, 16.0, name, w - (tx - x) - 16.0);
        c.text(font::SEMIBOLD, 16.0, &n, tx, y + 24.0, theme::text_strong());
        let status = c.ellipsize(font::REGULAR, 11.0, "Native Client \u{b7} Rust Edition", w - (tx - x) - 16.0);
        c.text(font::REGULAR, 11.0, &status, tx, y + 48.0, theme::text_muted());
        let on = mods.all.iter().filter(|m| m.state.enabled).count();
        let owned = super::wardrobe::owned_total(&super::wardrobe::snapshot());
        let sy = y + 92.0;
        let sw = (w - 36.0 - 10.0) / 2.0;
        stat(c, x + 18.0, sy, sw, &on.to_string(), &format!("of {} mods on", mods.all.len()));
        stat(c, x + 18.0 + sw + 10.0, sy, sw, &owned.to_string(), "cosmetics owned");
        let by = y + h - 18.0 - 34.0;
        if ui.button(c, "menu:pref:locker", x + 18.0, by, w - 36.0, 34.0, "Open locker", theme::I_SHIRT, ui::BTN_PRIMARY) {
            self.set_tab(TAB_COSMETICS, ui.now);
        }
        y + h
    }

    fn about_card(&mut self, ui: &mut Ui, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let h = 112.0;
        card_frame(ui, c, "menu:pref:card:about", x, y, w, h);
        let lg = 34.0;
        c.icon(icons::for_module("watermark", u32::MAX), lg, x + 18.0 + lg / 2.0, y + 16.0 + lg / 2.0, theme::text_strong());
        c.text(font::SEMIBOLD, 14.0, "Native Client", x + 18.0 + lg + 12.0, y + 17.0, theme::text_strong());
        c.text(font::REGULAR, 11.0, "Rust Edition  \u{b7}  Minecraft 26.3", x + 18.0 + lg + 12.0, y + 36.0, theme::text_muted());
        c.fill(x + 18.0, y + 64.0, w - 36.0, 1.0, theme::hairline());
        let t = c.ellipsize(font::REGULAR, 11.0, "Updates install from the launcher. playnative.net", w - 36.0);
        c.text(font::REGULAR, 11.0, &t, x + 18.0, y + 80.0, theme::text_secondary());
        y + h
    }
}

#[derive(Clone, Copy)]
enum Group {
    General,
    Keys,
}

/// `ModuleKeybinds.conflict` for the toggle key of module `mi`.
pub fn conflict(mods: &Modules, mi: usize) -> Option<String> {
    let b = &mods.all[mi].state.toggle_key;
    if b.is_default() {
        return None;
    }
    let Kind::Binding { key, modifiers } = b.kind else { return None };
    // Reserved by Native itself: the menu key (Right Shift), chat (Y), voice call control (V, N).
    if modifiers & 6 == 0 && key == 344 {
        return Some("Reserved: Native menu".to_owned());
    }
    if modifiers == 0 && key == 89 {
        return Some("Reserved: Relay".to_owned());
    }
    if modifiers == 0 && (key == 86 || key == 78) {
        return Some("Reserved: voice call control".to_owned());
    }
    for (i, m) in mods.all.iter().enumerate() {
        if i != mi && matches!(m.state.toggle_key.kind, Kind::Binding { key: k, modifiers: md } if k == key && md == modifiers) {
            return Some(format!("Conflict: {}", m.state.name));
        }
        // Hold-to-use controls poll the key state independently of modifiers, even while disabled.
        for s in m.state.all_settings() {
            if !std::ptr::eq(s, b) && matches!(s.kind, Kind::Binding { key: k, modifiers: md } if k == key && md == modifiers) {
                return Some(format!("Conflict: {} / {}", label(m.state.name), label(s.label)));
            }
            if matches!(s.kind, Kind::Key { value, .. } if value == key) {
                return Some(format!("Reserved: {} / {}", m.state.name, s.label));
            }
        }
    }
    None
}

fn hud_scale(m: &Module) -> f32 {
    m.state.hud.as_ref().map_or(1.0, |h| h.scale())
}

/// Sets the module's size without the step snapping (the preview fits the module to its stage).
fn set_hud_scale(m: &mut Module, v: f32) {
    if let Some(s) = m.state.hud.as_mut().and_then(|h| h.get_mut(super::module::SCALE))
        && let Kind::Num { value, .. } = &mut s.kind
    {
        *value = v;
    }
}

pub fn normalize(q: &str) -> String {
    q.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The player's face (their Native or Minecraft skin), the initial on a soft tile until it is known.
pub fn avatar(c: &mut Canvas, name: &str, x: f32, y: f32, s: f32, r: f32) {
    if let Some(skin) = super::avatars::own(name) {
        super::avatars::draw(c, Some(&skin), x, y, s, r);
        return;
    }
    c.round(x, y, s, s, r, theme::mix(0xFF1B1D24, theme::name_color(Some(name)), 0.35));
    c.outline(x, y, s, s, r, 1.0, theme::hairline_strong());
    let initial = name.chars().next().map_or_else(|| "?".to_owned(), |ch| ch.to_uppercase().collect());
    let size = (s * 0.46).max(9.0);
    let tw = c.text_width(font::BOLD, size, &initial);
    let lh = c.line_height(font::BOLD, size);
    c.text(font::BOLD, size, &initial, x + (s - tw) / 2.0, y + (s - lh) / 2.0, theme::text_strong());
}

/// Top-down sheen inside a rounded box; the top corners follow the radius so nothing pokes out of the outline.
pub fn glow(c: &mut Canvas, x: f32, y: f32, w: f32, gh: f32, r: f32, top: u32) {
    let cap = r + 1.0;
    c.push_clip(x, y, w, cap);
    c.round(x + 1.0, y + 1.0, w - 2.0, cap * 2.0 + 2.0, r - 1.0, top);
    c.pop_clip();
    c.gradient_v(x + 1.0, y + cap, w - 2.0, gh - cap, theme::alpha(top, 1.0 - cap / gh), 0x00FFFFFF);
}

pub fn panel(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32) {
    c.shadow(x, y + 4.0, w, h, 16.0, 24.0, 0x88000000);
    c.round(x, y, w, h, 16.0, theme::panel());
    c.outline(x, y, w, h, 16.0, 1.0, theme::hairline_strong());
}

fn card_color(hover: f32) -> u32 {
    theme::mix(theme::surface(), theme::panel_hover(), hover)
}

pub fn header(c: &mut Canvas, title: &str, x: f32, y: f32, h: f32) -> f32 {
    let lh = c.line_height(font::SEMIBOLD, 18.0);
    c.text(font::SEMIBOLD, 18.0, title, x + 20.0, y + (h - lh) / 2.0, theme::text_strong());
    x + 20.0 + c.text_width(font::SEMIBOLD, 18.0, title)
}

/// The small red NEW pill of a mod added in this version.
fn new_badge(c: &mut Canvas, x: f32, y: f32) {
    let tw = c.text_width(font::BOLD, 8.5, "NEW");
    c.round(x, y, tw + 10.0, 15.0, 7.5, theme::alpha(NEW_RED, 0.18));
    c.outline(x, y, tw + 10.0, 15.0, 7.5, 1.0, theme::alpha(NEW_RED, 0.55));
    let lh = c.line_height(font::BOLD, 8.5);
    c.text(font::BOLD, 8.5, "NEW", x + 5.0, y + (15.0 - lh) / 2.0, theme::readable_text(NEW_RED, theme::surface()));
}

/// A module's icon: its colour artwork when it has one, else its glyph.
pub(super) fn module_icon(c: &mut Canvas, art: Option<&Arc<Image>>, module: &super::module::ModuleState, size: f32, cx: f32, cy: f32, color: u32) {
    let tint = module.icon_tint();
    match art {
        Some(img) => {
            let s = size * 1.35;
            c.image(img, cx - s / 2.0, cy - s / 2.0, s, s, [0.0, 0.0, 1.0, 1.0], tint.unwrap_or(0xFFFFFFFF));
        }
        None => c.icon(module.icon, size, cx, cy, tint.unwrap_or(color)),
    }
}

#[allow(clippy::too_many_arguments)]
fn compact_tab(ui: &mut Ui, c: &mut Canvas, id: &str, x: f32, y: f32, w: f32, h: f32, icon: u32, label: &str, active: bool) -> bool {
    let hover = ui.hover(c, x, y, w, h);
    if hover || active {
        c.round(x, y, w, h, 8.0, if active { theme::panel_pressed() } else { theme::panel_hover() });
    }
    if active {
        c.round(x + 7.0, y + h - 3.0, w - 14.0, 3.0, 1.5, theme::accent());
    }
    let fg = if active || hover { theme::text_strong() } else { theme::mix(theme::page_text(), theme::page(), 0.28) };
    c.icon(icon, 17.0, x + w / 2.0, y + 15.0, fg);
    let text = c.ellipsize(font::SEMIBOLD, 10.5, label, (w - 6.0).max(0.0));
    let tw = c.text_width(font::SEMIBOLD, 10.5, &text);
    c.text(font::SEMIBOLD, 10.5, &text, x + (w - tw) / 2.0, y + 29.0, fg);
    ui.clicked(c, id, x, y, w, h)
}

#[allow(clippy::too_many_arguments)]
fn nav_tab(ui: &mut Ui, c: &mut Canvas, id: &str, x: f32, y: f32, w: f32, h: f32, icon: u32, label: &str, active: bool) -> bool {
    let hover = ui.hover(c, x, y, w, h);
    if hover || active {
        c.round(x, y, w, h, 8.0, if active { theme::panel_pressed() } else { theme::panel_hover() });
    }
    if active {
        c.round(x + 10.0, y + h - 3.0, w - 20.0, 3.0, 1.5, theme::accent());
    }
    let (size, icon_size, gap) = (14.0, 19.0, 9.0);
    let text = c.ellipsize(font::SEMIBOLD, size, label, (w - icon_size - gap - 14.0).max(0.0));
    let width = c.text_width(font::SEMIBOLD, size, &text);
    let tx = x + (w - width - icon_size - gap) / 2.0;
    let fg = if active || hover { theme::text_strong() } else { theme::mix(theme::page_text(), theme::page(), 0.28) };
    c.icon(icon, icon_size, tx + icon_size / 2.0, y + h / 2.0, fg);
    let lh = c.line_height(font::SEMIBOLD, size);
    c.text(font::SEMIBOLD, size, &text, tx + icon_size + gap, y + (h - lh) / 2.0, fg);
    if hover && text != label {
        ui.tip(label);
    }
    ui.clicked(c, id, x, y, w, h)
}

#[allow(clippy::too_many_arguments)]
fn pill_icon(ui: &mut Ui, c: &mut Canvas, id: &str, x: f32, y: f32, s: f32, icon: u32, on: bool, tip: Option<&str>) -> bool {
    let over = ui.hover(c, x, y, s, s);
    let click = ui.clicked(c, id, x, y, s, s);
    if over
        && let Some(tip) = tip
    {
        ui.tip(tip);
    }
    let hv = ui.anim_on(&format!("{id}#h"), over, 14.0);
    let sel = ui.anim_on(&format!("{id}#on"), on, 16.0);
    c.round(x, y, s, s, 9.0, theme::mix(theme::mix(theme::surface(), theme::panel_hover(), hv), theme::accent(), sel));
    c.icon(
        icon,
        19.0,
        x + s / 2.0,
        y + s / 2.0,
        theme::mix(theme::mix(theme::text_muted(), theme::text_strong(), hv), theme::solid_fg(), sel),
    );
    click
}

/// The pin heart; visible on hover or when pinned. True when it took the click.
fn heart(ui: &mut Ui, c: &mut Canvas, id: &str, favorite: &mut bool, x: f32, y: f32, visible: bool) -> bool {
    let s = 24.0;
    let over = ui.hover(c, x, y, s, s);
    let click = (visible || *favorite) && ui.clicked(c, id, x, y, s, s);
    if click {
        *favorite = !*favorite;
    }
    let v = ui.anim_on(&format!("{id}#v"), visible || *favorite, 14.0);
    let hv = ui.anim_on(&format!("{id}#h"), over, 16.0);
    let fav = ui.anim_on(&format!("{id}#f"), *favorite, 14.0);
    if v > 0.01 {
        c.round(x, y, s, s, s / 2.0, theme::alpha(theme::subtle_hover(), hv * v));
        let col = theme::alpha(theme::mix(theme::mix(theme::text_muted(), theme::text_strong(), hv), theme::text_strong(), fav), v);
        // Pinned: a solid heart (the icon font only has outlines, so stack shrinking copies to fill it).
        if fav > 0.01 {
            let fill = theme::alpha(theme::text_strong(), fav * v);
            let mut fs = 11.5;
            while fs >= 2.5 {
                c.icon(theme::I_HEART, fs, x + s / 2.0, y + s / 2.0, fill);
                fs -= 1.5;
            }
        }
        c.icon(theme::I_HEART, 13.0, x + s / 2.0, y + s / 2.0, col);
    }
    click || (over && ui.pressed)
}

/// The wide ENABLED / DISABLED bar of a module page. True when clicked.
#[allow(clippy::too_many_arguments)]
fn state_button(ui: &mut Ui, c: &mut Canvas, id: &str, x: f32, y: f32, w: f32, h: f32, enabled: bool, fs: f32) -> bool {
    let over = ui.hover(c, x, y, w, h);
    let click = ui.clicked(c, id, x, y, w, h);
    let hv = ui.anim_on(&format!("{id}#h"), over, 16.0);
    let on = ui.anim_on(&format!("{id}#on"), enabled, 14.0);
    let tint = theme::mix(OFF, ON, on);
    let background = theme::mix(theme::page(), tint, 0.16 + 0.10 * hv);
    c.round(x, y, w, h, 8.0, background);
    c.outline(x, y, w, h, 8.0, 1.0, theme::mix(background, tint, 0.48 + 0.20 * hv));
    let t = if enabled { "ENABLED" } else { "DISABLED" };
    let tw = c.text_width(font::BOLD, fs, t);
    let lh = c.line_height(font::BOLD, fs);
    c.text(font::BOLD, fs, t, x + (w - tw) / 2.0, y + (h - lh) / 2.0, theme::on_color(background));
    if over {
        ui.cursor_hand = true;
    }
    click
}

fn card_frame(ui: &mut Ui, c: &mut Canvas, id: &str, x: f32, y: f32, w: f32, h: f32) {
    let over = ui.hover(c, x, y, w, h);
    let hv = ui.anim_on(id, over, 10.0);
    c.round(x, y, w, h, 16.0, card_color(hv));
    glow(c, x, y, w, h.min(70.0), 16.0, theme::alpha(theme::text_strong(), 0.04));
    c.outline(x, y, w, h, 16.0, 1.0, theme::mix(theme::hairline(), theme::hairline_strong(), hv));
}

fn card_head(c: &mut Canvas, x: f32, y: f32, w: f32, icon: u32, title: &str, hint: &str) {
    let ic = 34.0;
    c.round(x + 18.0, y + 14.0, ic, ic, 10.0, theme::subtle_hover());
    c.outline(x + 18.0, y + 14.0, ic, ic, 10.0, 1.0, theme::hairline());
    c.icon(icon, 16.0, x + 18.0 + ic / 2.0, y + 14.0 + ic / 2.0, theme::text_strong());
    let tx = x + 18.0 + ic + 14.0;
    c.text(font::SEMIBOLD, 14.0, title, tx, y + 15.0, theme::text_strong());
    let hint = c.ellipsize(font::REGULAR, 11.0, hint, w - (tx - x) - 18.0);
    c.text(font::REGULAR, 11.0, &hint, tx, y + 34.0, theme::text_muted());
}

fn stat(c: &mut Canvas, x: f32, y: f32, w: f32, value: &str, label: &str) {
    c.round(x, y, w, 44.0, 10.0, theme::subtle());
    c.text(font::BOLD, 15.0, value, x + 12.0, y + 6.0, theme::text_strong());
    let l = c.ellipsize(font::REGULAR, 10.5, label, w - 24.0);
    c.text(font::REGULAR, 10.5, &l, x + 12.0, y + 25.0, theme::text_muted());
}

pub fn disabled(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, label: &str) {
    c.round(x, y, w, h, 10.0, theme::subtle());
    c.outline(x, y, w, h, 10.0, 1.0, theme::hairline());
    let tw = c.text_width(font::SEMIBOLD, 12.5, label);
    let lh = c.line_height(font::SEMIBOLD, 12.5);
    c.text(font::SEMIBOLD, 12.5, label, x + (w - tw) / 2.0, y + (h - lh) / 2.0, theme::text_muted());
}

/// Word-wraps text into at most `max_lines` lines; the last one is ellipsized. Returns the y below it.
#[allow(clippy::too_many_arguments)]
pub fn wrap(c: &mut Canvas, face: usize, size: f32, text: &str, x: f32, mut y: f32, w: f32, lh: f32, color: u32, max_lines: usize) -> f32 {
    let words: Vec<&str> = text.split(' ').collect();
    let mut line = String::new();
    let mut lines = 0;
    for (i, word) in words.iter().enumerate() {
        let next = if line.is_empty() { (*word).to_owned() } else { format!("{line} {word}") };
        if c.text_width(face, size, &next) > w && !line.is_empty() {
            if lines == max_lines - 1 {
                let rest = format!("{line} {}", words[i..].join(" "));
                let t = c.ellipsize(face, size, &rest, w);
                c.text(face, size, &t, x, y, color);
                return y + lh;
            }
            c.text(face, size, &line, x, y, color);
            y += lh;
            lines += 1;
            line = (*word).to_owned();
        } else {
            line = next;
        }
    }
    if !line.is_empty() {
        c.text(face, size, &line, x, y, color);
        y += lh;
    }
    y
}

#[allow(clippy::too_many_arguments)]
pub fn wrap_height(c: &mut Canvas, face: usize, size: f32, text: &str, w: f32, lh: f32, max_lines: usize) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let mut line = String::new();
    let mut lines = 0;
    for word in text.split(' ') {
        let next = if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
        if c.text_width(face, size, &next) > w {
            lines += 1;
            if lines >= max_lines {
                return lines as f32 * lh;
            }
            line = word.to_owned();
        } else {
            line = next;
        }
    }
    if !line.is_empty() {
        lines += 1;
    }
    lines as f32 * lh
}

pub fn empty(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, icon: u32, title: &str, body: &str) {
    let cy = y + h / 2.0 - 34.0;
    c.circle(x + w / 2.0, cy, 22.0, theme::subtle_hover());
    c.icon(icon, 18.0, x + w / 2.0, cy, theme::text_secondary());
    let tw = c.text_width(font::SEMIBOLD, 13.5, title);
    c.text(font::SEMIBOLD, 13.5, title, x + (w - tw) / 2.0, cy + 32.0, theme::text_strong());
    // The body wraps (up to three lines, the last one shortened) instead of being cut to one line.
    let lines = super::common::wrap(c, font::REGULAR, 11.5, body, (w - 48.0).max(60.0));
    let shown = lines.len().min(3);
    for (i, line) in lines.iter().take(shown).enumerate() {
        let line = if i + 1 == shown && lines.len() > shown {
            c.ellipsize(font::REGULAR, 11.5, &format!("{line} …"), w - 24.0)
        } else {
            line.clone()
        };
        let lw = c.text_width(font::REGULAR, 11.5, &line);
        c.text(font::REGULAR, 11.5, &line, x + (w - lw) / 2.0, cy + 54.0 + i as f32 * 17.0, theme::text_muted());
    }
}

pub fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t)
}

pub fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_matches_words_in_any_order() {
        assert_eq!(normalize("  Frames   PER second "), "frames per second");
        let mods = Modules::new(None);
        let fps = mods.get("fps").unwrap();
        assert!(Menu::query_matches(fps, "fps"));
        assert!(Menu::query_matches(fps, ""));
        assert!(!Menu::query_matches(fps, "zzzz"));
    }

    #[test]
    fn a_toggle_key_that_collides_is_flagged() {
        let mut mods = Modules::new(None);
        let (a, b) = (0, 1);
        mods.all[a].state.toggle_key.kind = Kind::Binding { key: 75, modifiers: 0 };
        mods.all[b].state.toggle_key.kind = Kind::Binding { key: 75, modifiers: 0 };
        assert!(conflict(&mods, a).unwrap().starts_with("Conflict"));
        mods.all[b].state.toggle_key.kind = Kind::Binding { key: 76, modifiers: 0 };
        assert!(conflict(&mods, a).is_none());
        mods.all[a].state.toggle_key.kind = Kind::Binding { key: 344, modifiers: 0 };
        assert_eq!(conflict(&mods, a).as_deref(), Some("Reserved: Native menu"));
    }

    #[test]
    fn the_menu_draws_without_panicking() {
        let mut c = horizon_client::native_ui::canvas();
        c.begin(1280, 760, 1.0);
        let mut ui = Ui::default();
        ui.begin(&[ui::Event::Move { x: 400.0, y: 300.0 }], 1.0);
        let mut mods = Modules::new(None);
        let mut cfg = UiConfig::default();
        let mut menu = Menu::new();
        menu.opened(ui.now - 1000.0);
        for tab in 0..TABS.len() {
            menu.open_tab(tab, ui.now);
            menu.draw(&mut ui, &mut c, &mut mods, &mut cfg, Some("Steve"), true);
        }
        menu.open_mod("fps", ui.now);
        menu.draw(&mut ui, &mut c, &mut mods, &mut cfg, Some("Steve"), true);
        let mut batch = horizon_client::hud::HudBatch::new([1280, 760], horizon_client::hud::GuiScale { requested: 0, unicode: false });
        c.finish(&mut batch);
        assert!(!batch.vertices.is_empty());
    }
}
