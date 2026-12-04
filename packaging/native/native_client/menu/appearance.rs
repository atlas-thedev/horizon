use super::super::{
    game_theme::{self, Custom, PRESETS, Preference},
    servers_view::tr,
    textfield::TextField,
    ui::{self, Ui},
    uiconfig::UiConfig,
    widgets::Widgets,
};
use horizon_client::native_ui::{Canvas, font, theme};

pub(super) struct Editor {
    custom_open: bool,
    fields: [TextField; 5],
    invalid: bool,
}

impl Editor {
    pub fn new() -> Self {
        let fields = std::array::from_fn(|i| {
            let mut field = TextField::new(&format!("theme:color:{i}"));
            field.max_length = 7;
            field
        });
        Self {
            custom_open: false,
            fields,
            invalid: false,
        }
    }

    pub fn close_input(&mut self, ui: &mut Ui) -> bool {
        if self.fields.iter().any(|field| field.focused(ui)) {
            ui.focus = None;
            return true;
        }
        false
    }

    pub fn height(&self, w: f32) -> f32 {
        let inner = (w - 36.0).max(160.0);
        let columns = (((inner + 8.0) / 140.0) as usize).max(2);
        let rows = PRESETS.len().div_ceil(columns);
        156.0 + rows as f32 * 52.0 + if self.custom_open { 164.0 } else { 0.0 }
    }

