//! Native Client in game: the Rust port of native-mod's UI runtime
//! (`UiRuntime`, `Game`, `HudOverlay`) and its modules. It draws on the Native
//! UI canvas (`horizon_client::native_ui`) once a frame, from `Game::hud`, and
//! sees every window event first, from `handle_window_event`.
//!
//! `tools/native/native_client.py` copies this folder to
//! `crates/horizon-client/src/game/native_client/`. As a child of `game` it
//! reads the game's own state directly; its own state lives on the game's
//! thread.

mod discord_module;
mod emote_wheel;
mod emotes_view;
mod waypoints;
mod waypoints_module;
mod waypoints_view;
mod emote_camera;
mod emotes_module;
mod extra_modules;
mod gameplay_modules;
mod ads;
mod avatars;
mod boxes;
mod chat_media;
mod common;
mod gif;
mod home;
mod hud_editor;
mod hud_modules;
mod keys;
mod locker;
mod markers_module;
mod mc_font;
mod menu;
mod music;
mod music_modules;
mod music_view;
mod module;
mod modules;
mod qol_modules;
pub(super) mod net;
mod game_theme;
mod onboarding;
mod pause_view;
mod overlay_modules;
mod preview3d;
mod relay;
mod relay_chat;
mod relay_view;
mod previews;
mod screenshots;
mod scroll;
mod servers_dialogs;
mod servers_view;
mod setting;
mod status;
mod status_modules;
mod svc;
mod textfield;
mod title_accounts;
mod standalone_accounts;
mod title_view;
mod title_world;
mod toasts;
mod ui;
mod uiconfig;
mod voice;
mod voice_audio;
mod voice_modules;
mod voice_net;
mod wardrobe;
mod world_create;
mod widgets;

use super::{Game, ItemStack, Screen};
use std::collections::HashMap;
use horizon_client::hud::HudBatch;
use horizon_client::native_ui::{self, Canvas};
use hud_editor::HudEditor;
use menu::Menu;
use module::{GameView, Hud};
use modules::Modules;
use ui::{Event, Ui};
use uiconfig::UiConfig;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::time::{Duration, Instant};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::keyboard::PhysicalKey;

/// The id the Native menu opens its own screen under (`native_mod_screen_open`).
const MOD_ID: &str = "native-client";

struct State {
    canvas: Canvas,
    modules: Modules,
    /// Click times in the last second (`Game.click`).
    clicks: [VecDeque<Instant>; 2],
    /// The last position and when, for the speed read-out.
    moved: Option<([f64; 3], Instant)>,
    speed: f32,
    ui: Ui,
    menu: Menu,
    cfg: UiConfig,
    onboarding: onboarding::Onboarding,
    theme_sync: game_theme::Sync,
    startup_reveal: Option<f64>,
    /// Input events since the last frame, for the Native UI.
    events: Vec<Event>,
    was_open: bool,
    editor: HudEditor,
    /// True while the HUD editor (with the hub) is up; else the menu.
    editing: bool,
    /// The signed-in player's name, read when the screen opens.
    who: String,
    /// The stacks the status modules show this frame (`StackView::key` is an index).
    items: Vec<ItemStack>,
    /// The made-up stacks of previews, by key.
    sample_items: HashMap<u64, ItemStack>,
    /// Max durability per preview stack key, for title-screen previews.
    sample_max: HashMap<u64, u32>,
    /// Effect ids by `status_modules::effect_key`, for the icons.
    effect_names: HashMap<u64, String>,
    /// GLFW codes of the keys and mouse buttons held, as the window events told.
    held: std::collections::HashSet<i32>,
    /// Keys and mouse buttons pressed since the last frame. A press and release that both land between two
    /// frames would never show in `held`, so each press also counts as down for the next frame read.
    tapped: std::collections::HashSet<i32>,
    /// The game's own toggle-sprint and toggle-sneak options before Toggle Sprint took them over.
    /// The game's own toggle-sprint and toggle-sneak options before Toggle Sprint took them over.
    toggles_before: Option<(bool, bool)>,
    /// Freelook put the camera behind the player (it goes back to first person when Freelook ends).
    freelook_switched: bool,
    /// The Relay chat, and whether it is what the Native screen shows.
    relay: relay_view::RelayView,
    pause: pause_view::PauseView,
    pause_was: bool,
    relay_open: bool,
    emote_wheel: emote_wheel::Wheel,
    emote_camera: emote_camera::Camera,
    /// The Native title: its view, what is open over it (0 nothing, 1 the menu, 2 Relay, 3 the HUD editor), whether
    /// it was drawn last frame and what it asked of the game.
    title: title_view::TitleView,
    title_overlay: u8,
    title_was: bool,
    /// The title's own page (not the server list) is showing: the new title shades its panorama itself.
    title_main: bool,
    title_pending: Option<title_view::TitleAct>,
    /// The Native multiplayer screen, and whether the game's own was asked for (until the title shows again).
    servers: servers_view::ServersView,
    servers_dialog: servers_dialogs::ServerDialog,
    /// The list as last shown: an open dialog draws over it (the game's dialog screens do not carry the list).
    servers_last: Option<servers_view::ServersInfo>,
    servers_classic: bool,
    world_create: world_create::WorldCreate,
    /// The chat to open the Relay screen on (from a toast).
    relay_select: Option<String>,
    /// Server address queued to connect once the title screen is reached (Join Friend / Party Warp).
    pending_connect: Option<String>,
    toasts: toasts::Toasts,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|cell| {
        let mut slot = cell.borrow_mut();
        let state = slot.get_or_insert_with(|| {
            net::start(game_dir());
            horizon_client::native_skins::set_asset_reader(net::texture_bytes);
            relay::start();
            music::init(game_dir().as_deref());
            music::start();
            waypoints::store().init(game_dir().as_deref());
            State {
            canvas: native_ui::canvas(),
            modules: Modules::new(game_dir()),
            clicks: [VecDeque::new(), VecDeque::new()],
            moved: None,
            speed: 0.0,
            ui: Ui::default(),
            menu: Menu::new_in(game_dir()),
            cfg: UiConfig::load(game_dir().as_deref()),
            onboarding: onboarding::Onboarding::default(),
            theme_sync: game_theme::Sync::default(),
            startup_reveal: None,
            events: Vec::new(),
            was_open: false,
            editor: HudEditor::new(),
            editing: true,
            who: String::new(),
            items: Vec::new(),
            sample_items: sample_stacks(),
            sample_max: sample_max_damage(),
            effect_names: sample_effect_names(),
            held: std::collections::HashSet::new(),
            tapped: std::collections::HashSet::new(),
            toggles_before: None,
            freelook_switched: false,
            relay: relay_view::RelayView::new(),
            pause: pause_view::PauseView,
            pause_was: false,
            relay_open: false,
            emote_wheel: emote_wheel::Wheel::default(),
            emote_camera: emote_camera::Camera::default(),
            title: title_view::TitleView::default(),
            title_overlay: 0,
            title_was: false,
            title_main: false,
            title_pending: None,
            servers: servers_view::ServersView::default(),
            servers_dialog: servers_dialogs::ServerDialog::default(),
            servers_last: None,
            servers_classic: false,
            world_create: world_create::WorldCreate::default(),
            relay_select: None,
            pending_connect: None,
            toasts: toasts::Toasts::default(),
            }
        });
        f(state)
    })
}

/// The instance folder: where the launcher put the game, else the working folder.
fn game_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("NATIVE_GAME_DIR")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::current_dir().ok())
}

/// A voice key pressed in the world: true when it did something (answer, decline, cancel, mute, deafen).
fn voice_key(glfw: i32) -> bool {
    const V: i32 = 86;
    const N: i32 = 78;
    if let Some(ring) = voice::incoming() {
        if glfw == V {
            voice::accept(&ring.key);
            return true;
        }
        if glfw == N {
            voice::decline(&ring.key);
            return true;
        }
    } else if glfw == N && voice::calling().is_some() {
        voice::leave_call();
        return true;
    }
    let (mute, deafen) = with_state(|s| voice_modules::keys(&s.modules));
    if glfw == mute {
        voice::toggle_mute();
        return true;
    }
    if glfw == deafen {
        voice::toggle_deafen();
        return true;
    }
    false
}

/// The Music page's keys: play / pause, next, previous. True when `key` is one of them.
fn music_key(cfg: &UiConfig, key: i32) -> bool {
    if key < 0 {
        return false;
    }
    if key == cfg.music_play_key {
        music::toggle();
    } else if key == cfg.music_next_key {
        music::next();
    } else if key == cfg.music_prev_key {
        music::previous();
    } else {
        return false;
    }
    true
}

/// `Keys.name`, from a binding's key name (`key.keyboard.w` -> `W`).
fn key_label(name: &str) -> Option<String> {
    let last = name.rsplit('.').next()?;
    if name == "key.keyboard.unknown" || last.is_empty() {
        return None;
    }
    let mut chars = last.chars();
    let first = chars.next()?.to_uppercase().collect::<String>();
    Some(format!("{first}{}", chars.as_str()))
}

