//! Placement and texture presentation only. No source bytes, image decoders or GPU device.
use egui::{Color32, Rect, TextureId, Ui, pos2, vec2};
use lightcraft_workspace_api::{DisplayMode, PhotoRef, PrecisionRequest, Thumbnail};

/// The navigator uses the existing thumbnail texture even when a grid is hidden.
pub fn navigator(ui: &mut Ui, photo: PhotoRef, texture: impl FnOnce(Thumbnail) -> Option<(TextureId, [usize; 2])>) -> Option<Rect> {
    let h = (ui.available_width() * 0.62).clamp(72., 172.).min(ui.available_height() * 0.26);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h + 6.), egui::Sense::hover());
    let (id, [w, h]) = texture(Thumbnail { photo, long_edge: 256 })?;
    if w == 0 || h == 0 || !r.shrink(3.).is_positive() {
        return None;
    }
    let size = vec2(w as f32, h as f32);
    let scale = (r.shrink(3.).size() / size).min_elem();
    let frame = Rect::from_center_size(r.center(), size * scale);
    ui.painter().image(id, frame, Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)), Color32::WHITE);
    Some(frame)
}

#[derive(Clone, Copy, Debug)]
pub struct Target {
    pub request: PrecisionRequest,
    /// The Metal layer uses normalized window coordinates, not the image's pixels.
    pub rect: [f64; 4],
}

/// The regular canvas stays underneath a native preview. A hidden or invalid
/// target must clear the old one before the next presentation.
pub fn precision_target(photo: PhotoRef, mode: DisplayMode, ctx: &egui::Context, image: Rect, clip: Rect) -> Option<Target> {
    let screen = ctx.content_rect();
    let area = image.intersect(clip).intersect(screen);
    let scale = ctx.pixels_per_point();
    if mode == DisplayMode::Standard || !area.is_positive() || !area.is_finite() || !image.is_finite() || !screen.is_positive() || !screen.is_finite()
    {
        return None;
    }
    let size = |f: f32| (f * scale).round().max(1.0) as usize;
    let (w, h) = (size(image.width()), size(image.height()));
    let x = (((area.left() - image.left()) * scale).round() as usize).min(w - 1);
    let y = (((area.top() - image.top()) * scale).round() as usize).min(h - 1);
    let extent = [size(area.width()).min(w - x), size(area.height()).min(h - y)];
    let request = PrecisionRequest { photo, mode, size: [w, h], origin: [x, y], extent };
    let rect = [
        (area.left() - screen.left()) / screen.width(),
        (area.top() - screen.top()) / screen.height(),
        area.width() / screen.width(),
        area.height() / screen.height(),
    ]
    .map(f64::from);
    Some(Target { request, rect })
}

#[derive(Default)]
pub struct Canvas {
    pub available: bool,
    pub hdr_disabled: bool,
    pub requested: DisplayMode,
    pub presented: DisplayMode,
    pub headroom: Option<f32>,
    pub reason: Option<String>,
    pub target: Option<Target>,
}

impl Canvas {
    pub fn set_mode(&mut self, mode: DisplayMode, enabled: Option<bool>) -> Result<(), String> {
        let on = enabled.unwrap_or(self.requested != mode);
        if !on && self.requested != mode {
            return Ok(());
        }
        if on && mode == DisplayMode::Hdr && self.hdr_disabled {
            return Err("HDR display is switched off".into());
        }
        if on && !self.available {
            return Err("Native high-precision display is unavailable in this window".into());
        }
        self.requested = if on { mode } else { DisplayMode::Standard };
        self.target = None;
        self.presented = DisplayMode::Standard;
        self.reason = on.then(|| "Waiting for the single-photo preview".into());
        self.headroom = None;
        Ok(())
    }

    pub fn place(&mut self, photo: PhotoRef, ctx: &egui::Context, image: egui::Rect, clip: egui::Rect) {
        self.target = precision_target(photo, self.requested, ctx, image, clip);
    }
}
