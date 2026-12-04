use super::{avatars, common::badge, servers_view::tr, ui::Ui};
use crate::native_ui::{Canvas, font, icons, theme};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PauseAction {
    #[default]
    None,
    Resume,
    Advancements,
    Stats,
    Options,
    WorldOptions,
    Leave,
    Relay,
    Menu,
    Cosmetics,
    Screenshots,
    Settings,
}

#[derive(Clone, Debug, Default)]
pub struct PauseInfo {
    pub single: bool,
    pub unread: i32,
    pub player: String,
}

#[derive(Default)]
pub struct PauseView;

impl PauseView {
    pub fn opened(&mut self, ui: &mut Ui) {
        ui.set_anim("pause#in", 0.0);
    }

    pub fn draw(&mut self, ui: &mut Ui, c: &mut Canvas, info: &PauseInfo) -> PauseAction {
        use PauseAction as A;
        let (w, h) = (c.width(), c.height());
        let entrance = ui.anim("pause#in", 1.0, 9.0);
        c.fill(0.0, 0.0, w, h, theme::alpha(0x73000000, entrance));
        c.gradient_v(0.0, 0.0, w, h * 0.35, theme::alpha(0x80000000, entrance), 0);
        c.gradient_v(
            0.0,
            h * 0.6,
            w,
            h * 0.4,
            0,
            theme::alpha(0x99000000, entrance),
        );

        let gap = 8.0;
        let width = (w - 40.0).min(530.0f32.max(w * 0.55)).max(1.0);
        let row_h = ((h - 150.0) / 5.0 - gap).clamp(23.0, 50.0);
        let compact = h < 360.0;
        let header = if compact { 52.0 } else { 88.0 };
        let block = header + 5.0 * (row_h + gap) + 12.0;
        let top = ((h - block) / 2.0).max(if compact { 13.0 } else { 27.0 });
        let x = (w - width) / 2.0;
        let logo = if compact { 24.0 } else { 40.0 };
        c.push_alpha(rise(entrance, 0));
        c.icon(
            icons::for_module("watermark", u32::MAX),
            logo,
            w / 2.0,
            top + logo / 2.0,
            theme::WHITE,
        );
        let title = tr("menu.game", "Game Menu");
        let tw = c.text_width(font::BOLD, 18.0, &title);
        c.text(
            font::BOLD,
            18.0,
            &title,
            (w - tw) / 2.0,
            top + logo + 8.0,
            theme::WHITE,
        );
        c.pop_alpha();

        let world = if info.single {
            (
                A::WorldOptions,
                "pause:lan",
                tr("options.worldOptions.button", "World Options"),
                theme::I_WIFI,
            )
        } else {
            (
                A::Screenshots,
                "pause:screenshots",
                tr("native.screenshots", "Screenshots"),
                theme::I_MONITOR,
            )
        };
        let resume = (
            A::Resume,
            "pause:resume",
            tr("menu.returnToGame", "Back to Game"),
            theme::I_PLAY,
        );
        let native = [
            (
                A::Menu,
                "pause:menu",
                tr("native.mods.short", "Mods"),
                theme::I_NAV_MODS,
            ),
            (
                A::Cosmetics,
                "pause:wardrobe",
                tr("native.wardrobe", "Wardrobe"),
                theme::I_NAV_LOCKER,
            ),
            (
                A::Relay,
                "pause:relay",
                tr("native.relay", "Relay"),
                theme::I_MESSAGE,
            ),
        ];
        let settings = [
            (
                A::Options,
                "pause:options",
                tr("menu.options", "Options"),
                theme::I_SETTINGS,
            ),
            world,
        ];
        let progress = [
            (
                A::Advancements,
                "pause:adv",
                tr("gui.advancements", "Advancements"),
                theme::I_STAR,
            ),
            (
                A::Stats,
                "pause:stats",
                tr("gui.stats", "Statistics"),
                theme::I_ACTIVITY,
            ),
        ];
        let mut action = A::None;
        let y0 = top + header;
        for (row, entries) in [&[resume][..], &native, &settings, &progress]
            .into_iter()
            .enumerate()
        {
            let item_w = (width - (entries.len() - 1) as f32 * gap) / entries.len() as f32;
            let t = rise(entrance, row + 1);
            let y = y0 + row as f32 * (row_h + gap) + (1.0 - t) * 12.0;
            c.push_alpha(t);
            for (i, (act, id, label, icon)) in entries.iter().enumerate() {
                let xx = x + i as f32 * (item_w + gap);
                if flat(
                    ui,
                    c,
                    id,
                    [xx, y, item_w, row_h],
                    label,
                    *icon,
                    row == 0,
                    true,
                ) {
                    action = *act;
                }
                if *act == A::Relay && info.unread > 0 {
                    badge(c, xx + item_w - 3.0, y + 4.0, info.unread);
                }
            }
            c.pop_alpha();
        }
        let label = if info.single {
            tr("menu.returnToMenu", "Save and Quit to Title")
        } else {
            tr("menu.disconnect", "Disconnect")
        };
        let t = rise(entrance, 5);
        let y = y0 + 4.0 * (row_h + gap) + 6.0 + (1.0 - t) * 12.0;
        let hover = ui.hover(c, x, y, width, row_h);
        let hv = ui.anim_on("pause:leave#hover", hover, 16.0);
        c.push_alpha(t);
        c.round(
            x,
            y,
            width,
            row_h,
            12.0,
            theme::mix(0x33000000, 0x33EF4444, hv),
        );
        c.outline(
            x,
            y,
            width,
            row_h,
            12.0,
            1.0,
            theme::mix(0x1AFFFFFF, 0x66EF4444, hv),
        );
        caption(
            c,
            [x, y, width, row_h],
            &label,
            theme::I_LOG_OUT,
            0xFFFECACA,
            true,
        );
        c.pop_alpha();
        if ui.clicked(c, "pause:leave", x, y, width, row_h) {
            action = A::Leave;
        }

        c.push_alpha(rise(entrance, 0));
        if h >= 320.0 {
            let right = w - 18.0;
            if shortcut(
                ui,
                c,
                "pause:top:settings",
                right - 32.0,
                24.0,
                32.0,
                theme::I_SETTINGS,
                &tr("native.settings", "Native settings"),
            ) {
                action = A::Settings;
            }
            if shortcut(
                ui,
                c,
                "pause:top:relay",
                right - 70.0,
                24.0,
                32.0,
                theme::I_MESSAGE,
                &tr("native.relay", "Relay"),
            ) {
                action = A::Relay;
            }
            if info.unread > 0 {
                badge(c, right - 34.0, 24.0, info.unread);
            }
            if w >= 480.0 {
                let nw = c.text_width(font::SEMIBOLD, 12.5, &info.player);
                let chip = (nw + 52.0).clamp(96.0, 220.0);
                let xx = right - 80.0 - chip;
                c.round(xx, 18.0, chip, 44.0, 12.0, theme::surface());
                c.outline(xx, 18.0, chip, 44.0, 12.0, 1.0, theme::hairline_strong());
                let skin = avatars::own(&info.player);
                avatars::draw(c, skin.as_deref(), xx + 8.0, 26.0, 28.0, 7.0);
                let name = c.ellipsize(font::SEMIBOLD, 12.5, &info.player, chip - 50.0);
                c.text(
                    font::SEMIBOLD,
                    12.5,
                    &name,
                    xx + 44.0,
                    25.0,
                    theme::text_strong(),
                );
                let signed = super::net::signed_in();
                c.circle(
                    xx + 47.0,
                    49.0,
                    3.0,
                    if signed {
                        theme::ONLINE
                    } else {
                        theme::text_muted()
                    },
                );
                let status = if signed {
                    tr("native.account.native", "Native")
                } else {
                    tr("native.account.guest", "Guest")
                };
                c.text(
                    font::REGULAR,
                    10.5,
                    &status,
                    xx + 55.0,
                    42.0,
                    theme::text_secondary(),
                );
            }
        }
        c.pop_alpha();
        action
    }
}

