use super::{Canvas, icons, theme};

#[derive(Clone, Copy)]
pub struct Mark {
    pub x: f32,
    pub y: f32,
    pub size: f32,
}

impl Mark {
    pub fn center(c: &Canvas) -> Self {
        let framebuffer = [(c.width() * c.scale) as u32, (c.height() * c.scale) as u32];
        let max_size = 92.0 * title_scale(framebuffer) / c.scale;
        Self {
            x: c.width() / 2.0,
            y: c.height() / 2.0,
            size: (c.width().min(c.height()) * 0.21).min(max_size),
        }
    }

    pub fn toward(self, end: Self, progress: f32) -> Self {
        Self {
            x: self.x + (end.x - self.x) * progress,
            y: self.y + (end.y - self.y) * progress,
            size: self.size + (end.size - self.size) * progress,
        }
    }

    pub fn draw(self, c: &mut Canvas, alpha: f32) {
        c.icon(
            icons::for_module("watermark", u32::MAX),
            self.size,
            self.x,
            self.y,
            theme::alpha(theme::on_color(theme::page()), alpha),
        );
    }
}

pub fn reduced_motion() -> bool {
    static REDUCED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *REDUCED.get_or_init(|| {
        std::env::var_os("NATIVE_REDUCED_MOTION").is_some_and(|v| v != "0" && !v.is_empty())
    })
}

pub fn title_scale([w, h]: [u32; 2]) -> f32 {
    (w as f32 / 1280.0).min(h as f32 / 760.0).max(0.75)
}
