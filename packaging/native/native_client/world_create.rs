use super::{
    common::wrap,
    scroll::Scroll,
    servers_view::tr,
    textfield::TextField,
    ui::{self, Ui},
};
use crate::native_ui::{Canvas, font, icons, theme};
use horizon_client::title::{DIFFICULTIES, Mode};

#[derive(Clone, Copy, PartialEq, Eq)]
enum GameMode {
    Survival,
    Hardcore,
    Creative,
}

impl GameMode {
    fn label(self) -> String {
        match self {
            Self::Survival => tr("selectWorld.gameMode.survival", "Survival"),
            Self::Hardcore => tr("selectWorld.gameMode.hardcore", "Hardcore"),
            Self::Creative => tr("selectWorld.gameMode.creative", "Creative"),
        }
    }

    fn summary(self) -> (u32, String) {
        match self {
            Self::Survival => (
                theme::I_COMPASS,
                tr(
                    "native.world.survival_hint",
                    "Gather resources, build a shelter, and explore at your own pace.",
                ),
            ),
            Self::Hardcore => (
                theme::I_HEART_PULSE,
                tr(
                    "native.world.hardcore_hint",
                    "Difficulty is locked to Hard. A death ends your run.",
                ),
            ),
            Self::Creative => (
                theme::I_GRID,
                tr(
                    "native.world.creative_hint",
                    "Build freely with unlimited blocks and flight.",
                ),
            ),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Submit {
    Create,
    Cancel,
    Vanilla,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Draft {
    name: String,
    seed: String,
    mode: GameMode,
    difficulty: usize,
    commands: Option<bool>,
    structures: bool,
    chest: bool,
}

impl Draft {
    fn read(mode: &Mode) -> Option<Self> {
        let Mode::Create {
            name,
            seed,
            creative,
            options,
            ..
        } = mode
        else {
            return None;
        };
        Some(Self {
            name: name.clone(),
            seed: seed.clone(),
            mode: if options.hardcore {
                GameMode::Hardcore
            } else if *creative {
                GameMode::Creative
            } else {
                GameMode::Survival
            },
            difficulty: options.difficulty,
            commands: options.commands,
            structures: options.structures,
            chest: options.bonus_chest,
        })
    }

    pub(super) fn apply(self, mode: &mut Mode) {
        if let Mode::Create {
            name,
            seed,
            creative,
            options,
            ..
        } = mode
        {
            let world_name = self.name.trim();
            *name = if world_name.is_empty() {
                tr("selectWorld.newWorld", "New World")
            } else {
                world_name.to_owned()
            };
            *seed = self.seed;
            *creative = self.mode == GameMode::Creative;
            options.hardcore = self.mode == GameMode::Hardcore;
            options.difficulty = self.difficulty;
            options.commands = self.commands;
            options.structures = self.structures;
            options.bonus_chest = self.chest;
        }
    }
}

pub(super) struct WorldCreate {
    pub classic: bool,
    draft: Option<Draft>,
    name: TextField,
    seed: TextField,
    scroll: Scroll,
}

impl Default for WorldCreate {
    fn default() -> Self {
        let mut name = TextField::new("world:name");
        let mut seed = TextField::new("world:seed");
        name.max_length = 100;
        seed.max_length = 128;
        Self {
            classic: false,
            draft: None,
            name,
            seed,
            scroll: Scroll::new("native-world"),
        }
    }
}

impl WorldCreate {
    pub(super) fn closed(&mut self, reset_classic: bool) {
        self.draft = None;
        if reset_classic {
            self.classic = false;
        }
    }

    pub(super) fn draw(
        &mut self,
        ui: &mut Ui,
        c: &mut Canvas,
        mode: &Mode,
    ) -> Option<(Submit, Draft)> {
        if self.draft.is_none() {
            let draft = Draft::read(mode)?;
            self.name.set(&draft.name);
            self.seed.set(&draft.seed);
            self.scroll.reset();
            ui.focus = None;
            self.draft = Some(draft);
        }
        let draft = self.draft.as_mut()?;
        let (w, h) = (c.width(), c.height());
        let x = (w * 0.035).clamp(12.0, 42.0);
        let width = w - 2.0 * x;
        let ink = theme::on_color(theme::page());
        c.fill(0.0, 0.0, w, h, theme::page());
        c.icon(
            icons::for_module("watermark", u32::MAX),
            29.0,
            x + 14.5,
            33.5,
            ink,
        );
        let heading = tr("native.world.create", "Create world");
        let classic = tr("native.screens.vanilla", "Vanilla screen");
        let compact = width < 410.0;
        let vanilla_w = if compact { 46.0 } else { 162.0 };
        let title = c.ellipsize(font::BOLD, 24.0, &heading, width - vanilla_w - 54.0);
        c.text(font::BOLD, 24.0, &title, x + 42.0, 19.0, ink);
        let vanilla = ui.button(
            c,
            "world:vanilla",
            x + width - vanilla_w,
            13.0,
            vanilla_w,
            44.0,
            if compact { "" } else { &classic },
            theme::I_LIST,
            ui::BTN_GHOST,
        );
        if compact && ui.hover(c, x + width - vanilla_w, 13.0, vanilla_w, 44.0) {
            ui.tip(&classic);
        }
        c.fill(x, 68.0, width, 1.0, theme::hairline());

        let region_y = 82.0;
        let footer = h - 61.0;
        let viewport = (footer - region_y - 18.0).max(20.0);
        let off = self.scroll.begin(ui, c, x, region_y, width, viewport);
        let detail = if width >= 740.0 {
            (width * 0.27).min(320.0)
        } else {
            0.0
        };
        let form = if detail > 0.0 {
            width - detail - 16.0
        } else {
            width - 8.0
        };
        let pad = if width >= 520.0 { 22.0 } else { 14.0 };
        let available = form - 2.0 * pad;
        let stacked = available < 440.0;
        let hardcore = draft.mode == GameMode::Hardcore;
        let fields = if stacked { 168.0 } else { 89.0 };
        let difficulty = if hardcore {
            0.0
        } else if stacked {
            126.0
        } else {
            78.0
        };
        let options = if stacked && !hardcore { 126.0 } else { 78.0 };
        let panel_y = region_y - off;
        let height = pad + fields + 78.0 + difficulty + options;
        c.round(x, panel_y, form, height, 14.0, theme::surface());
        c.outline(x, panel_y, form, height, 14.0, 1.0, theme::hairline());
        let (fx, fy) = (x + pad, panel_y + pad);
        let field_w = if stacked {
            available
        } else {
            (available - 16.0) / 2.0
        };
        let (sx, sy) = if stacked {
            (fx, fy + 79.0)
        } else {
            (fx + field_w + 16.0, fy)
        };
        let hint = tr("selectWorld.newWorld", "New World");
        label(c, fx, fy, "selectWorld.enterName", "World name");
        let enter = self
            .name
            .draw(ui, c, fx, fy + 23.0, field_w, 46.0, &hint, 15.0);
        label(c, sx, sy, "selectWorld.enterSeed", "Seed");
        let random = tr("native.world.random_seed", "Random seed");
        let enter_seed = self
            .seed
            .draw(ui, c, sx, sy + 23.0, field_w, 46.0, &random, 15.0);

        let mut y = fy + fields;
        label(c, fx, y, "selectWorld.gameMode", "Game mode");
        let third = (available - 16.0) / 3.0;
        for (i, mode) in [GameMode::Survival, GameMode::Hardcore, GameMode::Creative]
            .into_iter()
            .enumerate()
        {
            if choice(
                ui,
                c,
                &format!("world:mode:{i}"),
                [fx + i as f32 * (third + 8.0), y + 22.0, third],
                &mode.label(),
                draft.mode == mode,
            ) && draft.mode != mode
            {
                draft.mode = mode;
                draft.commands = None;
            }
        }
        y += 78.0;
        if !hardcore {
            label(c, fx, y, "options.difficulty", "Difficulty");
            let columns = if stacked { 2 } else { 4 };
            let dw = (available - (columns - 1) as f32 * 8.0) / columns as f32;
            for (i, key) in DIFFICULTIES.iter().enumerate() {
                let name = ["Peaceful", "Easy", "Normal", "Hard"][i];
                let text = tr(&format!("options.difficulty.{key}"), name);
                if choice(
                    ui,
                    c,
                    &format!("world:difficulty:{i}"),
                    [
                        fx + (i % columns) as f32 * (dw + 8.0),
                        y + 22.0 + (i / columns) as f32 * 48.0,
                        dw,
                    ],
                    &text,
                    draft.difficulty == i,
                ) {
                    draft.difficulty = i;
                }
            }
        }
        y += difficulty;
        label(c, fx, y, "options.worldOptions.title", "World options");
        y += 22.0;
        let ow = if stacked {
            (available - 8.0) / 2.0
        } else {
            third
        };
        let structures = if draft.structures {
            tr("native.world.structures_on", "Structures on")
        } else {
            tr("native.world.structures_off", "Structures off")
        };
        if choice(
            ui,
            c,
            "world:structures",
            [fx, y, ow],
            &structures,
            draft.structures,
        ) {
            draft.structures = !draft.structures;
        }
        if !hardcore {
            let chest = if draft.chest {
                tr("native.world.chest_on", "Bonus chest on")
            } else {
                tr("native.world.chest_off", "Bonus chest off")
            };
            if choice(
                ui,
                c,
                "world:chest",
                [fx + ow + 8.0, y, ow],
                &chest,
                draft.chest,
            ) {
                draft.chest = !draft.chest;
            }
            let commands = draft.commands.unwrap_or(draft.mode == GameMode::Creative);
            let name = if commands {
                tr("native.world.commands_on", "Commands on")
            } else {
                tr("native.world.commands_off", "Commands off")
            };
            let position = if stacked {
                [fx, y + 48.0, ow]
            } else {
                [fx + 2.0 * (ow + 8.0), y, ow]
            };
            if choice(ui, c, "world:commands", position, &name, commands) {
                draft.commands = Some(!commands);
            }
        }
        if detail > 0.0 {
            self::summary(c, x + form + 16.0, panel_y, detail, draft.mode);
        }
        self.scroll.end(ui, c, height + 4.0);

        c.fill(x, footer - 9.0, width, 1.0, theme::hairline());
        let cancel = ui.button(
            c,
            "world:cancel",
            x,
            footer,
            112.0,
            44.0,
            &tr("gui.cancel", "Cancel"),
            theme::I_CHEVRON_LEFT,
            ui::BTN_GHOST,
        );
        let create = ui.button(
            c,
            "world:create",
            x + width - 162.0,
            footer,
            162.0,
            44.0,
            &heading,
            theme::I_PLAY,
            ui::BTN_PRIMARY,
        );
        let submit = if cancel || ui.key(ui::KEY_ESCAPE) {
            Submit::Cancel
        } else if vanilla {
            Submit::Vanilla
        } else if (create || enter || enter_seed) && !self.name.value().trim().is_empty() {
            Submit::Create
        } else {
            return None;
        };
        draft.name = self.name.value().to_owned();
        draft.seed = self.seed.value().to_owned();
        ui.focus = None;
        Some((submit, draft.clone()))
    }
}

fn label(c: &mut Canvas, x: f32, y: f32, key: &str, fallback: &str) {
    c.text(
        font::SEMIBOLD,
        14.0,
        &tr(key, fallback),
        x,
        y,
        theme::text_strong(),
    );
}

fn choice(
    ui: &mut Ui,
    c: &mut Canvas,
    id: &str,
    [x, y, w]: [f32; 3],
    text: &str,
    selected: bool,
) -> bool {
    let text = c.ellipsize(font::SEMIBOLD, 13.0, text, (w - 12.0).max(0.0));
    ui.button(
        c,
        id,
        x,
        y,
        w,
        43.0,
        &text,
        0,
        if selected {
            ui::BTN_PRIMARY
        } else {
            ui::BTN_GLASS
        },
    )
}

fn summary(c: &mut Canvas, x: f32, y: f32, w: f32, mode: GameMode) {
    let accent = if theme::customized() {
        theme::accent()
    } else {
        0xFFE7E7E7
    };
    let bg = theme::mix(theme::surface(), accent, 0.09);
    let ink = theme::on_color(bg);
    c.round(x, y, w, 168.0, 14.0, bg);
    let (icon, hint) = mode.summary();
    c.icon(icon, 26.0, x + 31.0, y + 35.0, ink);
    c.text(font::BOLD, 18.0, &mode.label(), x + 18.0, y + 62.0, ink);
    let text = theme::readable_text(theme::text_secondary(), bg);
    for (i, line) in wrap(c, font::REGULAR, 13.0, &hint, w - 36.0)
        .iter()
        .enumerate()
    {
        c.text(
            font::REGULAR,
            13.0,
            line,
            x + 18.0,
            y + 91.0 + i as f32 * 18.0,
            text,
        );
    }
}