pub(super) fn rise(progress: f32, row: usize) -> f32 {
    let t = (progress * 1.25 - row as f32 * 0.055).clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn flat(
    ui: &mut Ui,
    c: &mut Canvas,
    id: &str,
    rect: [f32; 4],
    label: &str,
    icon: u32,
    primary: bool,
    centered: bool,
) -> bool {
    let [x, y, w, h] = rect;
    let over = ui.hover(c, x, y, w, h);
    let hv = ui.anim_on(&format!("{id}#h"), over, 16.0);
    let pr = ui.anim_on(&format!("{id}#p"), ui.is_pressing(id), 22.0);
    let (bg, fg) = if primary {
        let accent = if theme::customized() {
            theme::accent()
        } else {
            0xFFE7E7E7
        };
        let bg = theme::mix(accent, theme::surface(), pr * 0.16 + hv * 0.06);
        (bg, theme::on_color(bg))
    } else {
        (
            theme::mix(
                theme::mix(
                    theme::alpha(theme::surface(), 0.89),
                    theme::panel_hover(),
                    hv,
                ),
                theme::panel_pressed(),
                pr,
            ),
            theme::text_strong(),
        )
    };
    let r = 12.0f32.min(h / 2.0);
    c.round(x, y, w, h, r, bg);
    if !primary {
        c.outline(
            x,
            y,
            w,
            h,
            r,
            1.0,
            theme::mix(theme::hairline(), theme::border_hover(), hv),
        );
    }
    caption(c, rect, label, icon, fg, centered);
    ui.clicked(c, id, x, y, w, h)
}

fn caption(
    c: &mut Canvas,
    [x, y, w, h]: [f32; 4],
    label: &str,
    icon: u32,
    color: u32,
    centered: bool,
) {
    let size = if h >= 46.0 { 14.5 } else { 13.0 };
    let icon = if w >= 82.0 { icon } else { 0 };
    let left = if icon != 0 { 22.0 } else { 0.0 };
    let text = c.ellipsize(
        font::SEMIBOLD,
        size,
        label,
        (w - 16.0 - if centered { left * 2.0 } else { left }).max(0.0),
    );
    let tw = c.text_width(font::SEMIBOLD, size, &text);
    let tx = x + (w - tw) / 2.0;
    if icon != 0 {
        c.icon(
            icon,
            size + 2.0,
            if centered { x + 17.0 } else { tx - 3.0 },
            y + h / 2.0,
            color,
        );
    }
    let lh = c.line_height(font::SEMIBOLD, size);
    c.text(
        font::SEMIBOLD,
        size,
        &text,
        tx + if centered { 0.0 } else { left / 2.0 },
        y + (h - lh) / 2.0,
        color,
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn shortcut(
    ui: &mut Ui,
    c: &mut Canvas,
    id: &str,
    x: f32,
    y: f32,
    size: f32,
    icon: u32,
    tip: &str,
) -> bool {
    let over = ui.hover(c, x, y, size, size);
    let hv = ui.anim_on(&format!("{id}#h"), over, 16.0);
    c.round(
        x,
        y,
        size,
        size,
        10.0,
        theme::mix(0x9E0E0F13, 0xD91B1C22, hv),
    );
    c.outline(
        x,
        y,
        size,
        size,
        10.0,
        1.0,
        theme::mix(0x1AFFFFFF, 0x33FFFFFF, hv),
    );
    c.icon(
        icon,
        15.0,
        x + size / 2.0,
        y + size / 2.0,
        theme::mix(0xFFD4D4D8, theme::WHITE, hv),
    );
    if over {
        ui.tip(tip);
    }
    ui.clicked(c, id, x, y, size, size)
}
