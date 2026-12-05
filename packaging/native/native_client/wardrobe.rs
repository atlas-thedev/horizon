//! `Wardrobe`: the player's Native locker inside the game: the store
//! catalogue, what they own and wear, and equipping. Every request runs on a
//! background thread; the menu only reads the snapshot.
#![allow(dead_code)]

use super::net::{self, HttpError};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// (no glasses: the store stopped selling them on 2026-11-14)
pub const SLOTS: [&str; 6] = ["capes", "hats", "back", "shoes", "hand", "auras"];
pub const SLOT_NAMES: [&str; 6] = ["Capes", "Hats", "Backs", "Shoes", "Hand Items", "Auras"];
const BACK: &str = "back";
const CAPES: &str = "capes";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub id: String,
    pub name: Option<String>,
    pub kind: Option<String>,
    pub slot: Option<String>,
    pub still_url: Option<String>,
    pub model_url: Option<String>,
    pub texture_url: Option<String>,
    pub dye_url: Option<String>,
    /// Animated capes: frames stacked top to bottom in one strip.
    pub strip_url: Option<String>,
    pub frames: u32,
    pub fps: f32,
    /// Made with a Native partner (e.g. Aurex): its name, PNG logo and colour.
    pub partner_name: Option<String>,
    pub partner_logo: Option<String>,
    pub partner_accent: u32,
    pub dyeable: bool,
    pub dye_default: Option<String>,
    pub dye_colors: Vec<String>,
}

impl Item {
    pub fn animated(&self) -> bool {
        self.strip_url.is_some() && self.frames > 1 && self.fps > 0.0
    }

    /// The strip frame showing at `seconds`.
    pub fn frame(&self, seconds: f64) -> usize {
        ((seconds * f64::from(self.fps)) as usize) % (self.frames.max(1) as usize)
    }

    pub fn is_cape(&self) -> bool {
        self.kind.as_deref() != Some("cosmetic")
    }

    /// Slot key: "capes" for capes.
    pub fn group(&self) -> &str {
        if self.is_cape() { CAPES } else { self.slot.as_deref().unwrap_or("hats") }
    }

    pub fn model_hash(&self) -> Option<String> {
        hash_of(self.model_url.as_deref())
    }

    pub fn texture_hash(&self) -> Option<String> {
        hash_of(self.texture_url.as_deref())
    }

    pub fn display(&self) -> &str {
        self.name.as_deref().unwrap_or(&self.id)
    }


}

/// A saved skin owned by the signed-in Native account.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedSkin {
    pub id: String,
    pub name: String,
    pub model: String,
}

impl SavedSkin {
    pub fn is_slim(&self) -> bool {
        self.model.eq_ignore_ascii_case("slim")
    }
}

/// The 64-hex file name at the end of a texture URL.
pub fn hash_of(url: Option<&str>) -> Option<String> {
    let url = url?;
    let path = url.split('?').next().unwrap_or(url);
    let name = path.rsplit('/').next()?;
    let name = name.strip_suffix(".json").or_else(|| name.strip_suffix(".png")).unwrap_or(name);
    (name.len() == 64 && name.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))).then(|| name.to_owned())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Idle,
    Loading,
    Ready,
    Error,
    NoAccount,
}

#[derive(Clone, Debug)]
pub struct Locker {
    pub state: State,
    pub error: Option<String>,
    pub catalog: Vec<Item>,
    pub owned: HashSet<String>,
    /// Store cape worn.
    pub equipped: Option<String>,
    pub wearing: HashMap<String, String>,
    pub sides: HashMap<String, i32>,
    pub dyes: HashMap<String, String>,
    /// Item (or slot) id with a request in flight.
    pub busy: Option<String>,
    /// Saved skins belonging to the signed-in Native account.
    pub saved_skins: Vec<SavedSkin>,
    pub skins_loading: bool,
    pub active_skin_id: Option<String>,
    pub skin_busy: Option<String>,
    pub skin_notice: Option<String>,
    skins_loaded_at: Option<Instant>,
    loaded_at: Option<Instant>,
    session_gen: u64,
}

fn locker() -> &'static Mutex<Locker> {
    static LOCKER: std::sync::OnceLock<Mutex<Locker>> = std::sync::OnceLock::new();
    LOCKER.get_or_init(|| Mutex::new(empty()))
}

