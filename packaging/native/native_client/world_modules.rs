//! Chunk Borders (the game's own F3+G view, kept on) and Scrollable Tooltips (item tooltips taller than the screen
//! move with the mouse wheel), with the Java mod's ids and settings.

use super::Game;
use super::module::*;
use super::setting::Setting;
use horizon_client::native_ui::theme;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub fn all() -> Vec<Module> {
    vec![chunk_borders(), scroll_tooltips()]
}

// ── chunk borders ────────────────────────────────────────────────────────

fn chunk_borders() -> Module {
    Module::plain(
        "chunk-borders",
        "Chunk Borders",
        "Shows the edges of the chunks around you, like F3+G, for farms, slime chunks and spawn-proofing.",
        VISUAL,
        theme::I_GRID,
        Vec::new(),
        Box::new(Plain),
    )
}

struct Plain;
impl Behaviour for Plain {}

// ── scrollable tooltips ──────────────────────────────────────────────────

fn scroll_tooltips() -> Module {
    Module::new(
        "scroll-tooltips",
        "Scrollable Tooltips",
        "Scroll long item tooltips with the mouse wheel, so the parts off the screen can be read.",
        MECHANIC,
        theme::I_LIST,
        true,
        vec![
            Setting::bool("top", "Long tooltips start at the top", true),
            Setting::num("speed", "Scroll speed", 12.0, 4.0, 40.0, 2.0, ""),
        ],
        None,
        Box::new(ScrollTooltips),
    )
}

struct ScrollTooltips;

impl Behaviour for ScrollTooltips {
    fn frame(&mut self, m: &ModuleState, _g: &GameView) {
        let mut t = tip();
        t.on = true;
        t.start_top = m.bool("top");
        t.speed = m.num("speed");
    }
    fn toggled(&mut self, on: bool) {
        tip().on = on;
    }
}

/// The open tooltip: how far it is moved up (GUI pixels), how far it can be, when it was last drawn, its height.
struct Tip {
    on: bool,
    start_top: bool,
    speed: f32,
    offset: f32,
    max: f32,
    height: f32,
    shown: Option<Instant>,
}

static TIP: Mutex<Tip> = Mutex::new(Tip { on: true, start_top: true, speed: 12.0, offset: 0.0, max: 0.0, height: 0.0, shown: None });

fn tip() -> std::sync::MutexGuard<'static, Tip> {
    TIP.lock().unwrap_or_else(|e| e.into_inner())
}

/// How far up a tooltip placed at `y` (its top kept on the screen), `h` high on a screen `screen_h` high, is drawn.
pub fn shift(y: f32, h: f32, screen_h: f32) -> f32 {
    let mut t = tip();
    if !t.on {
        return 0.0;
    }
    let room = (y + h + 3.0 - screen_h).max(0.0);
    let fresh = t.shown.is_none_or(|at| at.elapsed() > Duration::from_millis(200)) || (h - t.height).abs() > 0.5;
    if fresh {
        t.offset = if t.start_top { 0.0 } else { room };
    }
    t.shown = Some(Instant::now());
    t.height = h;
    t.max = room;
    t.offset = t.offset.clamp(0.0, room);
    t.offset
}

/// The wheel turned `dy` notches in a screen: true when a long tooltip is up and took it.
pub fn wheel(dy: f64) -> bool {
    let mut t = tip();
    if !t.on || t.max <= 0.0 || dy == 0.0 || t.shown.is_none_or(|at| at.elapsed() > Duration::from_millis(150)) {
        return false;
    }
    // the wheel down shows what is further down
    t.offset = (t.offset - dy as f32 * t.speed).clamp(0.0, t.max);
    true
}

static BORDERS_SET: AtomicBool = AtomicBool::new(false);

impl Game<'_> {
    /// Once a frame: Chunk Borders keeps the game's chunk border view on while it is, and off once it is turned off.
    pub(super) fn native_chunk_borders(&mut self, on: bool) {
        use horizon_client::debug_entries::Status;
        let was = BORDERS_SET.swap(on, Ordering::Relaxed);
        if on {
            if self.debug_entries.status("chunk_borders") != Status::AlwaysOn {
                self.debug_entries.set_status("chunk_borders", Status::AlwaysOn);
            }
        } else if was && self.debug_entries.status("chunk_borders") == Status::AlwaysOn {
            self.debug_entries.set_status("chunk_borders", Status::Never);
        }
    }

    /// From the game's tooltip drawing: how far up to draw a stack tooltip placed at `y`.
    pub(in crate::game) fn native_tooltip_scroll(&self, y: f32, h: f32, screen_h: f32) -> f32 {
        shift(y, h, screen_h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_tooltips_scroll_within_their_overflow() {
        {
            let mut t = tip();
            t.on = true;
            t.start_top = true;
            t.speed = 10.0;
            t.shown = None;
        }
        // 300 high at y 4 on a 200 screen: 107 of it hangs below
        assert_eq!(shift(4.0, 300.0, 200.0), 0.0);
        assert!(wheel(-1.0));
        assert_eq!(shift(4.0, 300.0, 200.0), 10.0);
        for _ in 0..30 {
            wheel(-1.0);
        }
        assert_eq!(shift(4.0, 300.0, 200.0), 107.0);
        // one that fits never moves, and the wheel is left alone
        std::thread::sleep(Duration::from_millis(250));
        assert_eq!(shift(40.0, 50.0, 200.0), 0.0);
        assert!(!wheel(1.0));
    }
}
