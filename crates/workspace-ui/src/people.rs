//! Named and unnamed face grids share sizing, cropping and selection feedback.
use crate::Palette;
use egui::{Align2, Color32, Rect, Stroke, StrokeKind, pos2, vec2};
use lightcraft_workspace_api::people::{Card, Unnamed};
pub const GAP: f32 = 14.0;
pub const PAD: f32 = 20.0;
pub const HEADER_H: f32 = 44.0;
/// The name under a card's picture.
pub const NAME_H: f32 = 26.0;
/// The unnamed-faces heading and its hints.
pub const SECTION_H: f32 = 70.0;

/// `thumb` (the thumbnail slider, 90 to 480) as a position between `low` and `high`.
fn between(thumb: f32, low: f32, high: f32) -> f32 {
    let f = (thumb - 90.0) / (480.0 - 90.0);
    low + if f.is_finite() { f.clamp(0.0, 1.0) } else { 0.4 } * (high - low)
}

/// A person card's face picture (points) for the thumbnail slider's value.
pub fn card_edge(thumb: f32) -> f32 {
    between(thumb, 84.0, 260.0)
}

/// A face tile's picture (points), for the unnamed faces and a person's page.
pub fn tile_edge(thumb: f32) -> f32 {
    between(thumb, 56.0, 180.0)
}

/// How many `edge`-wide cells (with the gap between them) fit across `width`.
pub fn columns(width: f32, edge: f32) -> usize {
    (((width - PAD * 2.0 + GAP) / (edge + GAP)).floor() as usize).max(1)
}

pub const TILE_GAP: f32 = GAP;

/// `text` shortened with "…" until it is no wider than `max_w` in `font` (measured, not guessed).
pub fn fit(painter: &egui::Painter, text: &str, font: egui::FontId, max_w: f32) -> String {
    let width = |s: &str| painter.layout_no_wrap(s.to_string(), font.clone(), Color32::WHITE).size().x;
    if width(text) <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    (1..chars.len()).rev().map(|n| chars[..n].iter().collect::<String>() + "…").find(|s| width(s) <= max_w).unwrap_or_else(|| "…".to_string())
}

/// The badge on a person's picture: the full number of photos (the app has no digit-grouping helper, so counts elsewhere are plain too).
pub fn badge_count(count: usize) -> String {
    count.to_string()
}

pub fn card(ui: &egui::Ui, t: &Palette, r: Rect, inner: Color32, item: Card<'_>, picture: Option<egui::TextureId>) {
    let edge = r.width();
    let face = Rect::from_min_size(r.min, vec2(edge, edge));
    let p = ui.painter();
    p.rect_filled(face, 3.0, t.canvas);
    if let Some(texture) = picture {
        p.image(texture, face, Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)), Color32::WHITE);
    }
    // how many photos they are in, on the picture
    let g = p.layout_no_wrap(badge_count(item.count), t.font(11.5), Color32::WHITE);
    let pill = Rect::from_min_size(
        pos2((face.right() - g.size().x - 14.0).max(face.left() + 2.0), face.bottom() - g.size().y - 11.0),
        g.size() + vec2(10.0, 6.0),
    );
    p.rect_filled(pill, 4.0, Color32::from_black_alpha(175));
    p.galley(pill.min + vec2(5.0, 3.0), g, Color32::WHITE);
    if item.selected {
        p.rect_stroke(face, 0., Stroke::new(3., t.ring_active), StrokeKind::Outside);
        p.rect_stroke(face, 0., Stroke::new(1., inner), StrokeKind::Outside);
    } else if item.hovered {
        p.rect_stroke(face, 3.0, Stroke::new(1.0, t.text_dim), StrokeKind::Outside);
    }
    // a long name must not run past the card
    let name = fit(p, item.name, t.semibold(13.0), edge);
    p.text(pos2(r.left() + 2.0, face.bottom() + 14.0), Align2::LEFT_CENTER, name, t.semibold(13.0), t.text);
}

pub fn toggle(list: &Unnamed, i: usize, shift: bool, anchor: &mut Option<usize>, selected: &mut std::collections::HashSet<(u64, usize)>) {
    let Some(f) = list.faces.get(i) else { return };
    if let Some(a) = anchor.filter(|a| shift && *a < list.faces.len()) {
        selected.extend(list.faces[a.min(i)..=a.max(i)].iter().map(|f| (f.photo, f.index)));
    } else {
        let key = (f.photo, f.index);
        if !selected.remove(&key) {
            selected.insert(key);
        }
        *anchor = Some(i);
    }
}
