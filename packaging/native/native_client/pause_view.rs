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

    /// Compact, like the other PvP clients' menus: one narrow column of small buttons in Minecraft's order, Native's
    /// features as a strip of icon buttons under it, and the account small in the top-right corner.
    pub fn draw(&mut self, ui: &mut Ui, c: &mut Canvas, info: &PauseInfo) -> PauseAction {
        use PauseAction as A;
        const COL_W: f32 = 236.0;
        const ROW_H: f32 = 26.0;
        const GAP: f32 = 5.0;
        const ICON: f32 = 30.0;
        const ICON_GAP: f32 = 6.0;
        const HEAD: f32 = 58.0;
        let (w, h) = (c.width(), c.height());
        let entrance = ui.anim("pause#in", 1.0, 10.0);
        c.fill(0.0, 0.0, w, h, theme::alpha(0x66000000, entrance));

        let rows = if info.single { 4 } else { 3 };
        let width = COL_W.min(w - 24.0).max(1.0);
        let block = HEAD + rows as f32 * (ROW_H + GAP) + 8.0 + ROW_H + 14.0 + ICON;
        let top = ((h - block) / 2.0).max(10.0);
        let x = (w - width) / 2.0;

        // the mark and the title
        let logo = 24.0;
        let t0 = rise(entrance, 0);
        c.push_alpha(t0);
        let ly = top + (1.0 - t0) * 8.0;
        c.icon(icons::for_module("watermark", u32::MAX), logo, w / 2.0, ly + logo / 2.0, theme::WHITE);
        let title = tr("menu.game", "Game Menu");
        let tw = c.text_width(font::BOLD, 13.0, &title);
        c.text(font::BOLD, 13.0, &title, (w - tw) / 2.0, ly + logo + 7.0, theme::WHITE);
        c.pop_alpha();

        let mut rows_list: Vec<Vec<(A, &str, String)>> = vec![
            vec![(A::Resume, "pause:resume", tr("menu.returnToGame", "Back to Game"))],
            vec![
                (A::Advancements, "pause:adv", tr("gui.advancements", "Advancements")),
                (A::Stats, "pause:stats", tr("gui.stats", "Statistics")),
            ],
        ];
        if info.single {
            rows_list.push(vec![(A::WorldOptions, "pause:lan", tr("options.worldOptions.button", "World Options"))]);
        }
        rows_list.push(vec![(A::Options, "pause:options", tr("menu.options", "Options..."))]);
        let mut action = A::None;
        let mut y = top + HEAD;
        for (row, entries) in rows_list.iter().enumerate() {
            let item_w = (width - (entries.len() - 1) as f32 * GAP) / entries.len() as f32;
            let t = rise(entrance, row + 1);
            let yy = y + (1.0 - t) * 8.0;
            c.push_alpha(t);
            for (i, (act, id, label)) in entries.iter().enumerate() {
                if small(ui, c, id, [x + i as f32 * (item_w + GAP), yy, item_w, ROW_H], label, row == 0) {
                    action = *act;
                }
            }
            c.pop_alpha();
            y += ROW_H + GAP;
        }

        // leave
        y += 8.0;
        let label = if info.single {
            tr("menu.returnToMenu", "Save and Quit to Title")
        } else {
            tr("menu.disconnect", "Disconnect")
        };
        let t = rise(entrance, rows + 1);
        let yy = y + (1.0 - t) * 8.0;
        let hover = ui.hover(c, x, yy, width, ROW_H);
        let hv = ui.anim_on("pause:leave#hover", hover, 18.0);
        c.push_alpha(t);
        c.round(x, yy, width, ROW_H, 6.0, theme::mix(0x990E0F13, 0x40EF4444, hv));
        c.outline(x, yy, width, ROW_H, 6.0, 1.0, theme::mix(0x1AFFFFFF, 0x80EF4444, hv));
        centered(c, [x, yy, width, ROW_H], &label, theme::mix(0xFFFCA5A5, 0xFFFECACA, hv));
        c.pop_alpha();
        if ui.clicked(c, "pause:leave", x, yy, width, ROW_H) {
            action = A::Leave;
        }
        y += ROW_H + 14.0;

        // Native's own features: one strip of small icon buttons
        let t = rise(entrance, rows + 2);
        c.push_alpha(t);
        let sy = y + (1.0 - t) * 8.0;
        let strip = 5.0 * ICON + 4.0 * ICON_GAP;
        let mut sx = (w - strip) / 2.0;
        let features = [
            (A::Menu, "pause:menu", theme::I_NAV_MODS, tr("native.mods.short", "Native mods")),
            (A::Cosmetics, "pause:wardrobe", theme::I_NAV_LOCKER, tr("native.wardrobe", "Wardrobe")),
            (A::Relay, "pause:relay", theme::I_MESSAGE, tr("native.relay", "Relay")),
            (A::Screenshots, "pause:screenshots", theme::I_MONITOR, tr("native.screenshots", "Screenshots")),
            (A::Settings, "pause:settings", theme::I_SETTINGS, tr("native.settings", "Native settings")),
        ];
        for (act, id, icon, tip) in features {
            if shortcut(ui, c, id, sx, sy, ICON, icon, &tip) {
                action = act;
            }
            if act == A::Relay && info.unread > 0 {
                badge(c, sx + ICON + 4.0, sy + 2.0, info.unread);
            }
            sx += ICON + ICON_GAP;
        }
        c.pop_alpha();

        // who is playing, small in the corner
        if w >= 360.0 {
            c.push_alpha(t0);
            let (m, ch) = (12.0, 30.0);
            let nw = c.text_width(font::SEMIBOLD, 11.5, &info.player);
            let chip = (nw + 54.0).min(196.0);
            let xx = w - m - chip;
            c.round(xx, m, chip, ch, 8.0, theme::surface());
            c.outline(xx, m, chip, ch, 8.0, 1.0, theme::hairline_strong());
            let skin = avatars::own(&info.player);
            avatars::draw(c, skin.as_deref(), xx + 6.0, m + 5.0, 20.0, 5.0);
            let name = c.ellipsize(font::SEMIBOLD, 11.5, &info.player, chip - 54.0);
            let lh = c.line_height(font::SEMIBOLD, 11.5);
            c.text(font::SEMIBOLD, 11.5, &name, xx + 32.0, m + (ch - lh) / 2.0, theme::text_strong());
            let signed = super::net::signed_in();
            c.circle(xx + chip - 12.0, m + ch / 2.0, 3.0, if signed { theme::ONLINE } else { theme::text_muted() });
            if ui.hover(c, xx, m, chip, ch) {
                ui.tip(&if signed {
                    tr("native.account.signed", "Signed in to Native")
                } else {
                    tr("native.account.guest", "Guest")
                });
            }
            c.pop_alpha();
        }
        action
    }
}

