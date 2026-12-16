//! Tile painting consumes resolved textures and never loads or fetches an image.
use crate::labels::Labels;
use egui::{Align2, Color32, FontId, Painter, Rect, Stroke, StrokeKind, pos2};
use lightcraft_workspace_api::map as v;
pub const MAP_GREY: Color32 = Color32::from_rgb(214, 218, 222);
pub fn draw(p: &Painter, rect: Rect, plan: &v::TilePlan, textures: &[Option<egui::TextureId>], labels: &Labels) -> v::TilesDrawn {
    p.rect_filled(rect, 0., MAP_GREY);
    let mut out = v::TilesDrawn::default();
    let text = match plan.status {
        v::TileStatus::Online => None,
        v::TileStatus::Offline => Some("Map tiles are off (Settings › Map)"),
        v::TileStatus::Unsupported => Some("Map tiles can't load in this build"),
    };
    if let Some(text) = text {
        let at = if rect.height() < 240. { pos2(rect.center().x, rect.top() + 14.) } else { rect.center() };
        p.text(at, Align2::CENTER_CENTER, labels.text(text), FontId::proportional(12.), Color32::from_rgb(90, 96, 104));
        out.offline = true;
        return out;
    }
    for (t, id) in plan.tiles.iter().zip(textures) {
        let [x0, y0, x1, y1] = t.rect;
        let r = Rect::from_min_max(rect.min + egui::vec2(x0, y0), rect.min + egui::vec2(x1, y1));
        if let Some(id) = id {
            let [a, b, c, d] = t.uv;
            p.image(*id, r, Rect::from_min_max(pos2(a, b), pos2(c, d)), Color32::WHITE);
            if t.parent { out.from_parent += 1 } else { out.tiles += 1 }
        } else {
            p.rect_stroke(r, 0., Stroke::new(1., Color32::from_black_alpha(18)), StrokeKind::Inside);
            out.missing += 1;
        }
    }
    out
}