fn empty() -> Locker {
        Locker {
            state: State::Idle,
            error: None,
            catalog: Vec::new(),
            owned: HashSet::new(),
            equipped: None,
            wearing: HashMap::new(),
            sides: HashMap::new(),
            dyes: HashMap::new(),
            busy: None,
            saved_skins: Vec::new(),
            skins_loading: false,
            active_skin_id: None,
            skin_busy: None,
            skin_notice: None,
            skins_loaded_at: None,
            loaded_at: None,
            session_gen: u64::MAX,
        }
}

/// Clears all per-account cosmetics, capes, dyes and saved skins after switching accounts or signing out.
pub fn reset() {
    let mut l = lock();
    l.session_gen = net::generation();
    l.owned.clear();
    l.equipped = None;
    l.wearing.clear();
    l.sides.clear();
    l.dyes.clear();
    l.saved_skins.clear();
    l.active_skin_id = None;
    l.skins_loading = false;
    l.skin_busy = None;
    l.skin_notice = None;
    l.skins_loaded_at = None;
    l.loaded_at = None;
    l.busy = None;
    l.error = None;
    l.state = if net::signed_in() { State::Idle } else { State::NoAccount };
}

/// Keeps wardrobe state aligned with the active Native session, reloading when a new account signs in.
pub fn sync_session() {
    let sgen = net::generation();
    let changed = lock().session_gen != sgen;
    if !changed {
        return;
    }
    reset();
    if net::signed_in() {
        refresh(true);
    }
}

fn lock() -> MutexGuard<'static, Locker> {
    locker().lock().unwrap_or_else(|e| e.into_inner())
}

/// A copy of the locker for the frame to read.
pub fn snapshot() -> Locker {
    lock().clone()
}

/// Serialises the requests, so a quick second tap never races the first.
fn io_lock() -> MutexGuard<'static, ()> {
    static IO: Mutex<()> = Mutex::new(());
    IO.lock().unwrap_or_else(|e| e.into_inner())
}

/// Where the store's textures are: `{api}/csl/textures/`.
pub fn base() -> String {
    format!("{}/csl/textures/", net::api())
}

fn text(o: &Value, k: &str) -> Option<String> {
    o.get(k).and_then(Value::as_str).map(str::to_owned)
}

/// Capes and cosmetics only. The store also sells emotes (kind "emote") and bundles: they have no slot, so they landed
/// among the capes as empty cards. Emotes have their own page in the Native menu.
fn wearable(o: &Value) -> bool {
    o.is_object() && matches!(o.get("kind").and_then(Value::as_str), None | Some("cape") | Some("cosmetic"))
}

fn parse_item(o: &Value) -> Item {
    let partner = o.get("partner").filter(|p| p.is_object());
    let accent = partner
        .and_then(|p| text(p, "accent"))
        .filter(|a| a.len() == 7 && a.starts_with('#') && a[1..].bytes().all(|b| b.is_ascii_hexdigit()))
        .and_then(|a| u32::from_str_radix(&a[1..], 16).ok())
        .map_or(0xFF8B5CF6, |v| 0xFF000000 | v);
    let dye_colors = o
        .get("dyeColors")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter_map(|hex| {
            let h = hex.trim_start_matches('#');
            (h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit())).then(|| format!("#{}", h.to_ascii_lowercase()))
        })
        .collect();
    Item {
        id: text(o, "id").unwrap_or_default(),
        name: text(o, "name"),
        kind: text(o, "kind"),
        slot: text(o, "slot"),
        still_url: text(o, "stillUrl"),
        model_url: text(o, "modelUrl"),
        texture_url: text(o, "textureUrl"),
        dye_url: text(o, "dyeUrl"),
        strip_url: text(o, "stripUrl"),
        frames: o.get("frames").and_then(Value::as_u64).unwrap_or(1) as u32,
        fps: o.get("fps").and_then(Value::as_f64).unwrap_or(0.0) as f32,
        partner_name: partner.and_then(|p| text(p, "name")),
        partner_logo: partner.and_then(|p| text(p, "logoPng")),
        partner_accent: accent,
        dyeable: o.get("dyeable").and_then(Value::as_bool).unwrap_or(false),
        dye_default: text(o, "dyeDefault"),
        dye_colors,
    }
}

