//! The independent presentation layer only sees texture handles and geometry.
use egui::{Color32, Rect, TextureId, pos2, vec2};
#[derive(Clone, Copy)]
pub struct Layer {
    pub texture: TextureId,
    pub rect: Rect,
    pub part: Rect,
    pub window: Option<(f64, f64, f64, f64)>,
}

pub fn fit(area: Rect, size: [usize; 2]) -> Rect {
    let [tw, th] = size.map(|n| n.max(1));
    let scale = (area.width() / tw as f32).min(area.height() / th as f32);
    Rect::from_center_size(area.center(), vec2(tw as f32 * scale, th as f32 * scale))
}
pub fn secondary(ui: &egui::Ui, area: Rect, empty: Option<&str>, texture: Option<(TextureId, [usize; 2])>) {
    if let Some(text) = empty {
        ui.painter().text(area.center(), egui::Align2::CENTER_CENTER, text, egui::FontId::proportional(14.), Color32::GRAY);
    } else if let Some((texture, size)) = texture {
        ui.painter().image(texture, fit(area, size), full_uv(), Color32::WHITE);
    }
}
pub fn secondary_size(area: Rect, ppp: f32, limit: usize) -> [usize; 2] {
    [area.width(), area.height()].map(|n| ((n * ppp) as usize).clamp(64, limit.clamp(64, 4096)))
}
/// Draw texture `t` into `r` with `tint`. With a pan and zoom `view`, the `part` of it (texture
/// coordinates) shows that view's window of itself in the same place; the rest is drawn as is.
fn paint(p: &egui::Painter, layer: Layer, tint: Color32) {
    let Layer { texture, rect: r, part, window: view } = layer;
    let Some(v) = view else {
        p.image(texture, r, full_uv(), tint);
        return;
    };
    let at = |u: egui::Pos2| pos2(r.min.x + u.x * r.width(), r.min.y + u.y * r.height());
    let place = Rect::from_min_max(at(part.min), at(part.max));
    for band in outside(r, place) {
        p.with_clip_rect(band).image(texture, r, full_uv(), tint);
    }
    let (x0, y0, x1, y1) = v;
    let sub = |x: f64, y: f64| pos2(part.min.x + x as f32 * part.width(), part.min.y + y as f32 * part.height());
    p.image(texture, place, Rect::from_min_max(sub(x0, y0), sub(x1, y1)), tint);
}

pub fn full_uv() -> Rect {
    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))
}

/// The parts of `outer` outside `inner` (up to four bands).
pub fn outside(outer: Rect, inner: Rect) -> Vec<Rect> {
    let i = inner.intersect(outer);
    if !i.is_positive() {
        return vec![outer];
    }
    let mut v = Vec::new();
    if i.top() > outer.top() {
        v.push(Rect::from_min_max(outer.min, pos2(outer.right(), i.top())));
    }
    if i.bottom() < outer.bottom() {
        v.push(Rect::from_min_max(pos2(outer.left(), i.bottom()), outer.max));
    }
    if i.left() > outer.left() {
        v.push(Rect::from_min_max(pos2(outer.left(), i.top()), pos2(i.left(), i.bottom())));
    }
    if i.right() < outer.right() {
        v.push(Rect::from_min_max(pos2(i.right(), i.top()), pos2(outer.right(), i.bottom())));
    }
    v
}

/// Draw a presentation with a crossfade or a fade through a colour.
pub fn show(ui: &egui::Ui, canvas: Rect, current: Option<Layer>, from: Option<Layer>, fading: bool, progress: f32, fade_color: Option<[u8; 3]>) {
    let p = ui.painter_at(canvas);
    p.rect_filled(canvas, 0., Color32::BLACK);
    let draw = |layer: Option<Layer>, alpha: f32| {
        if let Some(layer) = layer {
            paint(&p, layer, Color32::WHITE.gamma_multiply(alpha.clamp(0., 1.)))
        }
    };
    let k = progress.clamp(0., 1.);
    if !fading {
        draw(current, 1.);
        return;
    }
    if let Some(c) = fade_color {
        let veil = if k < 0.5 {
            draw(from, 1.);
            k * 2.
        } else {
            draw(current, 1.);
            2. - k * 2.
        };
        p.rect_filled(canvas, 0., Color32::from_rgb(c[0], c[1], c[2]).gamma_multiply(veil));
        return;
    }
    // In the overlap, the incoming texture blends over the opaque old slide.
    // Outside it, fade the old texture to the black backdrop.
    if let Some(old) = from {
        if let Some(new) = current {
            paint(&p.with_clip_rect(new.rect.intersect(canvas)), old, Color32::WHITE);
            for band in outside(old.rect, new.rect) {
                paint(&p.with_clip_rect(band), old, Color32::WHITE.gamma_multiply(1. - k));
            }
        } else {
            draw(from, 1. - k);
        }
    }
    draw(current, k);
}