/// A small menu button: dark glass, a hairline, the label centred; the main action in the accent colour.
fn small(ui: &mut Ui, c: &mut Canvas, id: &str, rect: [f32; 4], label: &str, primary: bool) -> bool {
    let [x, y, w, h] = rect;
    let over = ui.hover(c, x, y, w, h);
    let hv = ui.anim_on(&format!("{id}#h"), over, 18.0);
    let pr = ui.anim_on(&format!("{id}#p"), ui.is_pressing(id), 24.0);
    let (bg, fg) = if primary {
        let accent = if theme::customized() { theme::accent() } else { 0xFFE7E7E7 };
        let bg = theme::mix(accent, theme::surface(), pr * 0.18 + hv * 0.08);
        (bg, theme::on_color(bg))
    } else {
        (
            theme::mix(
                theme::mix(theme::alpha(theme::surface(), 0.82), theme::panel_hover(), hv),
                theme::panel_pressed(),
                pr,
            ),
            theme::mix(theme::text(), theme::text_strong(), hv),
        )
    };
    c.round(x, y, w, h, 6.0, bg);
    if !primary {
        c.outline(x, y, w, h, 6.0, 1.0, theme::mix(theme::hairline(), theme::border_hover(), hv));
    }
    centered(c, rect, label, fg);
    ui.clicked(c, id, x, y, w, h)
}

fn centered(c: &mut Canvas, [x, y, w, h]: [f32; 4], label: &str, color: u32) {
    let text = c.ellipsize(font::SEMIBOLD, 12.0, label, (w - 16.0).max(0.0));
    let tw = c.text_width(font::SEMIBOLD, 12.0, &text);
    let lh = c.line_height(font::SEMIBOLD, 12.0);
    c.text(font::SEMIBOLD, 12.0, &text, x + (w - tw) / 2.0, y + (h - lh) / 2.0, color);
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
