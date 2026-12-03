// Included by ui_theme.rs while the game's resources load. The title screen
// starts its reveal with the same mark, position and background.

fn native_launch_screen(_atlas: &HudAtlas, batch: &mut HudBatch) {
    use crate::native_ui::{
        self,
        brand::{self, Mark},
        theme,
    };

    thread_local! {
        static CANVAS: std::cell::RefCell<native_ui::Canvas> = std::cell::RefCell::new(native_ui::canvas());
    }
    CANVAS.with_borrow_mut(|c| {
        let fb = [
            (batch.width * batch.scale) as u32,
            (batch.height * batch.scale) as u32,
        ];
        c.begin(fb[0], fb[1], brand::title_scale(fb));
        c.fill(0.0, 0.0, c.width(), c.height(), theme::page());
        Mark::center(c).draw(c, 1.0);

        let x = c.width() / 2.0 - 48.0;
        let y = c.height() - (c.height() * 0.08).max(26.0);
        let phase = if brand::reduced_motion() {
            0.5
        } else {
            (0.5 - 0.5 * (native_ui::canvas::clock_ms() * 0.0042).cos()) as f32
        };
        c.round(x, y, 96.0, 3.0, 1.5, theme::hairline_strong());
        c.round(x + phase * 70.0, y, 26.0, 3.0, 1.5, theme::accent());
        c.finish(batch);
    });
}
