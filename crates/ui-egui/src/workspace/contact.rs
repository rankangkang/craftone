//! The contact sheet has a paper margin for its marks so flags and ratings
//! do not cover faces. All geometry is relative to the actual thumbnail cell.
use crate::theme::Tokens;
use egui::{Align2, Rect, Stroke, StrokeKind, Ui, pos2, vec2};
use lightcraft_engine::SelectionState;

pub(crate) fn mount(ui: &Ui, cell: Rect, state: SelectionState, hot: bool) -> Rect {
    let t = Tokens::get(ui.ctx());
    let chosen = state != SelectionState::NotSelected;
    let face = if chosen {
        t.cell_selected
    } else if hot {
        t.cell.lerp_to_gamma(t.cell_selected, 0.4)
    } else {
        t.cell
    };
    let p = ui.painter();
    p.rect_filled(cell, 0., face);
    if chosen {
        p.rect_stroke(cell, 0., Stroke::new(if state == SelectionState::Active { 2.0 } else { 1.0 }, t.ring_active), StrokeKind::Inside);
    }
    let x = 8f32.min(cell.width() * 0.15);
    let y = 24f32.min(cell.height() * 0.33);
    cell.shrink2(vec2(x, y))
}

/// Reserve both margins for the metadata, even when images have mixed orientations.
pub(crate) fn caption(ui: &Ui, th: &crate::thumb::Thumb<'_>, name: &str, ordinal: usize) {
    let r = th.rect;
    if r.width() < 42. || r.height() < 66. {
        return;
    }
    let p = ui.painter_at(r);
    let t = Tokens::get(ui.ctx());
    let ink = super::material::mat_ink(ui);
    let dim = ink.lerp_to_gamma(t.cell, 0.15);
    let y = r.top() + 10.;
    let mut end = r.right() - 6.;
    if r.width() > 104. {
        end = p.text(pos2(end, y), Align2::RIGHT_CENTER, &th.photo.format, t.semibold(10.), dim).left() - 7.;
    }
    let x = r.left() + 6.;
    let g = crate::widgets::one_line(&p, name, t.font(11.5), ink, (end - x).max(1.));
    p.galley(pos2(x, y - g.size().y / 2.), g, ink);
    ordinal_label(ui, th, ordinal);
}
pub(crate) fn ordinal_label(ui: &Ui, th: &crate::thumb::Thumb<'_>, ordinal: usize) {
    let r = th.rect;
    let t = Tokens::get(ui.ctx());
    let g = ui.painter().layout_no_wrap(ordinal.to_string(), t.font(10.5), t.text_dim);
    if r.width() - crate::thumb::decision_width(th) > g.size().x + 12. {
        ui.painter().galley(pos2(r.right() - g.size().x - 6., r.bottom() - 10. - g.size().y / 2.), g, t.text_dim);
    }
}