fn string_map(o: &Value, key: &str) -> HashMap<String, String> {
    o.get(key)
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_owned())))
        .collect()
}

/// Reads `/v1/store/me` (or an equip reply) into the locker.
fn apply(l: &mut Locker, me: &Value) {
    apply_fields(l, me);
    save_dyes(&l.dyes);
    save_look(l);
}

fn apply_fields(l: &mut Locker, me: &Value) {
    if let Some(hidden) = me.get("ownedHidden").and_then(Value::as_array) {
        for e in hidden.iter().filter(|e| wearable(e)) {
            let item = parse_item(e);
            if !item.id.is_empty() && !l.catalog.iter().any(|i| i.id == item.id) {
                l.catalog.push(item);
            }
        }
    }
    if let Some(owned) = me.get("owned").and_then(Value::as_array) {
        l.owned = owned
            .iter()
            .filter_map(|e| e.get("id").and_then(Value::as_str).or_else(|| e.as_str()))
            .map(str::to_owned)
            .collect();
    }
    l.equipped = text(me, "equipped");
    l.wearing = string_map(me, "wearing");
    l.sides = me
        .get("sides")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(k, v)| {
            let side = v.as_i64().map(|n| n as i32).unwrap_or_else(|| match v.as_str() {
                Some(s) if s.starts_with('l') => 1,
                Some(s) if s.starts_with('r') => 2,
                _ => 0,
            });
            (k.clone(), side)
        })
        .collect();
    l.dyes = string_map(me, "dyes");
}

// ── the look kept on disk, so the title screen shows it before the store answers ──

fn look_file() -> Option<std::path::PathBuf> {
    super::game_dir().map(|d| d.join(".native").join("look.json"))
}

/// The Native account a look belongs to: (id, name).
fn look_owner() -> Option<(Option<String>, Option<String>)> {
    let a = net::account()?;
    (a.id.is_some() || a.name.is_some()).then_some((a.id, a.name))
}

fn item_json(i: &Item) -> Value {
    let mut o = json!({
        "id": i.id, "name": i.name, "kind": i.kind, "slot": i.slot,
        "stillUrl": i.still_url, "modelUrl": i.model_url, "textureUrl": i.texture_url,
        "dyeUrl": i.dye_url, "stripUrl": i.strip_url, "frames": i.frames, "fps": i.fps,
        "dyeable": i.dyeable, "dyeDefault": i.dye_default, "dyeColors": i.dye_colors,
    });
    if let Some(name) = &i.partner_name {
        o["partner"] = json!({
            "name": name,
            "logoPng": i.partner_logo,
            "accent": format!("#{:06x}", i.partner_accent & 0xFF_FFFF),
        });
    }
    o
}

/// Writes what is worn now (only the worn items, not the whole catalogue).
fn save_look(l: &Locker) {
    if cfg!(test) {
        return;
    }
    let (Some(file), Some((id, name))) = (look_file(), look_owner()) else { return };
    let worn: Vec<Value> = l
        .catalog
        .iter()
        .filter(|i| is_worn(l, i))
        .map(item_json)
        .collect();
    let look = json!({
        "id": id, "name": name, "items": worn,
        "equipped": l.equipped, "wearing": l.wearing, "sides": l.sides, "dyes": l.dyes,
    });
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = file.with_extension("json.tmp");
    if std::fs::write(&tmp, look.to_string()).is_ok() && std::fs::rename(&tmp, &file).is_err() {
        let _ = std::fs::remove_file(tmp);
    }
    *cached() = None;
}

fn cached() -> MutexGuard<'static, Option<(Value, Locker)>> {
    static CACHED: Mutex<Option<(Value, Locker)>> = Mutex::new(None);
    CACHED.lock().unwrap_or_else(|e| e.into_inner())
}

/// The look saved last time, when it belongs to the account signed in now.
fn saved_look() -> Option<Locker> {
    if net::ticket().is_none() {
        return None;
    }
    let (id, name) = look_owner()?;
    let mut slot = cached();
    if slot.is_none() {
        let file = look_file()?;
        if std::fs::metadata(&file).ok()?.len() > 256 * 1024 {
            return None;
        }
        let v: Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
        let mut l = empty();
        l.catalog = v.get("items").and_then(Value::as_array).into_iter().flatten()
            .filter(|e| wearable(e)).map(parse_item).collect();
        l.owned = l.catalog.iter().map(|i| i.id.clone()).collect();
        apply_fields(&mut l, &v);
        l.state = State::Ready;
        *slot = Some((v, l));
    }
    let (v, l) = slot.as_ref()?;
    let same = match (&id, v.get("id").and_then(Value::as_str)) {
        (Some(a), Some(b)) => a == b,
        _ => name.as_deref().zip(v.get("name").and_then(Value::as_str)).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b)),
    };
    same.then(|| l.clone())
}