impl Game<'_> {
    /// `Game.update`: what the modules read this frame.
    fn native_view(&mut self, state: &mut State) -> GameView {
        let player = self.native_player();
        let now = Instant::now();
        for q in &mut state.clicks {
            while q.front().is_some_and(|t| now.duration_since(*t) > Duration::from_secs(1)) {
                q.pop_front();
            }
        }
        if let Some(p) = &player {
            let at = [p.x, p.y, p.z];
            if let Some((last, when)) = state.moved {
                let dt = now.duration_since(when).as_secs_f32();
                if dt >= 0.05 {
                    let d = ((at[0] - last[0]).powi(2) + (at[2] - last[2]).powi(2)).sqrt() as f32;
                    // Smoothed, so the number does not flicker with every frame's step.
                    state.speed += (d / dt - state.speed) * 0.5;
                    state.moved = Some((at, now));
                }
            } else {
                state.moved = Some((at, now));
            }
        } else {
            state.moved = None;
            state.speed = 0.0;
        }
        let bindings = ["key.forward", "key.left", "key.back", "key.right", "key.jump", "key.sneak", "key.sprint"];
        let mut keys: [Option<String>; 9] = Default::default();
        let mut down = [false; 9];
        for (i, name) in bindings.iter().enumerate() {
            let bound = self.settings.keys.get(name);
            keys[i] = key_label(bound);
            down[i] = horizon_client::keybinds::key_code(bound).is_some_and(|code| self.keys.contains(&code));
        }
        down[module::ATTACK] = self.left;
        down[module::USE] = self.right;
        let in_world = player.is_some() && self.title.is_none();
        let (mem_used, mem_max) = horizon_client::debug_overlay::ProcessMemory::read()
            .map_or((0, 0), |m| (m.used, m.max));
        state.items.clear();
        let vitals = if in_world && state.modules.needs_vitals() {
            self.native_vitals(&mut state.items, &mut state.effect_names)
        } else {
            module::Vitals::default()
        };
        let clock = self.native_clock();
        // Held now, plus anything pressed since the last frame (a quick tap released before this frame).
        let keys_now: std::collections::HashSet<i32> = state.held.union(&state.tapped).copied().collect();
        state.tapped.clear();
            let tw_now = native_ui::tweaks::get();
            GameView {
                vitals,
                focused: self.focused,
                idle_ms: self.last_input.elapsed().as_secs_f64() * 1000.0,
                keys_down: keys_now.iter().copied().collect(),
                sprint_toggled: (tw_now.toggle_sprint || self.settings.toggle_sprint) && self.toggles.is_down(1),
                sneak_toggled: (tw_now.toggle_sneak || self.settings.toggle_crouch) && self.toggles.is_down(0),
            target_living: in_world && self.crosshair_living() == Some(true),
            reach: if in_world { self.native_reach() } else { None },
            cooldowns: if in_world && state.modules.enabled("cooldowns") { self.native_cooldowns() } else { Vec::new() },
            day_time: clock.as_ref().map_or(0, |c| c.day_time),
            game_time: clock.as_ref().map_or(0, |c| c.game_time),
            dimension: player.as_ref().map(|p| p.dimension.to_string()).unwrap_or_default(),
            camera: if in_world {
                self.locator_camera.map(|(pos, yaw, pitch, fov)| waypoints::Camera { pos, yaw, pitch, fov })
            } else {
                None
            },
            world: if in_world { self.native_world().map(|w| w.0) } else { None },
            world_label: if in_world { self.native_world().map(|w| w.1) } else { None },
            look_block: if in_world && waypoints_module::wants_look(&state.modules, &keys_now) {
                self.aim().and_then(|(origin, dir)| self.clip_ray(origin, dir, waypoints_module::LOOK_RANGE)).map(|hit| hit.pos)
            } else {
                None
            },
            marker_target: if in_world && markers_module::wants_target(&state.modules, &keys_now) {
                self.native_marker_target()
            } else {
                None
            },
            player_name: {
                let pname = self.options.player_name();
                if !pname.is_empty() {
                    horizon_client::native_skins::set_local_player(Some(&pname));
                }
                pname
            },
            scoreboard_team: if in_world {
                let pname = self.options.player_name();
                self.score.board.players_team(&pname).map(|t| t.name.clone())
            } else {
                None
            },
            in_world,
            sample: false,
            fps: self.fps.round() as i32,
            x: player.as_ref().map_or(0.0, |p| p.x),
            y: player.as_ref().map_or(0.0, |p| p.y),
            z: player.as_ref().map_or(0.0, |p| p.z),
            yaw: player.as_ref().map_or(0.0, |p| p.yaw),
            pitch: player.as_ref().map_or(0.0, |p| p.pitch),
            speed: state.speed,
            ping: self.own_latency().unwrap_or(-1),
            server: self.server_address().map(str::to_owned),
            nearby_world: self.remote.as_ref().filter(|r| r.joined && in_world && !self.remote_screen_up())
                .map(|r| (r.level.clone(), r.hashed_seed)),
            cps_left: state.clicks[0].len() as u32,
            cps_right: state.clicks[1].len() as u32,
            mem_used,
            mem_max,
            keys,
            down,
            playing: in_world && self.screen == Screen::Playing,
            hud_allowed: in_world
                && matches!(self.screen, Screen::Playing | Screen::Chat | Screen::Mod)
                && !self.ui.hide_gui
                && !self.debug
                && !self.native_world_loading(),
        }
    }

    /// A world is being made or its terrain is coming in (the level loading, reconfiguring and world creation
    /// screens): the HUD modules stay off, as the game's own HUD does.
    fn native_world_loading(&self) -> bool {
        self.integrated_starting.is_some()
            || self.pending_entry.is_some()
            || self.pack_reload.is_some()
            || self.server_packs.prompt.is_some()
            || self.code_of_conduct.is_some()
            || self.dialog_open()
            || self.link_prompt.is_some()
            || self.command_prompt.is_some()
            || self.remote.as_ref().is_some_and(|r| !r.joined || r.level_load.is_active() || r.reconfiguring.is_some())
    }

    /// The Native Client window title: the game's version when known.
    pub(in crate::game) fn native_svc_packet(&mut self, channel: &str, data: &[u8]) {
        svc::on_custom_payload(channel, data);
    }

    pub(in crate::game) fn native_svc_login(&mut self) {
        let addr = self.server_address().map(str::to_owned);
        svc::on_login(addr.as_deref());
    }

    pub(in crate::game) fn native_svc_disconnect(&mut self) {
        voice::update_nearby(None);
        svc::on_disconnect();
    }

    /// Once a frame, over the game's HUD and screens: the Native UI.
    pub(super) fn native_ui_frame(&mut self, batch: &mut HudBatch) {
        use horizon_client::clipboard::Clipboard;
        // The connection/terrain screen owns the whole frame, even if a
        // pause or Native menu was open when loading began.
        let open = !self.remote_screen_up() && self.native_mod_screen() == Some(MOD_ID);
        let paused = self.native_pause_active();
        let pause_info = if paused { Some(self.native_pause_info()) } else { None };
        // The clipboard is read only when a paste shortcut came in.
        let clip = if open && with_state(|s| s.wants_paste() || (s.menu.wants_clipboard() && s.events.iter().any(|e|
            matches!(e, Event::Button { button: 0, pressed: false })))) {
            self.clipboard.get()
        } else {
            String::new()
        };
        let (action, copied, pause_action) = with_state(|state| {
            state.theme_sync.tick(&mut state.cfg);
            let g = self.native_view(state);
            home::tick(g.in_world, g.server.as_deref());
            let local = self.options.player_name();
            if g.in_world {
                let mut svc_pos: Vec<(u128, [f64; 3])> = Vec::new();
                for (id, _) in self.remote_player_names() {
                    if let Some(uuid) = self.remote_player_uuid(id)
                        && let Some(m) = self.mobs.iter().find(|m| m.id == id)
                    {
                        svc_pos.push((uuid, [m.position.x, m.position.y, m.position.z]));
                    }
                }
                svc::update_positions([g.x, g.y, g.z], &svc_pos);
            }
            for (channel, data) in svc::take_outgoing() {
                self.send(horizon_protocol::packets::play::Serverbound::CustomPayload(
                    horizon_protocol::packets::configuration::CustomPayload { channel, data },
                ));
            }
            let mut players: Vec<_> = self.remote_player_names().into_iter().map(|(id,n)| (id,n,self.remote_player_uuid(id).map(|u|format!("{u:032x}")))).collect();
            players.push((0,local.clone(),self.remote.as_ref().map(|r|format!("{:032x}",r.profile()))));
            let scope = if !g.in_world { String::new() } else if let Some(server)=self.server_address() { horizon_client::native_emotes::scope(server) } else { horizon_client::native_emotes::scope(&format!("local:{local}")) };
            horizon_client::native_emotes::tick(scope,players,&local,[g.x,g.y,g.z],[g.down[0],g.down[1],g.down[2],g.down[3],g.down[4],g.down[7],g.down[8]]);
            {
                use super::perspective::CameraType;
                let perspective = match self.camera_type {
                    CameraType::FirstPerson => 0,
                    CameraType::ThirdPersonBack => 1,
                    CameraType::ThirdPersonFront => 2,
                };
                if let Some(next) = state.emote_camera.update(g.in_world && horizon_client::native_emotes::is_playing(0), perspective) {
                    self.camera_type = if next == 1 { CameraType::ThirdPersonBack } else { CameraType::FirstPerson };
                }
            }
            let fb = [(batch.width * batch.scale) as u32, (batch.height * batch.scale) as u32];
            let scale = (fb[0] as f32 / 1280.0).min(fb[1] as f32 / 760.0).max(0.75) * state.cfg.scale;
            // The first time the HUD shows in a world it is sized to the screen (a big screen gets a bigger HUD) and
            // saved; after that only the player resizes it (a corner in the Right Shift hub; Reset layout fits again).
            state.modules.screen_fit = modules::screen_fit(batch.scale, scale);
            if !state.cfg.hud_fitted && g.in_world {
                let fit = state.modules.screen_fit;
                if state.modules.had_saved_layout() || state.modules.fit_to_screen(fit) {
                    state.cfg.hud_fitted = true;
                    state.cfg.save();
                }
            }
            // a call accepted or started while Voice Chat was off switches it on (the keep-alive, push to talk)
            if voice::take_enable_request()
                && let Some(m) = state.modules.get_mut("voice")
                && !m.state.enabled
            {
                m.set_enabled(true);
                state.modules.changed();
            }
            for m in &mut state.modules.all {
                if m.state.enabled {
                    m.behaviour.frame(&m.state, &g);
                }
            }
            state.modules.tick();
            music::configure(
                state.cfg.music_volume,
                state.cfg.music_shuffle,
                music::Repeat::from_index(state.cfg.music_repeat),
                if state.cfg.music_duck && voice::in_any_call() { 0.3 } else { 1.0 },
            );
            let discord_off = state.modules.get("discord-rpc").is_some_and(|m| !m.state.enabled);
            native_ui::tweaks::set(|t| t.discord_off = discord_off);
            let hide_server = state.modules.get("discord-rpc").is_some_and(|m| m.state.bool("hideserver"));
            voice::set_local_ign(&local);
            horizon_client::discord_presence::native_set_world_info(
                if g.in_world { self.server_address().map(str::to_owned) } else { None },
                Some("26.3".to_owned()),
                state.cfg.share_activity,
                hide_server,
            );
            let custom_pause = state.cfg.custom_pause;
            native_ui::tweaks::set(|t| t.custom_pause = custom_pause);
            extra_modules::tick(g.in_world);
            // Toggle Sprint hooks directly into mapped_key / track_toggle_screens without mutating options.txt.
            // When the module turns sprint or sneak toggle off, release any latched toggle state cleanly.
            let tw = native_ui::tweaks::get();
            let (was_sprint, was_sneak) = state.toggles_before.unwrap_or((false, false));
            if was_sprint && !tw.toggle_sprint {
                self.toggles.0[1].reset();
                let _ = self.toggles.0[1].should_restore_state_on_screen_closed(false);
                self.sync_toggle(1);
                if let Some(player) = &mut self.player {
                    player.sprinting = false;
                }
            }
            if was_sneak && !tw.toggle_sneak {
                self.toggles.0[0].reset();
                let _ = self.toggles.0[0].should_restore_state_on_screen_closed(false);
                self.sync_toggle(0);
            }
            state.toggles_before = Some((tw.toggle_sprint, tw.toggle_sneak));
            // Freelook: behind the player while it looks around, and back to first person after, but only when the view
            // is still the one Freelook chose (a camera picked with F5 meanwhile stays).
            {
                use super::perspective::CameraType;
                if tw.freelook_third && !state.freelook_switched && self.camera_type == CameraType::FirstPerson {
                    self.camera_type = CameraType::ThirdPersonBack;
                    state.freelook_switched = true;
                } else if !tw.freelook_third && state.freelook_switched {
                    if self.camera_type == CameraType::ThirdPersonBack {
                        self.camera_type = CameraType::FirstPerson;
                    }
                    state.freelook_switched = false;
                }
            }
            let mut action = menu::Action::None;
            let mut copied = None;
            let mut pause_action = pause_view::PauseAction::None;
            if let Some(warp) = relay::take_party_warp() {
                state.pending_connect = Some(warp.address);
                pause_action = pause_view::PauseAction::Leave;
            }
            if !g.hud_allowed && !open && !paused {
                state.events.clear();
                state.was_open = false;
                state.pause_was = false;
                return (action, copied, pause_action);
            }
            let c = &mut state.canvas;
            c.begin(fb[0], fb[1], scale);
            let (w, h) = (c.width(), c.height());
            // The modules that draw over the game without a box of their own (the crosshair).
            let now = native_ui::canvas::clock_ms();
            if g.hud_allowed {
                for m in &mut state.modules.all {
                    if m.state.enabled && m.state.hud.is_none() && m.behaviour.overlays(&m.state, &g) {
                        m.behaviour.overlay(&m.state, c, &g, now, false);
                    }
                }
            }
            // `HudOverlay.draw`.
            if g.hud_allowed {
                let mut rects: Vec<[f32; 4]> = Vec::new();
                for m in &mut state.modules.all {
                    if !m.state.enabled || m.state.hud.is_none() || !m.behaviour.visible(&m.state, &g) {
                        continue;
                    }
                    let size = m.measure(c, &g);
                    let Some(hud) = m.state.hud.as_ref() else { continue };
                    let (x, y) = (Hud::pos(hud.fx, w, size[0]), Hud::pos(hud.fy, h, size[1]));
                    m.paint(c, x, y, &g);
                    rects.push([x, y, size[0], size[1]]);
                }
                waypoints_module::set_hud_rects(rects);
            } else {
                waypoints_module::set_hud_rects(Vec::new());
            }
            // Message pop-ups (they never take input).
            {
                let now_ms = relay::now_ms();
                let viewing = if state.relay_open && open { relay::snapshot().viewing } else { None };
                state.toasts.take(state.cfg.notifications, viewing.as_deref(), now_ms);
                if !open {
                    let key = keys::name(state.cfg.relay_key);
                    state.toasts.draw(c, &key, now_ms);
                }
            }
            if !paused {
                state.pause_was = false;
            }
            if let (true, Some(info)) = (paused, pause_info.as_ref()) {
                let events = std::mem::take(&mut state.events);
                state.ui.begin(&events, scale);
                if !state.pause_was {
                    state.pause.opened(&mut state.ui);
                    state.pause_was = true;
                }
                pause_action = state.pause.draw(&mut state.ui, c, info);
                state.ui.tooltips(c);
                state.ui.end();
            } else if open {
                let events = std::mem::take(&mut state.events);
                state.ui.clip_in = clip;
                state.ui.begin(&events, scale);
                if !state.was_open {
                    state.menu.opened(state.ui.now);
                    state.editor.opened(state.ui.now);
                    if state.relay_open {
                        state.relay.opened(&mut state.ui, state.relay_select.take().as_deref());
                    }
                    state.was_open = true;
                }
                if state.onboarding.replaying() {
                    state.onboarding.draw(&mut state.ui, c, &mut state.cfg, &state.modules, true);
                } else if state.emote_wheel.open {
                    if state.emote_wheel.draw(&mut state.ui, c) { action = menu::Action::Close; }
                } else if state.relay_open {
                    match state.relay.draw(&mut state.ui, c, &mut state.cfg, g.in_world) {
                        relay_view::RelayAction::Close => action = menu::Action::Close,
                        relay_view::RelayAction::Join(addr) => {
                            state.pending_connect = Some(addr);
                            action = menu::Action::Close;
                            pause_action = pause_view::PauseAction::Leave;
                        }
                        relay_view::RelayAction::None => {}
                    }
                } else if state.editing {
                    action = state.editor.draw(&mut state.ui, c, &mut state.modules, &g, g.in_world);
                } else {
                    let who = Some(state.who.as_str()).filter(|n| !n.is_empty());
                    action = state.menu.draw(&mut state.ui, c, &mut state.modules, &mut state.cfg, who, g.in_world);
                }
                state.ui.tooltips(c);
                state.ui.end();
                copied = state.ui.clip_out.take();
            } else {
                state.was_open = false;
                state.events.clear();
                state.relay_open = false;
            }
            let (items, samples, effects) = (&state.items, &state.sample_items, &state.effect_names);
            c.finish_with(batch, &mut |b, d| self.native_host_draw(b, d, scale, items, samples, effects));
            state.apply(&action);
            (action, copied, pause_action)
        });
        self.native_pause_do(pause_action);
        for line in markers_module::take_chat_notices() {
            if self.ui.chat.shows(horizon_client::chat::ChatSource::Client) {
                self.ui.chat.add(
                    &self.gui.atlas,
                    horizon_client::text::Text::literal(line),
                    Some(horizon_client::chat::SYSTEM_INDICATOR),
                    horizon_client::chat::ChatSource::Client,
                    self.ticks,
                    self.screen == Screen::Chat,
                );
            }
        }
        if let Some(text) = copied {
            self.clipboard.set(&text);
        }
        if action == menu::Action::Close {
            self.native_mod_screen_close(MOD_ID);
        } else if self.native_mod_screen().is_none()
            && self.screen == Screen::Playing
            && self.title.is_none()
            && let Some((pos, dim)) = waypoints_module::take_open_create()
            && self.native_mod_screen_open(MOD_ID)
        {
            let who = self.options.player_name();
            let now = native_ui::canvas::clock_ms();
            with_state(|s| {
                s.events.clear();
                s.was_open = false;
                s.editing = false;
                s.relay_open = false;
                s.emote_wheel.open = false;
                s.who = who;
                s.menu.open_waypoint_create(pos, &dim, now);
            });
        }
    }

    /// Every window event, before the game handles it. True when the Native
    /// UI took it (the game then never sees it).
    pub(super) fn native_window_event(&mut self, event: &WindowEvent) -> bool {
        self.native_track_input(event);
        // The game's connection/loading screen (and any prompt over it) owns
        // input. Do not feed a hidden Native menu; releases and Cancel still
        // reach the normal game handler.
        if self.remote_screen_up() {
            return false;
        }
        if let WindowEvent::KeyboardInput { event:key, .. }=event
            && let PhysicalKey::Code(code)=key.physical_key {
            let glfw=keys::glfw(code);
            let wheel_key = with_state(|s| emotes_module::wheel_key(&s.modules));
            let m = self.modifiers;
            let modifiers = if m.shift_key() { 1 } else { 0 } | if m.control_key() { 2 } else { 0 }
                | if m.alt_key() { 4 } else { 0 } | if m.super_key() { 8 } else { 0 };
            // With F3 held the key belongs to one of the game's debug combos (F3 + B hitboxes, F3 + G chunk borders).
            let debug_combo = with_state(|s| s.held.contains(&292));
            let allowed = self.focused && self.screen == Screen::Playing && self.title.is_none() && self.native_mod_screen().is_none()
                && !debug_combo;
            if with_state(|s|s.emote_wheel.open) {
                let consumed=with_state(|s|s.emote_wheel.key(glfw==Some(wheel_key),glfw==Some(256),key.state==ElementState::Pressed,key.repeat)
                    || glfw.is_some_and(|key_code|s.emote_wheel.navigate(key_code,key.state==ElementState::Pressed,key.repeat)));
                if consumed {if !with_state(|s|s.emote_wheel.open){self.native_mod_screen_close(MOD_ID);}return true;}
            } else if let Some(glfw) = glfw
                && let Some(input) = with_state(|s| emotes_module::input(&s.modules, &s.cfg, glfw, modifiers, key.state == ElementState::Pressed, key.repeat, allowed)) {
                match input {
                    emotes_module::Input::Wheel => {
                        if self.native_mod_screen_open(MOD_ID) {
                            with_state(|s|{s.emote_wheel.open=true;s.emote_wheel.selected=None;s.events.clear();s.was_open=false;});
                            return true;
                        }
                    }
                    emotes_module::Input::Slot { index, play } => {
                        if play {
                            let pages = horizon_client::native_emotes::snapshot()["usablePages"].as_u64().unwrap_or(1).max(1) as usize;
                            let page = with_state(|s| s.emote_wheel.page.min(pages - 1));
                            horizon_client::native_emotes::play(page, index);
                        }
                        return true;
                    }
                }
            }
        }
        if self.native_mod_screen() == Some(MOD_ID) {
            return self.native_menu_event(event);
        }
        if self.native_pause_active() {
            return self.native_pause_event(event);
        }
        // The menu key opens the menu from the world.
        if let WindowEvent::KeyboardInput { event: key, .. } = event
            && key.state == ElementState::Pressed
            && !key.repeat
            && let PhysicalKey::Code(code) = key.physical_key
            && self.screen == Screen::Playing
            && self.title.is_none()
            && keys::glfw(code) == Some(with_state(|s| s.cfg.menu_key))
            && self.native_mod_screen_open(MOD_ID)
        {
            // The key opens the HUD editor with the hub in the middle.
            let who = self.options.player_name();
            with_state(|s| {
                s.events.clear();
                s.was_open = false;
                s.editing = true;
                s.relay_open = false;
                s.who = who;
            });
            return true;
        }
        // The Music page's play / next / previous keys, while playing.
        if let WindowEvent::KeyboardInput { event: key, .. } = event
            && key.state == ElementState::Pressed
            && !key.repeat
            && let PhysicalKey::Code(code) = key.physical_key
            && self.screen == Screen::Playing
            && let Some(glfw) = keys::glfw(code)
            && with_state(|s| music_key(&s.cfg, glfw))
        {
            return true;
        }
        // Calls from the world: V answers, N declines (or cancels the call you are making); Voice Chat's mute and
        // deafen keys.
        if let WindowEvent::KeyboardInput { event: key, .. } = event
            && key.state == ElementState::Pressed
            && !key.repeat
            && let PhysicalKey::Code(code) = key.physical_key
            && self.screen == Screen::Playing
            && self.title.is_none()
            && let Some(glfw) = keys::glfw(code)
            && voice_key(glfw)
        {
            return true;
        }
        // The Relay key opens the chat from the world.
        if let WindowEvent::KeyboardInput { event: key, .. } = event
            && key.state == ElementState::Pressed
            && !key.repeat
            && let PhysicalKey::Code(code) = key.physical_key
            && self.screen == Screen::Playing
            && self.title.is_none()
            && keys::glfw(code) == Some(with_state(|s| s.cfg.relay_key))
            && self.native_mod_screen_open(MOD_ID)
        {
            let latest = with_state(|s| s.toasts.latest_key());
            with_state(|s| {
                s.events.clear();
                s.was_open = false;
                s.relay_open = true;
                s.relay_select = latest;
            });
            return true;
        }
        // Marker & clear-markers keyboard keys (state.held already tracks press/release).
        if let WindowEvent::KeyboardInput { event: key, .. } = event
            && let PhysicalKey::Code(code) = key.physical_key
            && self.screen == Screen::Playing
            && self.title.is_none()
            && let Some(glfw) = keys::glfw(code)
            && with_state(|s| {
                let (mk, ck) = markers_module::keybinds(&s.modules);
                (mk >= 0 && glfw == mk) || (ck >= 0 && glfw == ck)
            })
        {
            return true;
        }
        // The wheel turns a module (Zoom) before it turns the hotbar.
        if let WindowEvent::MouseWheel { delta, .. } = event
            && self.screen == Screen::Playing
        {
            let dy = match delta {
                MouseScrollDelta::LineDelta(_, y) => f64::from(*y),
                MouseScrollDelta::PixelDelta(p) => p.y / 40.0,
            };
            if with_state(|s| s.modules.on_scroll(&s.held, dy)) {
                return true;
            }
        }
        if let WindowEvent::MouseInput {
            state: ElementState::Pressed,
            button,
            ..
        } = event
            && self.screen == Screen::Playing
        {
            let side = match button {
                MouseButton::Left => Some(0),
                MouseButton::Right => Some(1),
                _ => None,
            };
            if let Some(side) = side {
                with_state(|state| state.clicks[side].push_back(Instant::now()));
            }
        }
        false
    }
}

