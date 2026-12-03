use super::emotes_module;
use super::modules::Modules;
use super::servers_view::tr;
use super::ui::{self, Ui};
use super::uiconfig::UiConfig;
use horizon_client::native_ui::{
    Canvas,
    brand::{self, Mark},
    font, theme,
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Step {
    #[default]
    Welcome,
    Screens,
    Shortcuts,
}

#[derive(Default)]
pub(super) struct Onboarding {
    step: Step,
    dock: f32,
    age: f32,
    screen_focus: Option<usize>,
    replay: bool,
}

impl Onboarding {
    pub fn restart(&mut self) {
        *self = Self {
            replay: true,
            ..Self::default()
        };
    }

    pub fn replaying(&self) -> bool {
        self.replay
    }

    pub fn visible(&self, cfg: &UiConfig) -> bool {
        self.replay || !cfg.onboarding_complete
    }

    pub fn welcoming(&self) -> bool {
        self.step == Step::Welcome
    }

    pub fn accessibility_shortcut(ui: &mut Ui, c: &mut Canvas) -> bool {
        let edge = (c.width() * 0.05).clamp(16.0, 64.0);
        let inset = inset(c.height());
        let label = tr("options.accessibility", "Accessibility Settings");
        ui.button(c, "setup:accessibility", edge, inset, 149.0, 32.0, &label, theme::I_PERSON, ui::BTN_GHOST)
    }

    fn finish(&mut self, cfg: &mut UiConfig) {
        cfg.onboarding_complete = true;
        cfg.save();
        *self = Self::default();
    }

    fn advance(&mut self, step: Step) {
        self.step = step;
        self.age = 0.0;
        self.screen_focus = None;
    }

    pub fn welcome_mark(c: &mut Canvas) -> Mark {
        let w = c.width();
        let h = c.height();
        let (top, bottom) = body(h);
        let size = ((bottom - top) * 0.32).clamp(16.0, 72.0);
        let title = title_size(w, h);
        let heading_h = c.line_height(font::SEMIBOLD, title);
        let group = size + 18.0 + heading_h + 27.0;
        Mark {
            x: w / 2.0,
            y: (top + bottom - group + size) / 2.0,
            size,
        }
    }

    pub fn draw(
        &mut self,
        ui: &mut Ui,
        c: &mut Canvas,
        cfg: &mut UiConfig,
        mods: &Modules,
        show_mark: bool,
    ) {
        let (w, h) = (c.width(), c.height());
        let edge = (w * 0.05).clamp(16.0, 64.0);
        let inset = inset(h);
        let controls = h - inset - 48.0;
        let (top, bottom) = body(h);
        let welcome = self.step == Step::Welcome;
        let reduced = brand::reduced_motion();
        self.dock = if reduced {
            if welcome { 0.0 } else { 1.0 }
        } else {
            (self.dock + (if welcome { -2.05 } else { 2.05 }) * ui.dt).clamp(0.0, 1.0)
        };
        self.age = if reduced {
            1.0
        } else {
            (self.age + ui.dt * 4.5).min(1.0)
        };
        let dock = smooth(self.dock);
        let fade = smooth(self.age);
        c.fill(0.0, 0.0, w, h, theme::page());

        let welcome_mark = Self::welcome_mark(c);
        if show_mark {
            welcome_mark
                .toward(
                    Mark {
                        x: edge + 10.0,
                        y: inset + 16.0,
                        size: 20.0,
                    },
                    dock,
                )
                .draw(c, 1.0);
        }
        if dock > 0.68 {
            label(
                c,
                14.0,
                "Native",
                edge + 30.0,
                inset,
                32.0,
                theme::alpha(theme::text_strong(), (dock - 0.68) / 0.32),
            );
        }
        let skip = ui.button(
            c,
            "setup:skip",
            w - edge - 104.0,
            inset,
            104.0,
            32.0,
            &tr("native.setup.skip", "Skip setup"),
            0,
            ui::BTN_GHOST,
        );

        c.push_clip(0.0, top, w, (bottom - top).max(0.0));
        c.push_alpha(fade);
        if welcome {
            let size = title_size(w, h);
            let y = welcome_mark.y + welcome_mark.size / 2.0 + 18.0 + (1.0 - fade) * 6.0;
            centered(
                c,
                font::SEMIBOLD,
                size,
                &tr("native.setup.welcome", "Welcome to Native"),
                w / 2.0,
                y,
            );
            let y = y + c.line_height(font::SEMIBOLD, size) + 6.0;
            centered(
                c,
                font::REGULAR,
                14.0,
                &tr("native.setup.intro", "Set up Native for Minecraft."),
                w / 2.0,
                y,
            );
        } else {
            self.draw_step(ui, c, cfg, mods, edge, top, bottom);
        }
        c.pop_alpha();
        c.pop_clip();

        let next_w = 144.0f32.min(w * 0.43);
        let next_x = (w - next_w) / 2.0;
        let back_w = 76.0f32.min((next_x - 20.0).max(28.0));
        let back = !welcome
            && ui.button(
                c,
                "setup:back",
                (next_x - back_w - 8.0).max(4.0),
                controls,
                back_w,
                40.0,
                &tr("gui.back", "Back"),
                0,
                ui::BTN_GHOST,
            );
        let next_label = match self.step {
            Step::Welcome => tr("native.setup.start", "Get started"),
            Step::Screens => tr("native.setup.continue", "Continue"),
            Step::Shortcuts => tr("native.setup.finish", "Finish setup"),
        };
        let next = ui.button(
            c,
            "setup:next",
            next_x,
            controls,
            next_w,
            40.0,
            &next_label,
            0,
            ui::BTN_PRIMARY,
        );
        for i in 0..3 {
            let color = if i == self.step as usize {
                theme::text_strong()
            } else {
                theme::hairline_strong()
            };
            c.round(
                w / 2.0 - 29.0 + i as f32 * 21.0,
                h - inset + 1.0,
                16.0,
                3.0,
                1.5,
                color,
            );
        }

        if !ui.interactive {
            return;
        }
        if skip || ui.key(ui::KEY_ESCAPE) {
            self.finish(cfg);
        } else if !welcome && (back || ui.key(ui::KEY_LEFT)) {
            self.advance(if self.step == Step::Screens {
                Step::Welcome
            } else {
                Step::Screens
            });
        } else if next || ui.key(ui::KEY_ENTER) || ui.key(ui::KEY_KP_ENTER) || ui.key(ui::KEY_RIGHT)
        {
            match self.step {
                Step::Welcome => self.advance(Step::Screens),
                Step::Screens => self.advance(Step::Shortcuts),
                Step::Shortcuts => self.finish(cfg),
            }
        }
    }

    fn draw_step(
        &mut self,
        ui: &mut Ui,
        c: &mut Canvas,
        cfg: &mut UiConfig,
        mods: &Modules,
        edge: f32,
        top: f32,
        bottom: f32,
    ) {
        let w = c.width();
        let wide = w >= 840.0;
        let compact = bottom - top < 252.0;
        let screens = self.step == Step::Screens;
        let width = (w - edge * 2.0).min(if wide { 980.0 } else { 490.0 });
        let left = (w - width) / 2.0;
        let heading = if screens {
            tr("native.setup.screens", "Choose your screens")
        } else {
            tr("native.setup.shortcuts", "Your shortcuts")
        };
        let description = if screens {
            tr(
                "native.setup.screensHint",
                "Change these any time in Settings.",
            )
        } else {
            tr(
                "native.setup.shortcutsHint",
                "Change your keys in Settings > Controls.",
            )
        };
        let title = title_size(w, c.height()).min(if wide { 43.0 } else { 35.0 });
        let row = if compact { 31.0 } else { 44.0 };
        let heading_h = c.line_height(font::SEMIBOLD, title);
        let intro = heading_h + if compact { 19.0 } else { 28.0 };
        let list_h = row * 3.0 + if screens { 34.0 } else { 0.0 };
        let center = (top + bottom) / 2.0;
        let intro_y = if wide {
            center - intro / 2.0
        } else {
            (center - (intro + list_h + 8.0) / 2.0).max(top)
        };
        let list_y = if wide {
            center - list_h / 2.0
        } else {
            intro_y + intro + 8.0
        };
        let (list_x, list_w) = if wide {
            (left + width * 0.53, width * 0.47)
        } else {
            (left, width)
        };
        if wide {
            c.text(
                font::SEMIBOLD,
                title,
                &heading,
                left,
                intro_y,
                theme::text_strong(),
            );
            c.text(
                font::REGULAR,
                13.0,
                &description,
                left,
                intro_y + heading_h + 4.0,
                theme::text_secondary(),
            );
        } else {
            centered(c, font::SEMIBOLD, title, &heading, w / 2.0, intro_y);
            centered(
                c,
                font::REGULAR,
                13.0,
                &description,
                w / 2.0,
                intro_y + heading_h + 3.0,
            );
        }

        if screens {
            if ui.interactive && ui.key(ui::KEY_DOWN) {
                self.screen_focus = Some(self.screen_focus.map_or(0, |row| (row + 1) % 3));
            }
            if ui.interactive && ui.key(ui::KEY_UP) {
                self.screen_focus = Some(self.screen_focus.map_or(2, |row| (row + 2) % 3));
            }
            screen_choices(
                ui,
                c,
                cfg,
                [list_x, list_y, list_w, row],
                self.screen_focus,
                "setup",
            );
        } else {
            let keys = [
                (tr("native.setup.menuKey", "Native menu"), cfg.menu_key),
                (tr("native.setup.relayKey", "Relay"), cfg.relay_key),
                (
                    tr("native.setup.emotesKey", "Emote wheel"),
                    emotes_module::raw_wheel_key(mods, cfg),
                ),
            ];
            for (i, (name, key)) in keys.iter().enumerate() {
                let y = list_y + row * i as f32;
                c.fill(list_x, y + row - 1.0, list_w, 1.0, theme::hairline());
                label(c, 13.0, name, list_x + 4.0, y, row, theme::text_strong());
                let name = super::keys::name(*key);
                let kw = c.text_width(font::SEMIBOLD, 12.0, &name) + 22.0;
                let x = list_x + list_w - kw - 3.0;
                let y = y + (row - 24.0) / 2.0;
                c.round(x, y, kw, 24.0, 6.0, theme::panel());
                c.outline(x, y, kw, 24.0, 6.0, 1.0, theme::hairline_strong());
                label(c, 12.0, &name, x + 11.0, y, 24.0, theme::text_strong());
            }
        }
    }
}

pub(super) fn screen_choices(
    ui: &mut Ui,
    c: &mut Canvas,
    cfg: &mut UiConfig,
    [x, y, w, row]: [f32; 4],
    focus: Option<usize>,
    id: &str,
) {
    let labels = [
        tr("native.setup.titleScreen", "Title screen"),
        tr("menu.multiplayer", "Multiplayer"),
        tr("native.setup.pauseScreen", "Pause screen"),
    ];
    let mut values = [cfg.custom_title, cfg.custom_servers, cfg.custom_pause];
    let before = values;
    let labels_w = (w * 0.48).min(210.0);
    let pw = (w * 0.32).min(104.0);
    let right = x + w;
    let title = tr("native.setup.allNative", "All Native");
    if ui.button(
        c,
        &format!("{id}:screens:native"),
        right - pw * 2.0 - 6.0,
        y,
        pw,
        28.0,
        &title,
        0,
        ui::BTN_GHOST,
    ) {
        values = [true; 3];
    }
    let title = tr("native.setup.allVanilla", "All Vanilla");
    if ui.button(
        c,
        &format!("{id}:screens:vanilla"),
        right - pw,
        y,
        pw,
        28.0,
        &title,
        0,
        ui::BTN_GHOST,
    ) {
        values = [false; 3];
    }
    let native = tr("native.setup.native", "Native");
    let vanilla = tr("native.setup.vanilla", "Vanilla");
    for (i, value) in values.iter_mut().enumerate() {
        let y = y + 34.0 + row * i as f32;
        if focus == Some(i) {
            c.round(x, y + 1.0, w, row - 2.0, 8.0, theme::panel());
            if ui.interactive && ui.key(32) {
                *value = !*value;
            }
        }
        c.fill(x, y + row - 1.0, w, 1.0, theme::hairline());
        let name = c.ellipsize(font::SEMIBOLD, 12.0, &labels[i], labels_w - 8.0);
        label(c, 12.0, &name, x + 4.0, y, row, theme::text_strong());
        let bw = ((w - labels_w - 8.0) / 2.0).min(92.0);
        let bh = row.min(33.0) - 4.0;
        let top = y + (row - bh) / 2.0;
        for (on, label, bx) in [
            (true, &native, right - 2.0 * bw - 4.0),
            (false, &vanilla, right - bw),
        ] {
            let style = if on == *value {
                ui::BTN_PRIMARY
            } else {
                ui::BTN_GHOST
            };
            if ui.button(
                c,
                &format!("{id}:screen:{i}:{on}"),
                bx,
                top,
                bw,
                bh,
                label,
                0,
                style,
            ) {
                *value = on;
            }
        }
    }
    if before != values {
        [cfg.custom_title, cfg.custom_servers, cfg.custom_pause] = values;
        cfg.save();
    }
}

fn inset(h: f32) -> f32 {
    (h * 0.05).clamp(10.0, 38.0)
}

fn body(h: f32) -> (f32, f32) {
    (inset(h) + 36.0, h - inset(h) - 56.0)
}

fn title_size(w: f32, h: f32) -> f32 {
    (w * 0.085).min(h * 0.115).clamp(14.0, 56.0)
}

pub(super) fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

fn centered(c: &mut Canvas, face: usize, size: f32, text: &str, x: f32, y: f32) {
    let width = c.text_width(face, size, text);
    let color = if face == font::REGULAR {
        theme::text_secondary()
    } else {
        theme::text_strong()
    };
    c.text(face, size, text, x - width / 2.0, y, color);
}

fn label(c: &mut Canvas, size: f32, text: &str, x: f32, y: f32, h: f32, color: u32) {
    let line = c.line_height(font::SEMIBOLD, size);
    c.text(
        font::SEMIBOLD,
        size,
        text,
        x,
        y + (h - line) / 2.0,
        color,
    );
}
