use super::super::{
    net,
    servers_view::tr,
    textfield::TextField,
    ui::{self, Ui},
};
use horizon_client::native_marks::NameStyle;
use horizon_client::native_ui::{Canvas, font, theme};
use serde_json::{Value, json};
use std::sync::mpsc::{self, Receiver, TryRecvError};

const COLORS: [Option<&str>; 9] = [
    None,
    Some("#FFFFFF"),
    Some("#FF5555"),
    Some("#FFAA00"),
    Some("#FFFF55"),
    Some("#55FF55"),
    Some("#55FFFF"),
    Some("#5555FF"),
    Some("#FF55FF"),
];
const ICONS: [Option<&str>; 7] = [
    None,
    Some("star"),
    Some("sparkle"),
    Some("heart"),
    Some("diamond"),
    Some("music"),
    Some("club"),
];

#[derive(Default)]
enum Access {
    #[default]
    Unknown,
    Inactive,
    Active(String),
}

pub(super) struct Editor {
    generation: Option<u64>,
    access: Access,
    pending: Option<Receiver<Result<Value, net::HttpError>>>,
    nickname: TextField,
    color: usize,
    icon: usize,
    notice: Option<String>,
}

impl Editor {
    pub fn new() -> Self {
        let mut nickname = TextField::new("settings:name-style:nickname");
        nickname.max_length = 24;
        Self {
            generation: None,
            access: Access::Unknown,
            pending: None,
            nickname,
            color: 0,
            icon: 0,
            notice: None,
        }
    }

    pub fn close_input(&mut self, ui: &mut Ui) -> bool {
        if self.nickname.focused(ui) {
            ui.focus = None;
            return true;
        }
        false
    }

    fn send(&mut self, body: Value) {
        let Some(ticket) = net::ticket() else { return };
        let api = net::api();
        if self.generation != Some(net::generation()) || !net::api_allowed(&api) {
            return;
        }
        let url = format!("{}/v1/social/relay/op", api.trim_end_matches('/'));
        let (tx, rx) = mpsc::channel();
        if std::thread::Builder::new()
            .name("Native name style".into())
            .spawn(move || {
                let _ = tx.send(net::post_json(&url, Some(&ticket), &body));
            })
            .is_ok()
        {
            self.pending = Some(rx);
            self.notice = None;
        } else {
            self.notice = Some(tr(
                "native.plus.styleUnavailable",
                "Could not load or save your name style.",
            ));
        }
    }