impl Game<'_> {
    /// `McBridge.vitals`: the player's health, effects and items for the status modules.
    fn native_vitals(&mut self, items: &mut Vec<ItemStack>, effect_names: &mut HashMap<u64, String>) -> module::Vitals {
        let mut v = module::Vitals::default();
        if let Some(p) = &mut self.player {
            v.health = p.health.health() as f32;
            v.max_health = p.attribute("minecraft:max_health").unwrap_or(20.0) as f32;
            v.absorption = p.health.absorption() as f32;
            v.armor_value = p
                .attribute("minecraft:armor")
                .or_else(|_| p.attribute("armor"))
                .unwrap_or(0.0) as i32;
            v.food = p.health.food.food as i32;
            v.saturation = p.health.food.saturation as f32;
        }
        for e in &self.potions.effects.list {
            let id = e.id.trim_start_matches("minecraft:").to_owned();
            effect_names.insert(status_modules::effect_key(&id), id.clone());
            v.effects.push(module::EffectView {
                id,
                amp: e.amplifier,
                ticks: e.duration.max(0),
                ambient: e.ambient,
                infinite: e.duration == -1,
            });
        }
        for (i, stack) in self.armor.iter().enumerate() {
            v.armor[i] = stack.as_ref().map(|s| self.native_stack(s, items));
        }
        for (i, stack) in self.inventory.iter().enumerate().take(36) {
            v.inv[i] = stack.as_ref().map(|s| self.native_stack(s, items));
        }
        v.selected = self.selected;
        v.hand = self.inventory.get(self.selected).and_then(Option::as_ref).map(|s| self.native_stack(s, items));
        v.offhand = self.offhand.as_ref().map(|s| self.native_stack(s, items));
        v
    }

    fn native_stack(&self, stack: &ItemStack, items: &mut Vec<ItemStack>) -> module::StackView {
        let full = full_id(&stack.item);
        let max = self
            .items()
            .get(full.as_str())
            .or_else(|| self.items().get(&stack.item))
            .map_or(0, |i| i.max_damage);
        let mut s = stack.clone();
        if !stack.item.contains(':') {
            s.item = std::sync::Arc::from(full.as_str());
        }
        items.push(s);
        module::StackView {
            id: stack.item.trim_start_matches("minecraft:").to_owned(),
            count: stack.count,
            damage: stack.damage,
            max,
            key: (items.len() - 1) as u64,
        }
    }

    /// The distance to the entity under the crosshair (`McBridge.reach`).
    /// The world as a key for things kept per world (`WorldKey`): "server:<address>" or "world:<save name>".
    fn native_world(&self) -> Option<(String, String)> {
        if let Some(i) = self.integrated.as_ref() {
            return Some((format!("world:{}", i.world_name), i.world_name.clone()));
        }
        let address = self.server_address()?;
        let mut key = address.trim().to_ascii_lowercase();
        if let Some(bare) = key.strip_suffix(":25565") {
            key = bare.to_owned();
        }
        Some((format!("server:{}", key.trim_end_matches('.')), address.to_owned()))
    }

    /// Entity-first, then block raycast up to `markers_module::RANGE` blocks for the Markers mod.
    fn native_marker_target(&self) -> Option<module::MarkerTarget> {
        let (eye, dir) = self.aim()?;
        let block_hit = self.clip_ray(eye, dir, markers_module::RANGE);
        let max_dist = block_hit.as_ref().map_or(markers_module::RANGE, |hit| {
            let cx = f64::from(hit.pos[0]) + 0.5 - eye[0];
            let cy = f64::from(hit.pos[1]) + 0.5 - eye[1];
            let cz = f64::from(hit.pos[2]) + 0.5 - eye[2];
            (cx * cx + cy * cy + cz * cz).sqrt().min(markers_module::RANGE)
        });
        // Check targeted mobs & remote players first (closer than any hit block).
        let mut best_mob: Option<(usize, f64)> = None;
        for (i, m) in self.mobs.iter().enumerate() {
            if m.removed || Some(m.id) == self.riding || Some(m.id) == self.remote_camera_id() {
                continue;
            }
            let bb = m.bounds();
            let lo = bb.min_position();
            let hi = bb.max_position();
            if let Some(t) = ray_aabb(eye, dir, max_dist, [lo.x, lo.y, lo.z], [hi.x, hi.y, hi.z])
                && best_mob.is_none_or(|b| t < b.1)
            {
                best_mob = Some((i, t));
            }
        }
        if let Some((idx, _)) = best_mob {
            let m = &self.mobs[idx];
            let bb = m.bounds();
            let h = (bb.max_position().y - bb.min_position().y).max(0.6);
            let (name, icon) = if let Some((_, pname)) = self.remote_player_names().into_iter().find(|(rid, _)| *rid == m.id) {
                (pname, "player_head".to_owned())
            } else {
                let bare = m.kind.id.trim_start_matches("minecraft:");
                (title_case_id(bare), String::new())
            };
            return Some(module::MarkerTarget {
                pos: [m.position.x, m.position.y + h, m.position.z],
                kind: "entity".to_owned(),
                name,
                icon,
            });
        }
        if let Some(hit) = block_hit {
            let raw = self.res.facts().get(self.world.block(hit.pos[0], hit.pos[1], hit.pos[2])).name.clone();
            let bare = raw.trim_start_matches("minecraft:");
            return Some(module::MarkerTarget {
                pos: [f64::from(hit.pos[0]) + 0.5, f64::from(hit.pos[1]) + 1.0, f64::from(hit.pos[2]) + 0.5],
                kind: "block".to_owned(),
                name: title_case_id(bare),
                icon: bare.to_owned(),
            });
        }
        None
    }

    fn native_reach(&self) -> Option<f64> {
        [
            self.painting_hit().map(|h| h.1),
            self.frame_hit().map(|h| h.1),
            self.armor_stand_hit().map(|h| h.1),
            self.cushion_hit().map(|h| h.1),
            self.boat_hit().map(|h| h.1),
            self.cart_hit().map(|h| h.1),
            self.interaction_hit().map(|h| h.1),
            self.dragon_hit().map(|h| f64::from(h.1)),
            self.mob_hit().map(|h| h.1),
            self.redirectable_hit().map(|h| h.1),
        ]
        .into_iter()
        .flatten()
        .filter(|d| self.before_block(*d))
        .reduce(f64::min)
    }

    /// The items on cooldown and how much of it is left (`McBridge.cooldowns`).
    fn native_cooldowns(&self) -> Vec<(String, f32)> {
        let partial = self.clock.fraction() as f32;
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for stack in self.inventory.iter().flatten().chain(self.offhand.iter()) {
            let info = self.items().get(&stack.item);
            let group = horizon_client::cooldowns::group(stack, info.and_then(|i| i.use_cooldown.as_ref()));
            if seen.insert(group.clone()) {
                let left = self.cooldowns.percent(&group, partial);
                if left > 0.0 && out.len() < 8 {
                    out.push((stack.item.trim_start_matches("minecraft:").to_owned(), left));
                }
            }
        }
        out
    }

    /// The game draws what the canvas asked it to (`Canvas::host`): an item icon or an effect icon,
    /// at the canvas's place and size.
    fn native_host_draw(
        &self,
        batch: &mut HudBatch,
        d: &native_ui::canvas::HostDraw,
        canvas_scale: f32,
        items: &[ItemStack],
        samples: &HashMap<u64, ItemStack>,
        effects: &HashMap<u64, String>,
    ) {
        // Canvas units are logical pixels; the batch is in GUI units.
        let k = canvas_scale / batch.scale;
        let (gx, gy, size) = (d.x * k, d.y * k, d.size * k);
        match d.kind & 0xFF {
            module::HOST_SLOT => {
                let stack = if d.key >= module::SAMPLE_KEY { samples.get(&d.key) } else { items.get(d.key as usize) };
                let Some(stack) = stack else { return };
                let start = batch.vertices.len();
                self.draw_item_model(batch, stack, gx, gy);
                // GuiGraphicsExtractor.itemDecorations: the count in the game's font and the damage bar.
                let mut shown = stack.clone();
                if d.kind & module::SLOT_COUNT == 0 {
                    shown.count = 1;
                }
                if d.kind & module::SLOT_BAR == 0 {
                    shown.damage = 0;
                }
                self.draw_item_decorations(batch, &shown, gx, gy, None);
                batch.scale_since(start, gx, gy, size / 16.0, size / 16.0);
            }
            module::HOST_ITEM => {
                let stack = if d.key >= module::SAMPLE_KEY { samples.get(&d.key) } else { items.get(d.key as usize) };
                let Some(stack) = stack else { return };
                let start = batch.vertices.len();
                self.draw_item_model(batch, stack, gx, gy);
                batch.scale_since(start, gx, gy, size / 16.0, size / 16.0);
            }
            module::HOST_ITEM_ID => {
                let Some(id) = module::item_for_key(d.key) else { return };
                let stack = ItemStack { item: std::sync::Arc::from(full_id(&id).as_str()), count: 1, damage: 0, extra: None };
                let start = batch.vertices.len();
                self.draw_item_model(batch, &stack, gx, gy);
                batch.scale_since(start, gx, gy, size / 16.0, size / 16.0);
            }
            module::HOST_EFFECT => {
                let Some(id) = effects.get(&d.key) else { return };
                let draws = [super::hud_layout::GuiDraw::Sprite {
                    sprite: std::borrow::Cow::Owned(horizon_client_core::potions::sprite(id)),
                    x: gx.round() as i32,
                    y: gy.round() as i32,
                    w: size.round() as i32,
                    h: size.round() as i32,
                    region: None,
                    color: super::hud_layout::WHITE,
                    blend: super::hud_layout::Blend::Textured,
                }];
                super::hud_layout::paint(batch, &self.gui.atlas, &draws);
            }
            _ => {}
        }
    }
}

