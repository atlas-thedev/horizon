use super::super::{
    game_theme::{self, Custom, PRESETS, Preference},
    servers_view::tr,
    textfield::TextField,
    ui::{self, Ui},
    uiconfig::UiConfig,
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

    pub fn height(&self) -> f32 {
        if self.custom_open { 492.0 } else { 321.0 }
    }

    pub fn draw(&mut self, ui: &mut Ui, c: &mut Canvas, cfg: &mut UiConfig, [x, y, w]: [f32; 3]) {
        let mut preference = cfg.game_theme.clone().unwrap_or_default();
        let mw = (w - 12.0) / 3.0;
        let modes = [
            ("system", tr("native.theme.system", "System")),
            ("light", tr("native.theme.light", "Light")),
            ("dark", tr("native.theme.dark", "Dark")),
        ];
        for (i, (id, label)) in modes.iter().enumerate() {
            let style = if *id == preference.mode {
                ui::BTN_PRIMARY
            } else {
                ui::BTN_GLASS
            };
            if ui.button(
                c,
                &format!("theme:mode:{id}"),
                x + i as f32 * (mw + 6.0),
                y,
                mw,
                28.0,
                label,
                0,
                style,
            ) {
                preference.mode = (*id).into();
                game_theme::choose(cfg, preference.clone());
            }
        }
        let gap = 6.0;
        let pw = (w - 2.0 * gap) / 3.0;
        for (i, (id, title, colors)) in PRESETS.iter().enumerate() {
            let px = x + (i % 3) as f32 * (pw + gap);
            let py = y + 39.0 + (i / 3) as f32 * 36.0;
            let selection = *id == preference.preset && preference.custom.is_none();
            if ui.clicked(c, &format!("theme:preset:{id}"), px, py, pw, 30.0) {
                preference.preset = (*id).into();
                preference.custom = None;
                game_theme::choose(cfg, preference.clone());
            }
            c.round(px, py, pw, 30.0, 7.0, theme::panel_hover());
            c.outline(
                px,
                py,
                pw,
                30.0,
                7.0,
                1.0,
                if selection {
                    theme::accent()
                } else {
                    theme::hairline_strong()
                },
            );
            let tx = if pw >= 86.0 {
                c.circle(px + 12.0, py + 15.0, 5.0, 0xFF000000 | colors[2]);
                24.0
            } else {
                6.0
            };
            let title = c.ellipsize(font::MEDIUM, 11.5, title, pw - tx - 4.0);
            c.text(
                font::MEDIUM,
                11.5,
                &title,
                px + tx,
                py + 8.0,
                theme::text_strong(),
            );
        }
        let customize = tr("native.theme.custom", "Custom colors");
        if ui.button(
            c,
            "theme:custom",
            x,
            y + 225.0,
            w.min(135.0),
            30.0,
            &customize,
            0,
            ui::BTN_GLASS,
        ) {
            self.custom_open = !self.custom_open;
            self.load_fields(&preference);
            self.invalid = false;
        }
        if !self.custom_open {
            return;
        }
        let (fw, top) = ((w - 10.0) / 2.0, y + 268.0);
        let labels = [
            tr("native.theme.background", "Background"),
            tr("native.theme.surface", "Surface"),
            tr("native.theme.accent", "Accent"),
            tr("native.theme.border", "Border (optional)"),
            tr("native.theme.glow", "Glow (optional)"),
        ];
        for (i, field) in self.fields.iter_mut().enumerate() {
            let fx = x + (i % 2) as f32 * (fw + 10.0);
            let fy = top + (i / 2) as f32 * 44.0;
            c.text(
                font::MEDIUM,
                11.0,
                &labels[i],
                fx,
                fy,
                theme::text_secondary(),
            );
            field.draw(ui, c, fx, fy + 15.0, fw, 26.0, "#RRGGBB", 11.5);
        }
        let apply = tr("native.theme.apply", "Apply colors");
        if ui.button(
            c,
            "theme:apply",
            x,
            top + 138.0,
            122.0f32.min(w),
            30.0,
            &apply,
            0,
            ui::BTN_PRIMARY,
        ) {
            if let Some(custom) = self.custom() {
                preference.custom = Some(custom);
                game_theme::choose(cfg, preference);
                self.invalid = false;
            } else {
                self.invalid = true;
            }
        }
        if self.invalid {
            let text = tr(
                "native.theme.invalid",
                "Use six-digit hex colors such as #0a0a0a.",
            );
            let text = c.ellipsize(font::REGULAR, 11.0, &text, w - 134.0);
            c.text(
                font::REGULAR,
                11.0,
                &text,
                x + 134.0,
                top + 146.0,
                theme::text_secondary(),
            );
        }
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