/// What the player wears, for the title screen: the live locker once it has loaded, until then the saved look.
pub fn look() -> Locker {
    let l = snapshot();
    if l.state == State::Ready {
        return l;
    }
    saved_look().unwrap_or(l)
}

/// Starts decoding the saved look's pictures and models while the game is still loading.
pub fn preload_look() {
    if let Some(l) = saved_look() {
        super::preview3d::preload_equipped(&l);
    }
}

fn dyes_file() -> Option<std::path::PathBuf> {
    super::game_dir().map(|d| d.join(".native").join("dyes.json"))
}

fn save_dyes(dyes: &HashMap<String, String>) {
    if cfg!(test) {
        return;
    }
    let Some(file) = dyes_file() else { return };
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(file, json!(dyes).to_string());
}

/// Loads (or reloads when older than 30 s) the catalogue and the locker.
pub fn refresh(force: bool) {
    let gen_at_start = net::generation();
    {
        let mut l = lock();
        if l.session_gen != gen_at_start {
            drop(l);
            reset();
            l = lock();
        }
        let fresh = l.loaded_at.is_some_and(|t| t.elapsed() < Duration::from_secs(30));
        if l.state == State::Loading || (!force && l.state == State::Ready && fresh) {
            return;
        }
        if l.state != State::Ready {
            l.state = State::Loading;
        }
    }
    let _ = std::thread::Builder::new().name("Native wardrobe".into()).spawn(move || {
        let _io = io_lock();
        let api = net::api();
        let result = (|| -> Result<(), HttpError> {
            let ticket = net::ticket().filter(|_| net::signed_in());
            let (catalog, me) = std::thread::scope(|scope| {
                let api = &api;
                let profile = ticket.as_deref().map(|ticket| {
                    scope.spawn(move || net::get_json(&format!("{api}/v1/store/me"), Some(ticket)))
                });
                let catalog = net::get_json(&format!("{api}/v1/store/catalog"), None);
                (catalog, profile.map(|worker| worker.join().expect("locker request panicked")))
            });
            let items: Vec<Item> = catalog?
                .get("items")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|e| wearable(e))
                .map(parse_item)
                .collect();
            if net::generation() != gen_at_start || net::ticket().filter(|_| net::signed_in()) != ticket {
                return Ok(());
            }
            let mut l = lock();
            l.catalog = items;
            let Some(me) = me else {
                l.state = State::NoAccount;
                return Ok(());
            };
            apply(&mut l, &me?);
            l.loaded_at = Some(Instant::now());
            l.error = None;
            l.state = State::Ready;
            let equipped = l.clone();
            drop(l);
            super::preview3d::preload_equipped(&equipped);
            Ok(())
        })();
        if let Err(e) = result {
            let mut l = lock();
            if e == HttpError::Unauthorized {
                if let Some(t) = net::ticket() {
                    net::rejected(&t);
                }
                l.state = State::NoAccount;
                return;
            }
            net::unreachable();
            l.error = Some("Could not load your locker.".to_owned());
            if l.state != State::Ready {
                l.state = State::Error;
            }
        }
    });
}

/// Owned items in one slot group, in catalogue order.
pub fn owned_in(l: &Locker, group: &str) -> Vec<Item> {
    l.catalog.iter().filter(|i| l.owned.contains(&i.id) && i.group() == group).cloned().collect()
}

pub fn owned_total(l: &Locker) -> usize {
    l.catalog.iter().filter(|item| l.owned.contains(&item.id)).count()
}

pub fn item(l: &Locker, id: Option<&str>) -> Option<Item> {
    let id = id?;
    l.catalog.iter().find(|i| i.id == id).cloned()
}