/// The made-up stacks of previews, by key (`Vitals::sample` hands out the keys).
fn sample_stacks() -> HashMap<u64, ItemStack> {
    let v = module::Vitals::sample();
    let mut out = HashMap::new();
    let all = v.armor.iter().chain(v.inv.iter()).chain([&v.hand, &v.offhand]).flatten();
    for s in all {
        out.insert(
            s.key,
            ItemStack {
                item: std::sync::Arc::from(full_id(&s.id).as_str()),
                count: s.count,
                damage: s.damage,
                extra: None,
            },
        );
    }
    out
}

/// Max durability of each preview stack by key, for title-screen previews.
fn sample_max_damage() -> HashMap<u64, u32> {
    let v = module::Vitals::sample();
    v.armor
        .iter()
        .chain(v.inv.iter())
        .chain([&v.hand, &v.offhand])
        .flatten()
        .map(|s| (s.key, s.max))
        .collect()
}

/// The effect ids of previews, by key.
fn sample_effect_names() -> HashMap<u64, String> {
    module::Vitals::sample()
        .effects
        .into_iter()
        .map(|e| (status_modules::effect_key(&e.id), e.id))
        .collect()
}

impl Game<'_> {
    /// Keeps the held keys and mouse buttons (GLFW codes) the modules read.
    fn native_track_input(&mut self, event: &WindowEvent) {
        match event {
            WindowEvent::KeyboardInput { event: key, .. } => {
                if let PhysicalKey::Code(code) = key.physical_key
                    && let Some(g) = keys::glfw(code)
                {
                    let down = key.state == ElementState::Pressed;
                    with_state(|s| {
                        if down {
                            s.held.insert(g);
                            s.tapped.insert(g);
                        } else {
                            s.held.remove(&g);
                        }
                    });
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let code = match button {
                    MouseButton::Left => 0,
                    MouseButton::Right => 1,
                    MouseButton::Middle => 2,
                    MouseButton::Back => 3,
                    MouseButton::Forward => 4,
                    MouseButton::Other(n) => i32::from(*n) + 2,
                };
                let down = *state == ElementState::Pressed;
                with_state(|s| {
                    if down {
                        s.held.insert(code);
                        s.tapped.insert(code);
                    } else {
                        s.held.remove(&code);
                    }
                });
            }
            WindowEvent::Focused(false) => with_state(|s| {
                s.held.clear();
                s.tapped.clear();
            }),
            _ => {}
        }
    }
}