    fn poll(&mut self) {
        let Some(request) = &self.pending else { return };
        let result = match request.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(net::HttpError::Other(String::new())),
        };
        self.pending = None;
        match result {
            Ok(result) => {
                let profile = if matches!(self.access, Access::Unknown) {
                    let me = &result["result"]["me"];
                    if !me["plus"].is_object() {
                        self.access = Access::Inactive;
                        return;
                    }
                    self.access = Access::Active(me["username"].as_str().unwrap_or("").to_owned());
                    &me["plus"]
                } else {
                    self.notice = Some(tr("native.plus.styleSaved", "Name style saved"));
                    &result["result"]["profile"]
                };
                self.nickname
                    .set(profile["nickname"].as_str().unwrap_or(""));
                self.color = COLORS
                    .iter()
                    .position(|color| *color == profile["color"].as_str())
                    .unwrap_or(0);
                self.icon = ICONS
                    .iter()
                    .position(|icon| *icon == profile["icon"].as_str())
                    .unwrap_or(0);
            }
            Err(error) => {
                self.notice = Some(match error {
                    net::HttpError::Status(_, Some(message)) => message,
                    _ => tr(
                        "native.plus.styleUnavailable",
                        "Could not load or save your name style.",
                    ),
                });
            }
        }
    }

    pub fn prepare(&mut self) -> f32 {
        let generation = net::generation();
        if self.generation != Some(generation) {
            *self = Self::new();
            self.generation = Some(generation);
        }
        self.poll();
        if net::signed_in()
            && matches!(self.access, Access::Unknown)
            && self.pending.is_none()
            && self.notice.is_none()
        {
            self.send(json!({ "op": "snapshot" }));
        }
        if matches!(self.access, Access::Active(_)) && net::signed_in() {
            333.0
        } else {
            124.0
        }
    }

    pub fn draw(&mut self, ui: &mut Ui, c: &mut Canvas, [x, y, w]: [f32; 3]) {
        if !net::signed_in() || !matches!(self.access, Access::Active(_)) {
            let message = if !net::signed_in() {
                tr(
                    "native.plus.signIn",
                    "Sign in to edit your Native+ name style.",
                )
            } else if self.pending.is_some() {
                tr("native.plus.loading", "Loading name style…")
            } else {
                self.notice.clone().unwrap_or_else(|| {
                    tr(
                        "native.plus.required",
                        "Native+ is required for name styling.",
                    )
                })
            };
            let text = c.ellipsize(font::REGULAR, 12.0, &message, w);
            c.text(font::REGULAR, 12.0, &text, x, y, theme::text_secondary());
            if self.pending.is_none() && net::signed_in() {
                let refresh = tr("gui.refresh", "Refresh");
                if ui.button(
                    c,
                    "settings:name-style:retry",
                    x,
                    y + 23.0,
                    100.0,
                    27.0,
                    &refresh,
                    theme::I_REFRESH,
                    ui::BTN_GHOST,
                ) {
                    self.access = Access::Unknown;
                    self.send(json!({ "op": "snapshot" }));
                }
            }
            return;
        }
        let Access::Active(username) = &self.access else {
            return;
        };
        let label = tr("native.plus.nickname", "Nickname");
        c.text(font::MEDIUM, 11.5, &label, x, y, theme::text_secondary());
        let enter = self
            .nickname
            .draw(ui, c, x, y + 20.0, w, 34.0, username, 13.0);
        let swatch = ((w - 8.0 * 4.0) / 9.0).clamp(12.0, 31.0);
        let label = tr("native.plus.nameColor", "Name color");
        c.text(
            font::MEDIUM,
            11.5,
            &label,
            x,
            y + 64.0,
            theme::text_secondary(),
        );
        let default_color = tr("native.plus.defaultColor", "Default");
        for (i, color) in COLORS.iter().enumerate() {
            let bx = x + (swatch + 4.0) * i as f32;
            let by = y + 83.0;
            if swatch_button(
                ui,
                c,
                &format!("settings:name-style:color:{i}"),
                [bx, by, swatch],
                i == self.color,
                color.unwrap_or(&default_color),
            ) {
                self.color = i;
            }
            if let Some(color) = color.and_then(|color| u32::from_str_radix(&color[1..], 16).ok()) {
                c.circle(bx + swatch / 2.0, by + 14.0, 5.5, 0xFF000000 | color);
            } else {
                c.icon(
                    theme::I_RESET,
                    13.0,
                    bx + swatch / 2.0,
                    by + 14.0,
                    theme::text_strong(),
                );
            }
        }
        let label = tr("native.plus.nameIcon", "Name icon");
        c.text(
            font::MEDIUM,
            11.5,
            &label,
            x,
            y + 121.0,
            theme::text_secondary(),
        );
        let no_icon = tr("native.plus.noIcon", "None");
        for (i, icon) in ICONS.iter().enumerate() {
            let bx = x + (swatch + 4.0) * i as f32;
            let by = y + 140.0;
            if swatch_button(
                ui,
                c,
                &format!("settings:name-style:icon:{i}"),
                [bx, by, swatch],
                i == self.icon,
                icon.unwrap_or(&no_icon),
            ) {
                self.icon = i;
            }
            if let Some(style) = NameStyle::read(&json!({"icon": icon})) {
                let symbol = style.label("");
                let symbol = symbol.trim();
                let tw = c.text_width(font::MEDIUM, 14.0, symbol);
                c.text(
                    font::MEDIUM,
                    14.0,
                    symbol,
                    bx + (swatch - tw) / 2.0,
                    by + 4.0,
                    theme::text_strong(),
                );
            } else {
                c.icon(
                    theme::I_RESET,
                    13.0,
                    bx + swatch / 2.0,
                    by + 14.0,
                    theme::text_strong(),
                );
            }
        }
        let name = self.nickname.value();
        let profile = json!({ "nickname": name.trim(), "color": COLORS[self.color], "icon": ICONS[self.icon] });
        let preview = NameStyle::read(&profile);
        let label = preview
            .as_ref()
            .map_or_else(|| username.clone(), |style| style.label(username));
        let ink = preview
            .and_then(|style| style.color())
            .map_or(theme::text_strong(), |rgb| theme::readable_text(0xFF000000 | rgb, theme::panel_hover()));
        c.round(x, y + 178.0, w, 32.0, 8.0, theme::panel_hover());
        let label = c.ellipsize(font::SEMIBOLD, 13.0, &label, w - 24.0);
        c.text(font::SEMIBOLD, 13.0, &label, x + 12.0, y + 185.0, ink);

        let saving = self.pending.is_some();
        let save = if saving {
            tr("native.plus.saving", "Saving…")
        } else {
            tr("native.plus.save", "Save name style")
        };
        let bw = 146.0f32.min(w);
        let clicked = ui.button(
            c,
            "settings:name-style:save",
            x,
            y + 220.0,
            bw,
            30.0,
            &save,
            0,
            ui::BTN_PRIMARY,
        );
        if !saving && (clicked || enter) {
            self.send(json!({ "op": "plus-profile", "profile": profile }));
        }
        if let Some(notice) = &self.notice {
            let text = c.ellipsize(font::REGULAR, 11.0, notice, w);
            c.text(
                font::REGULAR,
                11.0,
                &text,
                x,
                y + 255.0,
                theme::text_secondary(),
            );
        }
    }
}

fn swatch_button(
    ui: &mut Ui,
    c: &mut Canvas,
    id: &str,
    [x, y, w]: [f32; 3],
    selected: bool,
    label: &str,
) -> bool {
    c.round(x, y, w, 28.0, 6.0, theme::panel_hover());
    c.outline(
        x,
        y,
        w,
        28.0,
        6.0,
        1.0,
        if selected {
            theme::accent()
        } else {
            theme::hairline()
        },
    );
    if ui.hover(c, x, y, w, 28.0) {
        ui.tip(label);
    }
    ui.clicked(c, id, x, y, w, 28.0)
}