pub fn is_worn(l: &Locker, i: &Item) -> bool {
    if i.is_cape() {
        l.equipped.as_deref() == Some(i.id.as_str())
    } else {
        l.wearing.get(i.group()).is_some_and(|w| *w == i.id)
    }
}

/// Takes off whatever is worn in a slot group ("capes", "hats", ...).
pub fn unequip_slot(group: &str) {
    let worn = {
        let l = lock();
        if l.busy.is_some() {
            return;
        }
        if group == CAPES { item(&l, l.equipped.as_deref()) } else { item(&l, l.wearing.get(group).map(String::as_str)) }
    };
    if let Some(w) = worn {
        toggle(&w);
    }
}

/// Picks the side (`1` = left, `2` = right) for a hand item.
pub fn set_side(slot: &str, side: i32) {
    {
        let mut l = lock();
        if l.busy.is_some() {
            return;
        }
        l.sides.insert(slot.to_owned(), side);
        l.busy = Some(format!("side:{slot}"));
    }
    let body = json!({ "slot": slot, "itemId": Value::Null, "side": if side == 1 { "left" } else { "right" } });
    post(body, None);
}

/// Saves a dye hex (`#rrggbb`) or `None` (default) for a dyeable cosmetic.
pub fn set_dye(i: &Item, color: Option<&str>) {
    if !i.dyeable {
        return;
    }
    let next_hex = color
        .filter(|c| !i.dye_default.as_deref().is_some_and(|d| d.eq_ignore_ascii_case(c)))
        .map(str::to_ascii_lowercase);
    {
        let mut l = lock();
        if l.busy.is_some() {
            return;
        }
        if let Some(ref hex) = next_hex {
            l.dyes.insert(i.id.clone(), hex.clone());
        } else {
            l.dyes.remove(&i.id);
        }
        save_dyes(&l.dyes);
        l.busy = Some(format!("dye:{}", i.id));
    }
    let id = i.id.clone();
    let _ = std::thread::Builder::new().name("Native dye".into()).spawn(move || {
        let _io = io_lock();
        let api = net::api();
        let ticket = net::ticket();
        let body = json!({ "itemId": id, "color": next_hex });
        match net::post_json(&format!("{api}/v1/store/dye"), ticket.as_deref(), &body) {
            Ok(reply) => {
                let mut l = lock();
                if reply.get("dyes").is_some_and(Value::is_object) {
                    l.dyes = string_map(&reply, "dyes");
                    save_dyes(&l.dyes);
                }
                l.error = None;
            }
            Err(_) => {
                lock().error = Some("Could not save colour.".to_owned());
            }
        }
        lock().busy = None;
    });
}

// ── Saved skins ──────────────────────────────────────────────────────

fn parse_saved_skins(container: &Value) -> Vec<SavedSkin> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let Some(arr) = container.get("skins").and_then(Value::as_array) else { return out };
    for (idx, s) in arr.iter().enumerate() {
        let Some(id) = text(s, "id").filter(|id| !id.is_empty()) else { continue };
        if !seen.insert(id.clone()) {
            continue;
        }
        let name = text(s, "name").filter(|v| !v.trim().is_empty()).unwrap_or_else(|| format!("Saved skin {}", idx + 1));
        let model = text(s, "model").filter(|v| !v.is_empty()).unwrap_or_else(|| "classic".to_owned());
        out.push(SavedSkin { id, name, model });
    }
    out
}

/// Fetch the signed-in account's own saved skins by stable wardrobe ID.
pub fn refresh_skins(force: bool) {
    let generation = net::generation();
    let Some(ticket) = net::ticket().filter(|_| net::signed_in()) else { return };
    {
        let mut l = lock();
        let fresh = l.skins_loaded_at.is_some_and(|at| at.elapsed() < Duration::from_secs(60));
        if l.skins_loading || (!force && fresh) {
            return;
        }
        l.skins_loading = true;
    }
    let api = net::api();
    let result = std::thread::Builder::new().name("Native skins".into()).spawn(move || {
        let response = net::get_json(&format!("{api}/v1/mod/wardrobe/skins"), Some(&ticket));
        let mut l = lock();
        if l.session_gen != generation || net::generation() != generation {
            return;
        }
        l.skins_loading = false;
        l.skins_loaded_at = Some(Instant::now());
        match response {
            Ok(value) => {
                l.saved_skins = parse_saved_skins(&value);
                l.active_skin_id = text(&value, "currentId");
                l.skin_notice = None;
            }
            Err(_) => l.skin_notice = Some("Could not load saved skins".into()),
        }
    });
    if result.is_err() {
        lock().skins_loading = false;
    }
}