impl State {
    /// What a view asked for: switch between the editor and the menu, jump to a tab or a module.
    fn apply(&mut self, action: &menu::Action) {
        let now = self.ui.now;
        match action {
            menu::Action::EditHud => {
                self.editing = true;
                self.editor.opened(now);
            }
            menu::Action::OpenMenu(tab) => {
                self.editing = false;
                self.menu.opened(now);
                self.menu.open_tab(*tab, now);
            }
            menu::Action::OpenMod(id) => {
                self.editing = false;
                self.menu.opened(now);
                self.menu.open_mod(id, now);
            }
            menu::Action::OpenRelay => {
                self.relay_open = true;
                self.relay.opened(&mut self.ui, None);
            }
            menu::Action::OpenOnboarding => self.onboarding.restart(),
            menu::Action::Close | menu::Action::None => {}
        }
    }

    /// A paste shortcut is waiting in the input queue.
    fn wants_paste(&self) -> bool {
        self.ui.wants_paste(&self.events)
    }

}

impl Game<'_> {
    /// Window events while the Native menu is open: the menu takes the mouse and
    /// the keyboard. True when it took the event.
    fn native_menu_event(&mut self, event: &WindowEvent) -> bool {
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                with_state(|s| s.events.push(Event::Move { x: position.x, y: position.y }));
                true
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let button = match button {
                    MouseButton::Left => 0,
                    MouseButton::Right => 1,
                    _ => return true,
                };
                let pressed = *state == ElementState::Pressed;
                with_state(|s| s.events.push(Event::Button { button, pressed }));
                true
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let y = match delta {
                    MouseScrollDelta::LineDelta(_, y) => f64::from(*y),
                    MouseScrollDelta::PixelDelta(p) => p.y / 40.0,
                };
                with_state(|s| s.events.push(Event::Scroll { y }));
                true
            }
            WindowEvent::KeyboardInput { event: key, .. } => {
                let PhysicalKey::Code(code) = key.physical_key else {
                    return true;
                };
                let Some(glfw) = keys::glfw(code) else {
                    return true;
                };
                let pressed = key.state == ElementState::Pressed;
                let m = self.modifiers;
                let mods = if m.shift_key() { ui::MOD_SHIFT } else { 0 }
                    | if m.control_key() { ui::MOD_CONTROL } else { 0 }
                    | if m.alt_key() { ui::MOD_ALT } else { 0 }
                    | if m.super_key() { ui::MOD_SUPER } else { 0 };
                let close = with_state(|s| {
                    if s.onboarding.replaying() {
                        if !key.repeat {
                            s.events.push(Event::Key { code: glfw, mods, pressed });
                        }
                        return false;
                    }
                    let State { ui, menu, editor, editing, cfg, events, relay, relay_open, .. } = s;
                    if pressed && glfw == ui::KEY_ESCAPE {
                        return !if *relay_open {
                            relay.escape(ui)
                        } else if *editing {
                            editor.escape(ui)
                        } else {
                            menu.escape(ui)
                        };
                    }
                    // The Relay key closes the chat again, unless something is being typed.
                    if *relay_open && pressed && !key.repeat && glfw == cfg.relay_key && ui.focus.is_none() {
                        return true;
                    }
                    // The menu key closes it, unless a field or a keybind is waiting for the key.
                    let listening = if *editing { false } else { menu.widgets.listening.is_some() };
                    if pressed && !key.repeat && glfw == cfg.menu_key && ui.focus.is_none() && !listening && !*relay_open {
                        return true;
                    }
                    events.push(Event::Key { code: glfw, mods, pressed });
                    if pressed && mods & (ui::MOD_CONTROL | ui::MOD_SUPER) == 0 {
                        if let Some(text) = &key.text {
                            events.extend(text.chars().map(Event::Char));
                        }
                    }
                    false
                });
                if close {
                    self.native_mod_screen_close(MOD_ID);
                }
                true
            }
            _ => false,
        }
    }
}

impl Game<'_> {
    /// The pause menu is up and Native draws it (Custom pause menu).
    fn native_pause_active(&self) -> bool {
        !self.remote_screen_up() && self.screen == Screen::Paused && self.pause_menu && with_state(|s| s.cfg.custom_pause)
    }

    fn native_pause_info(&self) -> pause_view::PauseInfo {
        pause_view::PauseInfo {
            single: !self.external_server(),
            unread: relay::unread_total(),
            player: self.options.player_name(),
        }
    }

    /// What a click on the pause menu asked for: the game's own button of the same name, or Native's screens.
    fn native_pause_do(&mut self, action: pause_view::PauseAction) {
        use pause_view::PauseAction as P;
        let id = match action {
            P::None => return,
            P::Resume => 0,
            P::Advancements => 4,
            P::Stats => 3,
            P::Options => 1,
            P::WorldOptions => 9,
            P::Leave => 2,
            P::Relay | P::Menu | P::Cosmetics | P::Screenshots | P::Settings => {
                // The pause menu gives way to the Native screen (closing it returns to the game).
                self.pause_focus = None;
                self.screen = Screen::Playing;
                if self.native_mod_screen_open(MOD_ID) {
                    let who = self.options.player_name();
                    with_state(|s| {
                        s.events.clear();
                        s.was_open = true;
                        s.who = who;
                        match action {
                            P::Relay => {
                                s.relay_select = None;
                                s.apply(&menu::Action::OpenRelay);
                            }
                            _ => {
                                s.relay_open = false;
                                let tab = match action {
                                    P::Cosmetics => menu::TAB_LOCKER,
                                    P::Screenshots => menu::TAB_SHOTS,
                                    P::Settings => menu::TAB_SETTINGS,
                                    _ => menu::TAB_MODS,
                                };
                                s.apply(&menu::Action::OpenMenu(tab));
                            }
                        }
                    });
                } else {
                    self.screen = Screen::Paused;
                }
                return;
            }
        };
        let _ = self.execute_pause_action(id);
    }

    /// Window events while Native's pause menu is up: it takes the mouse; the keys stay the game's (Esc resumes).
    fn native_pause_event(&mut self, event: &WindowEvent) -> bool {
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                with_state(|s| s.events.push(Event::Move { x: position.x, y: position.y }));
                true
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let button = match button {
                    MouseButton::Left => 0,
                    MouseButton::Right => 1,
                    _ => return true,
                };
                let pressed = *state == ElementState::Pressed;
                with_state(|s| s.events.push(Event::Button { button, pressed }));
                true
            }
            WindowEvent::MouseWheel { .. } => true,
            WindowEvent::KeyboardInput { event: key, .. } => {
                !matches!(key.physical_key, PhysicalKey::Code(winit::keyboard::KeyCode::Escape))
            }
            _ => false,
        }
    }
}

// ── the Native title screen ──────────────────────────────────────────────

/// The title's own page (not a world list or the options) is the Native one, when it is switched on.
pub(super) fn native_title_active(title: &horizon_client::title::Title) -> bool {
    use horizon_client::title::Mode;
    with_state(|s| {
        if !matches!(title.mode, Mode::Create { .. }) {
            s.world_create.closed(matches!(title.mode, Mode::Main | Mode::Select { .. } | Mode::Realms(_)));
        }
        match &title.mode {
        Mode::Create { .. } => {
            s.title_main = false;
            !s.world_create.classic
        }
        Mode::Main => {
            s.servers_classic = false;
            s.servers.closed();
            s.title_main = s.cfg.custom_title || s.onboarding.visible(&s.cfg) || s.title_overlay != 0;
            s.title_main
        }
        Mode::Onboarding(_) => {
            s.title_main = s.onboarding.visible(&s.cfg)
                || matches!(s.title_pending, Some(title_view::TitleAct::FinishOnboarding));
            s.title_main
        }
        // The server list and its Add, Edit, Direct Connection and Delete screens (Native dialogs answer those).
        Mode::Multiplayer(
            horizon_client::multiplayer::Screen::List { .. }
            | horizon_client::multiplayer::Screen::Edit { .. }
            | horizon_client::multiplayer::Screen::Direct { .. }
            | horizon_client::multiplayer::Screen::ConfirmDelete { .. },
        ) => {
            s.title_main = false;
            s.cfg.custom_servers && !s.servers_classic
        }
        _ => false,
        }
    })
}