    pub fn draw(&mut self, ui: &mut Ui, c: &mut Canvas, cfg: &mut UiConfig, [x, y, w]: [f32; 3]) {
        let mut preference = cfg.game_theme.clone().unwrap_or_default();
        let inner = w;
        let mode_ids = ["system", "dark", "light"];
        let sys_l = tr("native.theme.system", "System");
        let dark_l = tr("native.theme.dark", "Dark");
        let light_l = tr("native.theme.light", "Light");
        let modes = [sys_l.as_str(), dark_l.as_str(), light_l.as_str()];
        let mode = mode_ids.iter().position(|id| *id == preference.mode).unwrap_or(0);
        let selected_mode = Widgets::segmented(ui, c, "theme:mode", x, y, inner.min(272.0), 34.0, &modes, mode);
        if selected_mode != mode {
            preference.mode = mode_ids[selected_mode].into();
            game_theme::choose(cfg, preference.clone());
        }

        let columns = (((inner + 8.0) / 140.0) as usize).max(2);
        let rows = PRESETS.len().div_ceil(columns);
        let item_w = (inner - (columns - 1) as f32 * 8.0) / columns as f32;
        for (i, (id, title, _)) in PRESETS.iter().enumerate() {
            let bx = x + (i % columns) as f32 * (item_w + 8.0);
            let by = y + 48.0 + (i / columns) as f32 * 52.0;
            let active = *id == preference.preset && preference.custom.is_none();
            if ui.clicked(c, &format!("theme:preset:{id}"), bx, by, item_w, 44.0) {
                preference.preset = (*id).into();
                preference.custom = None;
                game_theme::choose(cfg, preference.clone());
                self.custom_open = false;
                self.invalid = false;
            }
            let [page, surface, accent] = Preference::preview_colors(i, &preference);
            c.round(bx, by, item_w, 44.0, 9.0, if active { theme::panel_pressed() } else { theme::surface() });
            c.outline(bx, by, item_w, 44.0, 9.0, 1.0, if active { theme::accent() } else { theme::hairline() });
            c.round(bx + 8.0, by + 8.0, 29.0, 28.0, 6.0, page);
            c.outline(bx + 8.0, by + 8.0, 29.0, 28.0, 6.0, 1.0, theme::hairline_strong());
            c.round(bx + 12.0, by + 14.0, 21.0, 16.0, 3.0, surface);
            c.circle(bx + 26.0, by + 22.0, 4.0, accent);
            let shown = c.ellipsize(font::SEMIBOLD, 11.5, title, (item_w - 52.0).max(0.0));
            let lh = c.line_height(font::SEMIBOLD, 11.5);
            c.text(font::SEMIBOLD, 11.5, &shown, bx + 45.0, by + (44.0 - lh) / 2.0, theme::text_strong());
        }

        let next = y + 47.0 + rows as f32 * 52.0;
        let btn_label = if self.custom_open {
            tr("native.theme.closeEditor", "Close editor")
        } else {
            tr("native.theme.custom", "Custom colors")
        };
        if ui.button(c, "theme:edit", x, next, inner.min(142.0), 34.0, &btn_label, theme::I_BRUSH, ui::BTN_GLASS) {
            self.custom_open = !self.custom_open;
            self.load_fields(&preference);
            self.invalid = false;
        }
        if cfg.game_theme_dirty {
            let status = c.ellipsize(font::MEDIUM, 10.5, "Syncing appearance\u{2026}", (inner - 155.0).max(0.0));
            c.text(font::MEDIUM, 10.5, &status, x + 155.0, next + 9.0, theme::text_muted());
        }
        if !self.custom_open {
            return;
        }
        let col = (inner - 16.0) / 3.0;
        let labels = [
            tr("native.theme.background", "Background"),
            tr("native.theme.surface", "Surface"),
            tr("native.theme.accent", "Accent"),
            tr("native.theme.border", "Border (optional)"),
            tr("native.theme.glow", "Glow (optional)"),
        ];
        for i in 0..3 {
            let bx = x + i as f32 * (col + 8.0);
            let by = next + 46.0;
            c.text(font::MEDIUM, 11.0, &labels[i], bx, by, theme::text_secondary());
            self.fields[i].draw(ui, c, bx, by + 18.0, col, 32.0, "#000000", 12.0);
        }
        let col2 = (inner - 8.0) / 2.0;
        for i in 3..5 {
            let bx = x + (i - 3) as f32 * (col2 + 8.0);
            let by = next + 102.0;
            c.text(font::MEDIUM, 11.0, &labels[i], bx, by, theme::text_secondary());
            self.fields[i].draw(ui, c, bx, by + 18.0, col2, 30.0, "#RRGGBB", 11.5);
        }
        let apply = tr("native.theme.apply", "Apply");
        let apply_y = next + 158.0;
        if ui.button(c, "theme:apply", x, apply_y, 88.0f32.min(inner), 34.0, &apply, theme::I_CHECK, ui::BTN_PRIMARY) {
            if let Some(custom) = self.custom() {
                preference.custom = Some(custom);
                game_theme::choose(cfg, preference);
                self.invalid = false;
            } else {
                self.invalid = true;
            }
        }
        let detail = if self.invalid {
            tr("native.theme.invalid", "Enter colors as #RRGGBB.")
        } else {
            tr("native.theme.autoText", "Text color adjusts automatically.")
        };
        let detail = c.ellipsize(font::MEDIUM, 11.0, &detail, (inner - 105.0).max(0.0));
        c.text(
            font::MEDIUM,
            11.0,
            &detail,
            x + 98.0,
            apply_y + 9.0,
            if self.invalid { theme::DANGER } else { theme::text_muted() },
        );
    }

    fn load_fields(&mut self, preference: &Preference) {
        let palette = preference.palette();
        self.fields[0].set(&game_theme::hex_text(palette.page));
        self.fields[1].set(&game_theme::hex_text(palette.surface));
        self.fields[2].set(&game_theme::hex_text(palette.accent));
        self.fields[3].set(
            preference
                .custom
                .as_ref()
                .and_then(|custom| custom.border.as_deref())
                .unwrap_or(""),
        );
        self.fields[4].set(
            preference
                .custom
                .as_ref()
                .and_then(|custom| custom.glow.as_deref())
                .unwrap_or(""),
        );
    }

    fn custom(&self) -> Option<Custom> {
        let [bg, surface, accent, border, glow] = self.fields.each_ref().map(TextField::value);
        game_theme::hex(&bg)?;
        let surface_ink = theme::on_color(game_theme::hex(&surface)?);
        game_theme::hex(&accent)?;
        let optional = |value: String| {
            if value.is_empty() {
                Some(None)
            } else {
                game_theme::hex(&value).map(|_| Some(value))
            }
        };
        Some(Custom {
            bg,
            surface,
            text: game_theme::hex_text(surface_ink),
            accent,
            border: optional(border)?,
            glow: optional(glow)?,
        })
    }
}