/// Equips a saved skin after the backend confirms the change.
pub fn equip_skin(skin: &SavedSkin) {
    let generation = net::generation();
    let Some(ticket) = net::ticket().filter(|_| net::signed_in()) else { return };
    {
        let mut l = lock();
        if l.skin_busy.is_some() {
            return;
        }
        l.skin_busy = Some(skin.id.clone());
        l.skin_notice = None;
    }
    let skin = skin.clone();
    let api = net::api();
    let result = std::thread::Builder::new().name("Native equip skin".into()).spawn(move || {
        let response = net::post_json(&format!("{api}/v1/skins/equip"), Some(&ticket), &json!({"id": skin.id}));
        let mut l = lock();
        if l.session_gen != generation || net::generation() != generation {
            return;
        }
        l.skin_busy = None;
        match response {
            Ok(_) => {
                l.active_skin_id = Some(skin.id);
                l.skin_notice = Some(format!("Equipped {}", skin.name));
            }
            Err(HttpError::Status(_, Some(message))) => l.skin_notice = Some(message),
            Err(_) => l.skin_notice = Some("Could not equip the skin".into()),
        }
    });
    if result.is_err() {
        lock().skin_busy = None;
    }
}

/// Puts the item on, or takes it off when it is worn.
pub fn toggle(i: &Item) {
    let swap;
    let (off, body);
    {
        let mut l = lock();
        if l.busy.is_some() {
            return;
        }
        off = is_worn(&l, i);
        body = if off {
            if i.is_cape() { json!({ "itemId": Value::Null }) } else { json!({ "slot": i.group(), "itemId": Value::Null }) }
        } else {
            json!({ "itemId": i.id })
        };
        // Optimistic. Wings / backpacks hang where the cloak does: putting one on takes the cloak off, and a cloak
        // takes the back item off (the server swaps them too).
        let mut s = None;
        if i.is_cape() {
            l.equipped = if off { None } else { Some(i.id.clone()) };
            if !off && l.wearing.remove(BACK).is_some() {
                s = Some(BACK);
            }
        } else {
            if off {
                l.wearing.remove(i.group());
            } else {
                l.wearing.insert(i.group().to_owned(), i.id.clone());
            }
            if !off && i.group() == BACK && l.equipped.take().is_some() {
                s = Some(CAPES);
            }
        }
        swap = s;
        l.busy = Some(i.id.clone());
    }
    post(body, swap);
}

/// `swap`: the slot ("capes" / "back") the server should have emptied; an older server that kept it gets asked once more.
fn post(body: Value, swap: Option<&'static str>) {
    let _ = std::thread::Builder::new().name("Native equip".into()).spawn(move || {
        let _io = io_lock();
        let api = net::api();
        let ticket = net::ticket();
        let result = (|| -> Result<(), HttpError> {
            // A cloak and a back item hang in the same place: take the other one off first, so the server never
            // keeps both (not every server swaps them by itself).
            if let Some(slot) = swap {
                let off = if slot == BACK { json!({ "slot": BACK, "itemId": Value::Null }) } else { json!({ "itemId": Value::Null }) };
                net::post_json(&format!("{api}/v1/store/equip"), ticket.as_deref(), &off)?;
            }
            let reply = net::post_json(&format!("{api}/v1/store/equip"), ticket.as_deref(), &body)?;
            let mut l = lock();
            apply(&mut l, &reply);
            let still_there = match swap {
                Some(CAPES) => l.equipped.is_some(),
                Some(BACK) => l.wearing.contains_key(BACK),
                _ => false,
            };
            drop(l);
            if still_there {
                let off = if swap == Some(BACK) { json!({ "slot": BACK, "itemId": Value::Null }) } else { json!({ "itemId": Value::Null }) };
                let reply = net::post_json(&format!("{api}/v1/store/equip"), ticket.as_deref(), &off)?;
                apply(&mut lock(), &reply);
            }
            lock().error = None;
            Ok(())
        })();
        match result {
            Ok(()) => {}
            Err(HttpError::Unauthorized) => {
                if let Some(t) = &ticket {
                    net::rejected(t);
                }
                lock().state = State::NoAccount;
            }
            Err(e) => {
                let mut l = lock();
                // It worked, the reply was just big: read the locker again.
                if e == HttpError::TooLarge {
                    l.error = None;
                } else {
                    l.error = Some(
                        if matches!(e, HttpError::Status(403, _)) { "Add it to your locker in the launcher first." } else { "Could not change your look. Try again." }
                            .to_owned(),
                    );
                }
                l.loaded_at = None;
                drop(l);
                refresh(true);
            }
        }
        lock().busy = None;
    });
}