// ── the game's own textures (block textures for the title world), resource packs included ──

static RESOURCES: std::sync::Mutex<Option<horizon_assets::resource_source::ResourceSource>> = std::sync::Mutex::new(None);
static RESOURCES_GENERATION: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Begin with the startup menu's resource directory while the full pack is still loading.
pub(super) fn preload_title_world(root: &std::path::Path) {
    net::start(game_dir());
    horizon_client::native_skins::set_asset_reader(net::texture_bytes);
    drop(horizon_client::native_skins::directory());
    let cfg = UiConfig::load(game_dir().as_deref());
    native_ui::theme::set_palette(Some(
        cfg.game_theme
            .as_ref()
            .map_or_else(|| game_theme::Preference::default().palette(), game_theme::Preference::palette),
    ));
    {
        let mut source = RESOURCES.lock().unwrap_or_else(|e| e.into_inner());
        if source.is_none() {
            *source = Some(horizon_assets::resource_source::ResourceSource::directory(root.to_owned()));
            RESOURCES_GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }
    if let Some(who) = horizon_client::auth::current()
        .map(|a| a.name.clone())
        .or_else(|| net::account().and_then(|a| a.name))
    {
        avatars::warm_own(&who);
        preview3d::warm(&who);
    }
    if !cfg.custom_title || cfg.title_style == "simple" {
        return;
    }
    title_world::prepare();
}

/// The game hands its resources over whenever it (re)loads them (`load_clouds`).
pub(super) fn set_resources(root: horizon_assets::resource_source::ResourceSource) {
    let mut source = RESOURCES.lock().unwrap_or_else(|e| e.into_inner());
    *source = Some(root);
    RESOURCES_GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

fn resources_generation() -> usize {
    RESOURCES_GENERATION.load(std::sync::atomic::Ordering::Relaxed)
}

fn title_resources() -> (usize, Option<horizon_assets::resource_source::ResourceSource>) {
    let source = RESOURCES.lock().unwrap_or_else(|e| e.into_inner());
    (resources_generation(), source.clone())
}

/// Read a tile from the pack snapshot for the current picture.
fn game_texture(root: &horizon_assets::resource_source::ResourceSource, name: &str) -> Option<std::sync::Arc<native_ui::Image>> {
    let bytes = root.read(&format!("assets/minecraft/textures/{name}.png")).ok()?;
    native_ui::Image::decode(&bytes)
}

/// Draws the backdrop before the Native title controls.
pub(super) fn native_title_background(batch: &mut HudBatch) {
    with_state(|state| {
        let fb = [(batch.width * batch.scale) as u32, (batch.height * batch.scale) as u32];
        let scale = native_ui::brand::title_scale(fb) * state.cfg.scale;
        let c = &mut state.canvas;
        c.begin(fb[0], fb[1], scale);
        if !state.title_main {
            c.fill(0.0, 0.0, c.width(), c.height(), native_ui::theme::page());
        } else if !state.onboarding.visible(&state.cfg) {
            state.title.background(c, true, state.cfg.title_style == "simple");
        }
        c.finish(batch);
    });
}

/// Draws the Native foreground after the background pass.
pub(super) fn native_title_frame(
    batch: &mut HudBatch,
    title: &horizon_client::title::Title,
    player: &str,
    atlas: &horizon_client::hud::HudAtlas,
    item_renderer: Option<&horizon_client::item_render::ItemRenderer>,
    clipboard: &mut dyn horizon_client::clipboard::Clipboard,
) {
    let allows_multiplayer = title.allows_multiplayer;
    let servers = servers_view::info(title);
    let dialog = servers_dialogs::dialog_info(title);
    // Button actions fire on release. Read only on a paste shortcut or a
    // dialog click, never continuously while a title screen is open.
    let wants_clip = with_state(|s| s.wants_paste() || (dialog.is_some() && s.events.iter().any(|e|
        matches!(e, Event::Button { button: 0, pressed: false }))));
    let clip = if wants_clip { clipboard.get() } else { String::new() };
    let copied = with_state(|state| {
        state.theme_sync.tick(&mut state.cfg);
        voice::set_local_ign(player);
        horizon_client::discord_presence::native_set_world_info(
            None,
            Some("26.3".to_owned()),
            state.cfg.share_activity,
            false,
        );
        // Keep Relay voice calls alive and incoming-call rings active on the title screen!
        if voice::take_enable_request()
            && let Some(m) = state.modules.get_mut("voice")
            && !m.state.enabled
        {
            m.set_enabled(true);
            state.modules.changed();
        }
        {
            let keys_now: Vec<i32> = state.held.union(&state.tapped).copied().collect();
            let mut tg = module::GameView::sample();
            tg.sample = false;
            tg.in_world = false;
            tg.playing = false;
            tg.keys_down = keys_now;
            if let Some(m) = state.modules.get_mut("voice") {
                if m.state.enabled {
                    m.behaviour.frame(&m.state, &tg);
                }
            }
        }
        if let Some(warp) = relay::take_party_warp() {
            state.pending_connect = Some(warp.address);
        }
        if let Some(addr) = state.pending_connect.take() {
            state.title_overlay = 0;
            state.title_pending = Some(title_view::TitleAct::Join(addr));
        }
        let fb = [(batch.width * batch.scale) as u32, (batch.height * batch.scale) as u32];
        let scale = native_ui::brand::title_scale(fb) * state.cfg.scale;
        let c = &mut state.canvas;
        c.begin(fb[0], fb[1], scale);
        let events = std::mem::take(&mut state.events);
        state.ui.clip_in = clip;
        state.ui.begin(&events, scale);
        state.modules.tick();
        if !state.title_was {
            state.title_was = true;
            state.title_overlay = 0;
        }
        let mut deferred = None;
        horizon_client::native_skins::set_local_player(Some(player));
        super::native_cosmetics::preload_own(player);
        let info = title_view::TitleInfo {
            allows_multiplayer,
            game_dir: game_dir(),
            player: player.to_owned(),
            saves: Some(title.saves.clone()),
            simple_style: state.cfg.title_style == "simple",
        };
        let overlay = if matches!(title.mode, horizon_client::title::Mode::Create { .. }) { 6 } else if dialog.is_some() { 5 } else if servers.is_some() { 4 } else { state.title_overlay };
        if dialog.is_none() {
            state.servers_dialog.closed();
        }
        let first = matches!(title.mode, horizon_client::title::Mode::Onboarding(_));
        let main = first || matches!(title.mode, horizon_client::title::Mode::Main);
        let setup = main && state.onboarding.visible(&state.cfg);
        let reveal = main.then(|| startup_progress(&mut state.startup_reveal, state.ui.now)).flatten();
        if setup {
            state.ui.interactive = reveal.is_none();
            let welcome = state.onboarding.welcoming();
            state.onboarding.draw(&mut state.ui, c, &mut state.cfg, &state.modules, reveal.is_none());
            if first && !state.onboarding.visible(&state.cfg) {
                state.title_pending = Some(title_view::TitleAct::FinishOnboarding);
            } else if first && welcome && onboarding::Onboarding::accessibility_shortcut(&mut state.ui, c) {
                state.title_pending = Some(title_view::TitleAct::Accessibility);
            }
        } else {
            state.ui.interactive = reveal.is_none();
            match overlay {
            6 => {
                if let Some((submit, draft)) = state.world_create.draw(&mut state.ui, c, &title.mode) {
                    state.title_pending = Some(title_view::TitleAct::CreateWorld(submit, draft));
                }
            }
            5 => {
                if let Some(list) = state.servers_last.as_ref() {
                    state.servers.draw_behind(&mut state.ui, c, list);
                }
                if let Some(info) = dialog.as_ref()
                    && let Some(act) = state.servers_dialog.draw(&mut state.ui, c, info)
                {
                    state.title_pending = Some(act);
                }
            }
            4 => {
                state.servers_last = servers.clone();
                let escape = state.ui.keys.iter().any(|(k, _)| *k == ui::KEY_ESCAPE);
                let mut act = servers.as_ref().and_then(|list| state.servers.draw(&mut state.ui, c, list));
                if escape && act.is_none() {
                    act = state.servers.escape(&mut state.ui);
                }
                if act.is_some() {
                    state.title_pending = act;
                }
            }
            1 => {
                let who = Some(player).filter(|n| !n.is_empty());
                let action = state.menu.draw(&mut state.ui, c, &mut state.modules, &mut state.cfg, who, false);
                match action {
                    menu::Action::Close => state.title_overlay = 0,
                    menu::Action::OpenRelay => {
                        state.title_overlay = 2;
                        state.relay.opened(&mut state.ui, None);
                    }
                    menu::Action::EditHud => {
                        state.title_overlay = 3;
                        state.editor.opened(state.ui.now);
                    }
                    other => deferred = Some(other),
                }
            }
            2 => match state.relay.draw(&mut state.ui, c, &mut state.cfg, false) {
                relay_view::RelayAction::Close => state.title_overlay = 0,
                relay_view::RelayAction::Join(addr) => {
                    state.title_overlay = 0;
                    state.title_pending = Some(title_view::TitleAct::Join(addr));
                }
                relay_view::RelayAction::None => {}
            },
            3 => {
                let g = module::GameView::sample();
                match state.editor.draw(&mut state.ui, c, &mut state.modules, &g, false) {
                    menu::Action::Close => state.title_overlay = 0,
                    menu::Action::OpenRelay => {
                        state.title_overlay = 2;
                        state.relay.opened(&mut state.ui, None);
                    }
                    menu::Action::OpenMenu(tab) => {
                        state.title_overlay = 1;
                        state.menu.opened(state.ui.now);
                        state.menu.open_tab(tab, state.ui.now);
                    }
                    menu::Action::OpenMod(id) => {
                        state.title_overlay = 1;
                        state.menu.opened(state.ui.now);
                        state.menu.open_mod(&id, state.ui.now);
                    }
                    _ => {}
                }
            }
            _ => match state.title.draw(&mut state.ui, c, &info, reveal.is_none()) {
                Some(title_view::TitleAct::NativeMods) => {
                    state.title_overlay = 1;
                    state.editing = false;
                    state.who = player.to_owned();
                    state.menu.opened(state.ui.now);
                }
                Some(title_view::TitleAct::MenuTab(tab)) => {
                    state.title_overlay = 1;
                    state.who = player.to_owned();
                    deferred = Some(menu::Action::OpenMenu(tab));
                }
                Some(title_view::TitleAct::ReplayGuide) => state.onboarding.restart(),
                Some(title_view::TitleAct::Relay) => {
                    state.title_overlay = 2;
                    state.relay.opened(&mut state.ui, None);
                }
                Some(title_view::TitleAct::Classic) => {
                    state.cfg.custom_title = false;
                    state.cfg.save();
                }
                Some(title_view::TitleAct::SetStyle(style)) => {
                    state.cfg.title_style = if style == "simple" { "simple".to_owned() } else { "modern".to_owned() };
                    state.cfg.save();
                }
                Some(other) => state.title_pending = Some(other),
                None => {}
            },
            }
        }
        if let Some(progress) = reveal {
            let target = if setup {
                Some(onboarding::Onboarding::welcome_mark(c))
            } else if !info.simple_style && overlay == 0 {
                Some(title_view::brand_mark(c))
            } else {
                None
            };
            paint_startup_reveal(c, progress, target);
        }
        {
            let now_ms = relay::now_ms();
            let viewing = if overlay == 2 { relay::snapshot().viewing } else { None };
            state.toasts.take(state.cfg.notifications, viewing.as_deref(), now_ms);
            let key = keys::name(state.cfg.relay_key);
            state.toasts.draw(c, &key, now_ms);
        }
        state.ui.tooltips(c);
        state.ui.end();
        let (samples, sample_max, effects) = (&state.sample_items, &state.sample_max, &state.effect_names);
        c.finish_with(batch, &mut |b, d| {
            title_host_draw(b, d, scale, atlas, item_renderer, samples, sample_max, effects);
        });
        if let Some(action) = deferred {
            state.apply(&action);
        }
        state.ui.clip_out.take()
    });
    if let Some(text) = copied { clipboard.set(&text); }
}

fn startup_progress(start: &mut Option<f64>, now: f64) -> Option<f32> {
    if native_ui::brand::reduced_motion() {
        return None;
    }
    let ms = now - *start.get_or_insert(now);
    (ms < 780.0).then_some((ms / 780.0) as f32)
}

fn paint_startup_reveal(c: &mut Canvas, progress: f32, target: Option<native_ui::brand::Mark>) {
    use native_ui::{brand::Mark, theme};
    let fade = onboarding::smooth(((progress - 0.06) / 0.82).clamp(0.0, 1.0));
    c.fill(0.0, 0.0, c.width(), c.height(), theme::alpha(theme::page(), 1.0 - fade));
    let from = Mark::center(c);
    from.toward(target.unwrap_or(from), onboarding::smooth(progress)).draw(c, if target.is_some() { 1.0 } else { 1.0 - fade });
}

struct TitleItemEnv<'a>(&'a horizon_client::item_render::ItemRenderer);

impl horizon_assets::item_model::ItemEnv for TitleItemEnv<'_> {
    fn grass_color(&self, temperature: f64, downfall: f64) -> i32 {
        self.0.grass_color(temperature, downfall)
    }
}

