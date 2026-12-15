//! Fit survey tiles to the aspect ratios returned by the render adapter.
use egui::{Rect, pos2, vec2};
/// Space a tile keeps below its photo for the caption (as `photo_tile` draws it).
pub const CAPTION_H: f32 = 26.0;
/// Margin around each tile inside its cell.
pub const GAP: f32 = 6.0;

/// A width / height ratio that layout arithmetic can use: the photo's own, as it is drawn (a
/// 100:1 panorama counts as one), or a square for a size that is none.
fn usable_aspect(a: f32) -> f32 {
    if a.is_finite() && a > 0.0 { a } else { 1.0 }
}

/// Image area photos with `aspects` show in a grid of `cols` equal cells in `area`.
fn shown_area(aspects: &[f32], cols: usize, area: Rect) -> f32 {
    let rows = aspects.len().div_ceil(cols.max(1));
    let iw = area.width() / cols.max(1) as f32 - 2.0 * GAP;
    let ih = area.height() / rows.max(1) as f32 - 2.0 * GAP - CAPTION_H;
    if iw <= 0.0 || ih <= 0.0 {
        return 0.0;
    }
    aspects
        .iter()
        .map(|&a| {
            let a = usable_aspect(a);
            let w = iw.min(ih * a);
            w * w / a
        })
        .sum()
}

/// The cell of each photo (width / height `aspects`, in survey order) in `area`: equal cells in
/// rows, with the column count that shows the most of the photos, so the survey fits their shapes
/// to the screen as Lightroom Classic's does (four portrait photos side by side on a wide screen,
/// not two by two). An incomplete last row is centred.
pub fn cells(aspects: &[f32], area: Rect) -> Vec<Rect> {
    let n = aspects.len();
    if n == 0 {
        return Vec::new();
    }
    let mut best = (1, f32::NEG_INFINITY);
    for cols in 1..=n {
        let shown = shown_area(aspects, cols, area);
        if shown > best.1 {
            best = (cols, shown);
        }
    }
    let cols = best.0;
    let rows = n.div_ceil(cols);
    let (cw, ch) = (area.width() / cols as f32, area.height() / rows as f32);
    let last_row = n - (rows - 1) * cols;
    (0..n)
        .map(|i| {
            let (c, r) = (i % cols, i / cols);
            let indent = if r == rows - 1 { (cols - last_row) as f32 * cw / 2.0 } else { 0.0 };
            Rect::from_min_size(pos2(area.left() + indent + c as f32 * cw, area.top() + r as f32 * ch), vec2(cw, ch))
        })
        .collect()
}
