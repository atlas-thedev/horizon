use super::{net, uiconfig::UiConfig};
use horizon_client::native_ui::theme::{self, Palette};
use serde::{Deserialize, Serialize};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

pub(super) const PRESETS: [(&str, &str, [u32; 3]); 14] = [
    ("mono", "Monochrome", [0x000000, 0x0A0A0A, 0xE7E7E7]),
    ("oled", "OLED Pitch", [0x000000, 0x050505, 0xFFFFFF]),
    ("paper", "Paper", [0xFCFCFC, 0xFFFFFF, 0x0A0A0A]),
    ("midnight", "Midnight", [0x05070F, 0x0C1020, 0x7C8CFF]),
    ("ocean", "Ocean", [0x04100F, 0x0A1A19, 0x2DD4BF]),
    ("forest", "Forest", [0x060D07, 0x0E1A10, 0x4ADE80]),
    ("crimson", "Crimson", [0x0B0506, 0x170B0D, 0xC72B3D]),
    ("amber", "Amber", [0x0B0803, 0x171108, 0xF59E0B]),
    ("violet", "Violet", [0x09050F, 0x140D1F, 0xA855F7]),
    ("nord", "Nord", [0x1E222A, 0x272C36, 0x88C0D0]),
    ("dracula", "Dracula", [0x191A24, 0x232533, 0xBD93F9]),
    ("catppuccin", "Catppuccin", [0x11111B, 0x1E1E2E, 0xCBA6F7]),
    ("rosepine", "Rosé Pine", [0x191724, 0x222032, 0xEBBCBA]),
    ("cyberpunk", "Cyberpunk", [0x0A0714, 0x151026, 0xF43F5E]),
];

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct Preference {
    pub preset: String,
    pub mode: String,
    pub resolved_mode: String,
    pub custom: Option<Custom>,
    pub updated_at: i64,
}

impl Default for Preference {
    fn default() -> Self {
        Self {
            preset: "mono".into(),
            mode: "system".into(),
            resolved_mode: "dark".into(),
            custom: None,
            updated_at: 0,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Custom {
    pub bg: String,
    pub surface: String,
    pub text: String,
    pub accent: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub glow: Option<String>,
}

pub fn hex(value: &str) -> Option<u32> {
    let digits = value.strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(digits, 16)
        .ok()
        .map(|rgb| 0xFF000000 | rgb)
}

pub fn hex_text(color: u32) -> String {
    format!("#{:06x}", color & 0xFFFFFF)
}

impl Preference {
    pub fn preview_colors(index: usize, preference: &Preference) -> [u32; 3] {
        let mode = if preference.mode == "system" {
            &preference.resolved_mode
        } else {
            &preference.mode
        };
        let resolved = if index == 0 && mode == "light" { 2 } else { index };
        PRESETS[resolved.min(PRESETS.len() - 1)]
            .2
            .map(|color| 0xFF000000 | color)
    }

    pub fn palette(&self) -> Palette {
        let mode = if self.mode == "system" {
            &self.resolved_mode
        } else {
            &self.mode
        };
        let mut preset = PRESETS
            .iter()
            .position(|(id, _, _)| *id == self.preset)
            .unwrap_or(0);
        if preset == 0 && mode == "light" {
            preset = 2;
        }
        let [page, surface, accent] = PRESETS[preset].2.map(|color| 0xFF000000 | color);
        let palette = Palette {
            page,
            surface,
            accent,
            border: None,
        };
        self.custom.as_ref().map_or(palette, |custom| Palette {
            page: hex(&custom.bg).unwrap_or(page),
            surface: hex(&custom.surface).unwrap_or(surface),
            accent: hex(&custom.accent).unwrap_or(accent),
            border: custom.border.as_deref().and_then(hex),
        })
    }
}

struct Request {
    sent: Option<Preference>,
    result: Receiver<Result<Preference, net::HttpError>>,
}

#[derive(Default)]
pub(super) struct Sync {
    generation: Option<u64>,
    request: Option<Request>,
    retry_at: Option<Instant>,
}

impl Sync {
    pub fn tick(&mut self, cfg: &mut UiConfig) {
        let generation = net::generation();
        if self.generation != Some(generation) {
            *self = Self {
                generation: Some(generation),
                ..Self::default()
            };
        }
        let account = net::account().and_then(|account| account.id);
        if let Some(account) = account.as_deref() {
            if cfg
                .game_theme_account
                .as_deref()
                .is_some_and(|id| id != account)
            {
                cfg.game_theme = None;
                cfg.game_theme_dirty = false;
                cfg.game_theme_account = Some(account.into());
                cfg.save();
            }
        }
        if let Some(request) = &self.request {
            match request.result.try_recv() {
                Ok(Ok(remote)) => {
                    if (!cfg.game_theme_dirty || request.sent.as_ref() == cfg.game_theme.as_ref())
                        && (cfg.game_theme.as_ref() != Some(&remote)
                            || cfg.game_theme_account != account
                            || cfg.game_theme_dirty)
                    {
                        cfg.game_theme = Some(remote);
                        cfg.game_theme_account = account.clone();
                        cfg.game_theme_dirty = false;
                        cfg.save();
                    }
                    self.request = None;
                }
                Err(TryRecvError::Empty) => (),
                _ => self.request = None,
            }
        }
        theme::set_palette(Some(
            cfg.game_theme
                .as_ref()
                .map_or_else(|| Preference::default().palette(), Preference::palette),
        ));
        if account.is_none()
            || self.request.is_some()
            || self.retry_at.is_some_and(|at| Instant::now() < at)
        {
            return;
        }
        let Some(ticket) = net::ticket() else { return };
        let api = net::api();
        if net::generation() != generation || !net::api_allowed(&api) {
            return;
        }
        self.retry_at = Some(Instant::now() + Duration::from_secs(8));
        let sent = cfg
            .game_theme_dirty
            .then(|| cfg.game_theme.clone())
            .flatten();
        let send = sent.clone();
        let (tx, result) = mpsc::channel();
        if std::thread::Builder::new()
            .name("Native theme sync".into())
            .spawn(move || {
                let url = format!("{}/v1/mod/theme", api.trim_end_matches('/'));
                let response = match send {
                    Some(preference) => {
                        net::post_json(&url, Some(&ticket), &serde_json::json!(preference))
                    }
                    None => net::get_json(&url, Some(&ticket)),
                }
                .and_then(|value| {
                    serde_json::from_value(value)
                        .map_err(|error| net::HttpError::Other(error.to_string()))
                });
                let _ = tx.send(response);
            })
            .is_ok()
        {
            self.request = Some(Request { sent, result });
        }
    }
}

pub(super) fn choose(cfg: &mut UiConfig, preference: Preference) {
    let was_dirty = cfg.game_theme_dirty;
    let account = net::account().and_then(|account| account.id);
    cfg.game_theme = Some(preference);
    cfg.game_theme_dirty = account.is_some() || was_dirty;
    if account.is_some() {
        cfg.game_theme_account = account;
    }
    cfg.save();
    theme::set_palette(cfg.game_theme.as_ref().map(Preference::palette));
}