fn draw_title_item(
    batch: &mut HudBatch,
    atlas: &horizon_client::hud::HudAtlas,
    item_renderer: Option<&horizon_client::item_render::ItemRenderer>,
    stack: &ItemStack,
    x: f32,
    y: f32,
) {
    if let Some(renderer) = item_renderer {
        let state = renderer.resolve(
            &horizon_client::item_render::stack_view(stack),
            horizon_assets::item_model::DisplayContext::Gui,
            None,
            None,
            0,
            &TitleItemEnv(renderer),
        );
        if !state.is_empty() {
            horizon_client::item_render::gui::draw(
                &state,
                renderer,
                &atlas.sprites,
                &horizon_client::item_render::NoHost,
                batch,
                x,
                y,
                0.0,
                0.5,
                0.75,
            );
            return;
        }
    }
    let bare = stack.item.trim_start_matches("minecraft:");
    for candidate in [format!("item/{bare}"), format!("block/{bare}"), format!("block/{bare}_top")] {
        if atlas.sprites.contains_key(candidate.as_str()) {
            batch.sprite_scaled(atlas, &candidate, x, y, 16.0, 16.0, u32::MAX);
            return;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn title_host_draw(
    batch: &mut HudBatch,
    d: &native_ui::canvas::HostDraw,
    canvas_scale: f32,
    atlas: &horizon_client::hud::HudAtlas,
    item_renderer: Option<&horizon_client::item_render::ItemRenderer>,
    samples: &HashMap<u64, ItemStack>,
    sample_max: &HashMap<u64, u32>,
    effects: &HashMap<u64, String>,
) {
    let k = canvas_scale / batch.scale;
    let (gx, gy, size) = (d.x * k, d.y * k, d.size * k);
    match d.kind & 0xFF {
        module::HOST_SLOT => {
            let Some(stack) = samples.get(&d.key) else { return };
            let start = batch.vertices.len();
            draw_title_item(batch, atlas, item_renderer, stack, gx, gy);
            let max_damage = sample_max.get(&d.key).copied().unwrap_or(0) as i32;
            let bar = if d.kind & module::SLOT_BAR != 0 {
                horizon_client::hud_overlays::damage_bar(stack.damage as i32, max_damage)
            } else {
                None
            };
            let decorations = horizon_client::hud_overlays::ItemDecorations {
                count: if d.kind & module::SLOT_COUNT != 0 { stack.count } else { 1 },
                count_text: None,
                bar,
                cooldown: 0.0,
            };
            let mut draws = vec![super::hud_layout::GuiDraw::Push(vec![
                super::hud_layout::PoseOp::Translate(gx, gy),
            ])];
            draws.extend(horizon_client::hud_overlays::item_decorations(0, 0, &decorations, &atlas.font));
            draws.push(super::hud_layout::GuiDraw::Pop);
            super::hud_layout::paint(batch, atlas, &draws);
            batch.scale_since(start, gx, gy, size / 16.0, size / 16.0);
        }
        module::HOST_ITEM => {
            let Some(stack) = samples.get(&d.key) else { return };
            let start = batch.vertices.len();
            draw_title_item(batch, atlas, item_renderer, stack, gx, gy);
            batch.scale_since(start, gx, gy, size / 16.0, size / 16.0);
        }
        module::HOST_ITEM_ID => {
            let Some(id) = module::item_for_key(d.key) else { return };
            let stack = ItemStack { item: std::sync::Arc::from(full_id(&id).as_str()), count: 1, damage: 0, extra: None };
            let start = batch.vertices.len();
            draw_title_item(batch, atlas, item_renderer, &stack, gx, gy);
            batch.scale_since(start, gx, gy, size / 16.0, size / 16.0);
        }
        module::HOST_EFFECT => {
            let Some(id) = effects.get(&d.key) else { return };
            let draws = [super::hud_layout::GuiDraw::Sprite {
                sprite: std::borrow::Cow::Owned(horizon_client_core::potions::sprite(id)),
                x: gx.round() as i32,
                y: gy.round() as i32,
                w: size.round() as i32,
                h: size.round() as i32,
                region: None,
                color: super::hud_layout::WHITE,
                blend: super::hud_layout::Blend::Textured,
            }];
            super::hud_layout::paint(batch, atlas, &draws);
        }
        _ => {}
    }
}

/// Apply a new player session on the title screen before handling world or server actions.
pub(super) fn native_title_account(options: &mut super::Options) {
    let grant = with_state(|s| {
        if matches!(s.title_pending, Some(title_view::TitleAct::SwitchAccount(_))) {
            if let Some(title_view::TitleAct::SwitchAccount(grant)) = s.title_pending.take() {
                return Some(grant);
            }
        }
        None
    });
    let Some(grant) = grant else { return };
    let Some(uuid) = horizon_client::auth::parse_uuid(&grant.uuid) else {
        with_state(|s| s.title.account_failed());
        return;
    };
    if grant.name.is_empty() || grant.name.chars().count() > 16 || (grant.online && grant.access_token.is_empty()) {
        with_state(|s| s.title.account_failed());
        return;
    }
    let online = grant.online.then(|| horizon_client::auth::AuthSession::new(&grant.name, uuid, &grant.access_token));
    horizon_client::auth::replace_current(online);
    net::set_active_identity(Some(grant.uuid.clone()), grant.online);
    horizon_client::native_skins::set_local_player(Some(&grant.name));
    options.set_native_player_name(grant.name);
    home::refresh();
    with_state(|s| s.title.account_applied(grant.id));
}

/// What the Native title asked of the game, for the host to do (it needs the event loop).
pub(super) fn native_title_take() -> Option<title_view::TitleAct> {
    with_state(|s| s.title_pending.take())
}

/// Does what the title asked: the title's own pages here, the rest (`Options`, `Quit`, joining a server) back
/// for the host's own title actions.
pub(super) fn native_title_apply(title: &mut horizon_client::title::Title, act: title_view::TitleAct) -> Option<horizon_client::title::Action> {
    use horizon_client::title::{Action, Mode};
    use title_view::TitleAct;
    match act {
        TitleAct::Singleplayer => {
            title.enter_singleplayer();
            None
        }
        TitleAct::Multiplayer => {
            // TitleScreen.init: SafetyScreen first, unless it was turned off.
            title.mode = if title.skip_multiplayer_warning {
                Mode::Multiplayer(horizon_client::multiplayer::Screen::list(&title.saves))
            } else {
                Mode::MultiplayerWarning { check: false }
            };
            None
        }
        TitleAct::Realms => {
            title.mode = Mode::Realms(horizon_client::realms::Screen::new());
            None
        }
        TitleAct::Options => Some(Action::Options),
        TitleAct::Language => Some(Action::Language),
        TitleAct::Accessibility => Some(Action::Accessibility),
        TitleAct::FinishOnboarding => {
            title.mode = Mode::Main;
            title.onboarding_finished = true;
            None
        }
        TitleAct::Quit => Some(Action::Quit),
        TitleAct::Join(address) => Some(Action::Connect { address, lan: false }),
        TitleAct::ServerButton { id, index } => {
            use horizon_client::multiplayer::Screen;
            if let Mode::Multiplayer(Screen::List { selected, .. }) = &mut title.mode
                && index.is_some()
            {
                *selected = index;
            }
            server_click(title, id)
        }
        // The Native dialogs fill in the game's own screens and press their buttons.
        TitleAct::ServerForm { name, address, packs, done } => {
            use horizon_client::multiplayer::Screen;
            if done
                && let Mode::Multiplayer(Screen::Edit { name: n, address: a, packs: p, .. }) = &mut title.mode
            {
                (*n, *a, *p) = (name, address, packs);
            }
            server_click(title, if done { 50 } else { 51 })
        }
        TitleAct::ServerDirect { address, join } => {
            use horizon_client::multiplayer::Screen;
            if join
                && let Mode::Multiplayer(Screen::Direct { address: a }) = &mut title.mode
            {
                *a = address;
            }
            server_click(title, if join { 52 } else { 51 })
        }
        TitleAct::ServerDelete { yes } => server_click(title, if yes { 58 } else { 59 }),
        TitleAct::ServerMove { index, up } => {
            let saves = title.saves.clone();
            if let Mode::Multiplayer(screen) = &mut title.mode {
                if let horizon_client::multiplayer::Screen::List { selected, .. } = screen {
                    *selected = Some(index);
                }
                screen.arrow(up, true, (0.0, 0.0), &saves);
            }
            None
        }
        TitleAct::CreateWorld(submit, draft) => {
            use world_create::Submit;
            match submit {
                Submit::Cancel => {
                    title.escape();
                    None
                }
                Submit::Vanilla => {
                    draft.apply(&mut title.mode);
                    with_state(|s| s.world_create.classic = true);
                    None
                }
                Submit::Create => {
                    draft.apply(&mut title.mode);
                    Some(title.create_or_upload())
                }
            }
        }
        TitleAct::ServersClassic => {
            with_state(|s| s.servers_classic = true);
            None
        }
        TitleAct::NativeMods | TitleAct::MenuTab(_) | TitleAct::ReplayGuide | TitleAct::Relay | TitleAct::Classic | TitleAct::SetStyle(_) | TitleAct::SwitchAccount(_) => None,
    }
}

/// Window events while the Native title is up: it takes the mouse and the keys. True when it took the event.
pub(super) fn native_title_event(event: &WindowEvent, modifiers: winit::keyboard::ModifiersState) -> bool {
    match event {
        WindowEvent::CursorMoved { position, .. } => {
            with_state(|s| s.events.push(Event::Move { x: position.x, y: position.y }));
            true
        }
        WindowEvent::MouseInput { state, button, .. } => {
            let button = match button {
                MouseButton::Left => 0,
                MouseButton::Right => 1,
                _ => return true,
            };
            let pressed = *state == ElementState::Pressed;
            with_state(|s| s.events.push(Event::Button { button, pressed }));
            true
        }
        WindowEvent::MouseWheel { delta, .. } => {
            let y = match delta {
                MouseScrollDelta::LineDelta(_, y) => f64::from(*y),
                MouseScrollDelta::PixelDelta(p) => p.y / 40.0,
            };
            with_state(|s| s.events.push(Event::Scroll { y }));
            true
        }
        WindowEvent::KeyboardInput { event: key, .. } => {
            let PhysicalKey::Code(code) = key.physical_key else { return true };
            // Fullscreen stays the window's.
            if code == winit::keyboard::KeyCode::F11 {
                return false;
            }
            let Some(glfw) = keys::glfw(code) else { return true };
            let pressed = key.state == ElementState::Pressed;
            // Answer/decline Relay calls (V/N) and mute/deafen on the title screen when no text field is focused.
            if pressed && !key.repeat && !modifiers.control_key() && !modifiers.alt_key() && !modifiers.super_key() {
                let unfocused = with_state(|s| s.ui.focus.is_none());
                if unfocused && voice_key(glfw) {
                    return true;
                }
            }
            let mods = if modifiers.shift_key() { ui::MOD_SHIFT } else { 0 }
                | if modifiers.control_key() { ui::MOD_CONTROL } else { 0 }
                | if modifiers.alt_key() { ui::MOD_ALT } else { 0 }
                | if modifiers.super_key() { ui::MOD_SUPER } else { 0 };
            with_state(|s| {
                if s.onboarding.visible(&s.cfg) && s.title_main {
                    if !key.repeat {
                        s.events.push(Event::Key { code: glfw, mods, pressed });
                    }
                    return;
                }
                let State { ui, menu, editor, relay, title, title_overlay, events, .. } = s;
                if pressed && glfw == ui::KEY_ESCAPE && *title_overlay != 0 && !title.accounts_open() {
                    let kept = match *title_overlay {
                        1 => menu.escape(ui),
                        2 => relay.escape(ui),
                        3 => editor.escape(ui),
                        _ => true,
                    };
                    if !kept {
                        *title_overlay = 0;
                    }
                    return;
                }
                events.push(Event::Key { code: glfw, mods, pressed });
                if pressed
                    && mods & (ui::MOD_CONTROL | ui::MOD_SUPER) == 0
                    && let Some(text) = &key.text
                {
                    events.extend(text.chars().map(Event::Char));
                }
            });
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bindings_read_as_key_names() {
        assert_eq!(key_label("key.keyboard.w").as_deref(), Some("W"));
        assert_eq!(key_label("key.keyboard.space").as_deref(), Some("Space"));
        assert_eq!(key_label("key.keyboard.unknown"), None);
    }

    #[test]
    fn the_view_faces_like_the_java_mod() {
        let mut g = GameView::sample();
        g.yaw = 0.0;
        assert_eq!(g.facing(), "S");
        g.yaw = 180.0;
        assert_eq!(g.facing(), "N");
        g.yaw = -90.0;
        assert_eq!(g.facing(), "E");
    }
}

/// Ray-AABB slab intersection up to `max_t`; returns hit distance `t` along `dir`.
fn ray_aabb(origin: [f64; 3], dir: [f64; 3], max_t: f64, lo: [f64; 3], hi: [f64; 3]) -> Option<f64> {
    let (mut tmin, mut tmax) = (0.0f64, max_t);
    for i in 0..3 {
        if dir[i].abs() < 1e-12 {
            if origin[i] < lo[i] || origin[i] > hi[i] {
                return None;
            }
        } else {
            let inv = 1.0 / dir[i];
            let mut t0 = (lo[i] - origin[i]) * inv;
            let mut t1 = (hi[i] - origin[i]) * inv;
            if t0 > t1 {
                std::mem::swap(&mut t0, &mut t1);
            }
            tmin = tmin.max(t0);
            tmax = tmax.min(t1);
            if tmax < tmin {
                return None;
            }
        }
    }
    (tmin <= max_t && tmax >= 0.0).then_some(tmin)
}

/// `"grass_block"` -> `"Grass Block"`.
fn title_case_id(id: &str) -> String {
    id.split('_')
        .filter(|s| !s.is_empty())
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => format!("{}{}", f.to_uppercase(), c.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// An item id as the game's registry has it: the modules keep ids without `minecraft:` (as the Java mod does),
/// and the game's item renderer finds nothing for a bare `diamond_sword`, so previews drew no items.
fn full_id(id: &str) -> String {
    if id.contains(':') { id.to_owned() } else { format!("minecraft:{id}") }
}

/// Presses one of the game's multiplayer screen buttons (`multiplayer::Screen::click`) and says what that asks of the
/// host: back to the title, or a server to join.
fn server_click(title: &mut horizon_client::title::Title, id: u8) -> Option<horizon_client::title::Action> {
    use horizon_client::multiplayer::Outcome;
    use horizon_client::title::{Action, Mode};
    let saves = title.saves.clone();
    let outcome = match &mut title.mode {
        Mode::Multiplayer(screen) => screen.click(Some(id), 0.0, 0.0, (0.0, 0.0), &saves),
        _ => return None,
    };
    match outcome {
        Outcome::Back => {
            title.mode = Mode::Main;
            None
        }
        Outcome::Connect { address, lan } => Some(Action::Connect { address, lan }),
        Outcome::None => None,
    }
}

thread_local! {
    static CLASSIC_POINTER: std::cell::Cell<(f64, f64, bool)> = const { std::cell::Cell::new((0.0, 0.0, false)) };
}

/// The exact same minimal style dropdown in the exact same top-right spot over Vanilla's title screen.
pub(super) fn native_title_restore_frame(batch: &mut HudBatch, title: &horizon_client::title::Title) {
    let show = matches!(title.mode, horizon_client::title::Mode::Main)
        && with_state(|s| !s.title_main && !s.cfg.custom_title && !s.onboarding.visible(&s.cfg));
    if !show {
        CLASSIC_POINTER.with(|p| p.set((0.0, 0.0, false)));
        return;
    }
    with_state(|s| {
        s.theme_sync.tick(&mut s.cfg);
        let fb = [(batch.width * batch.scale) as u32, (batch.height * batch.scale) as u32];
        let scale = (fb[0] as f32 / 1280.0).min(fb[1] as f32 / 760.0).max(0.75) * s.cfg.scale;
        let c = &mut s.canvas;
        c.begin(fb[0], fb[1], scale);
        let events = std::mem::take(&mut s.events);
        s.ui.begin(&events, scale);
        let reveal = startup_progress(&mut s.startup_reveal, s.ui.now);
        s.ui.interactive = reveal.is_none();
        if let Some(act) = s.title.draw_classic_style_overlay(&mut s.ui, c, game_dir()) {
            match act {
                title_view::TitleAct::NativeMods => {
                    s.title_was = true;
                    s.title_overlay = 1;
                    s.menu.opened(s.ui.now);
                }
                title_view::TitleAct::Relay => {
                    s.title_was = true;
                    s.title_overlay = 2;
                    s.relay.opened(&mut s.ui, None);
                }
                title_view::TitleAct::SetStyle(style) => {
                    s.cfg.custom_title = true;
                    s.cfg.title_style = if style == "simple" { "simple".to_owned() } else { "modern".to_owned() };
                    s.cfg.save();
                    s.events.clear();
                    s.title_was = false;
                    CLASSIC_POINTER.with(|p| p.set((0.0, 0.0, false)));
                }
                other => s.title_pending = Some(other),
            }
        }
        s.ui.tooltips(c);
        s.ui.end();
        if let Some(progress) = reveal {
            paint_startup_reveal(c, progress, None);
        }
        c.finish_with(batch, &mut |_batch, _draw| {});
    });
}

pub(super) fn native_title_restore_event(title: &horizon_client::title::Title, event: &WindowEvent) -> bool {
    if !matches!(title.mode, horizon_client::title::Mode::Main)
        || with_state(|s| s.cfg.custom_title || s.onboarding.visible(&s.cfg) || s.title_overlay != 0)
    {
        return false;
    }
    match event {
        WindowEvent::CursorMoved { position, .. } => {
            CLASSIC_POINTER.with(|p| {
                let (_, _, pressed) = p.get();
                p.set((position.x, position.y, pressed));
            });
            with_state(|s| s.events.push(Event::Move { x: position.x, y: position.y }));
            false
        }
        WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
            let pressed = *state == ElementState::Pressed;
            let (px, py, was_pressed) = CLASSIC_POINTER.with(|p| p.get());
            let wants = with_state(|s| s.title.wants_classic_pointer(px, py));
            if pressed && wants {
                CLASSIC_POINTER.with(|p| p.set((px, py, true)));
                with_state(|s| s.events.push(Event::Button { button: 0, pressed: true }));
                return true;
            }
            if !pressed && (was_pressed || wants) {
                CLASSIC_POINTER.with(|p| p.set((px, py, false)));
                with_state(|s| s.events.push(Event::Button { button: 0, pressed: false }));
                return true;
            }
            CLASSIC_POINTER.with(|p| p.set((px, py, false)));
            false
        }
        WindowEvent::KeyboardInput { event: key, .. }
            if key.state == ElementState::Pressed
                && matches!(key.physical_key, PhysicalKey::Code(winit::keyboard::KeyCode::Escape)) =>
        {
            with_state(|s| s.title.escape_style_menu())
        }
        WindowEvent::Focused(false) => {
            CLASSIC_POINTER.with(|p| p.set((0.0, 0.0, false)));
            with_state(|s| {
                s.title.escape_style_menu();
            });
            false
        }
        _ => false,
    }
}