/// The dye colour the player gave an item, as a 6-digit hex.
pub fn dye(l: &Locker, i: &Item) -> Option<String> {
    let d = l.dyes.get(&i.id)?;
    let d = d.trim_start_matches('#');
    (d.len() == 6 && d.bytes().all(|b| b.is_ascii_hexdigit())).then(|| d.to_ascii_lowercase())
}

/// The URL of a worn cosmetic's texture, dyed when the player dyed it.
pub fn texture_url(l: &Locker, i: &Item) -> Option<String> {
    if let (Some(dye), Some(url)) = (dye(l, i), i.dye_url.as_deref()) {
        return Some(format!("{url}{dye}"));
    }
    match i.texture_hash() {
        Some(h) => Some(net::hash_url(&base(), &h)),
        None => i.texture_url.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_read_the_stores_json() {
        let hash = "a".repeat(64);
        let i = parse_item(&json!({
            "id": "wings", "name": "Wings", "kind": "cosmetic", "slot": "back",
            "modelUrl": format!("https://x/csl/textures/{hash}"), "textureUrl": format!("https://x/{hash}?v=2"),
            "partner": {"name": "Aurex Hosting", "accent": "#112233"}
        }));
        assert_eq!(i.group(), "back");
        assert!(!i.is_cape());
        assert_eq!(i.model_hash().as_deref(), Some(hash.as_str()));
        assert_eq!(i.texture_hash().as_deref(), Some(hash.as_str()));
        assert_eq!(i.partner_accent, 0xFF112233);
        let cape = parse_item(&json!({"id": "c", "frames": 4, "fps": 8, "stripUrl": "https://x/s"}));
        assert!(cape.is_cape() && cape.animated());
        assert_eq!(cape.frame(0.5), 0);
        assert_eq!(cape.frame(1.0), 0);
        assert_eq!(cape.frame(0.3), 2);
    }

    #[test]
    fn emotes_and_bundles_stay_out_of_the_locker() {
        assert!(wearable(&json!({"id": "c"})) && wearable(&json!({"id": "c", "kind": "cape"})));
        assert!(wearable(&json!({"id": "h", "kind": "cosmetic", "slot": "hats"})));
        assert!(!wearable(&json!({"id": "emote-hi", "kind": "emote"})));
        assert!(!wearable(&json!({"id": "set", "kind": "bundle"})));
    }

    #[test]
    fn the_locker_reads_what_is_owned_and_worn() {
        let mut l = Locker {
            state: State::Ready,
            error: None,
            catalog: vec![Item { id: "a".into(), ..Item::default() }],
            owned: HashSet::new(),
            equipped: None,
            wearing: HashMap::new(),
            sides: HashMap::new(),
            dyes: HashMap::new(),
            busy: None,
            saved_skins: Vec::new(),
            skins_loading: false,
            active_skin_id: None,
            skin_busy: None,
            skin_notice: None,
            skins_loaded_at: None,
            loaded_at: None,
            session_gen: 0,
        };
        apply(
            &mut l,
            &json!({"owned": [{"id": "a"}, "b"], "equipped": "a", "wearing": {"hats": "h"}, "sides": {"hats": "left"}, "dyes": {"h": "#FF00AA"}}),
        );
        assert!(l.owned.contains("a") && l.owned.contains("b"));
        assert_eq!(l.sides["hats"], 1);
        let cape = l.catalog[0].clone();
        assert!(is_worn(&l, &cape));
        let hat = Item { id: "h".into(), kind: Some("cosmetic".into()), slot: Some("hats".into()), ..Item::default() };
        assert!(is_worn(&l, &hat));
        assert_eq!(dye(&l, &hat).as_deref(), Some("ff00aa"));
    }
}
