//! Shared presentation of contact sheets and the filmstrip.
use super::Palette;
use egui::{Align2, Rect, Stroke, StrokeKind, Ui, pos2, vec2};
use lightcraft_workspace_api::{Photo, PhotoRef, Request, SelectionMode};
/// Thumbnail render size (pixels, long edge) for a cell of `pts` points.
pub fn thumb_px(pts: f32, ppp: f32) -> usize {
    let px = (pts * ppp).ceil() as usize;
    if px <= 256 {
        256
    } else if px <= 384 {
        384
    } else {
        512
    }
}

pub fn wheel_step(ui: &egui::Ui, share: f32, area: Rect, span: f32, sideways: bool) -> egui::Vec2 {
    if !ui.rect_contains_pointer(area) || !span.is_finite() {
        return egui::Vec2::ZERO;
    }
    let step = span * share;
    let delta = ui.input(|i| {
        i.events.iter().fold(egui::Vec2::ZERO, |sum, e| match e {
            egui::Event::MouseWheel { unit, delta, modifiers, .. }
                if delta.is_finite() && !modifiers.command && !modifiers.ctrl && !modifiers.alt && !modifiers.mac_cmd =>
            {
                match unit {
                    egui::MouseWheelUnit::Line if *modifiers == egui::Modifiers::NONE => sum + *delta * step,
                    egui::MouseWheelUnit::Line => sum,
                    egui::MouseWheelUnit::Point => sum + *delta,
                    egui::MouseWheelUnit::Page => sum + *delta * span,
                }
            }
            _ => sum,
        })
    });
    if sideways { egui::vec2(delta.x + delta.y, 0.0) } else { egui::vec2(0.0, delta.y) }
}

/// The scroll sources of the photo strips' `ScrollArea`s: the bar and touch drags, but not the wheel, which
/// [`wheel_step`] reads (egui's own glide of a notch would add to the notch's third).
pub const WHEEL_OFF: egui::scroll_area::ScrollSource =
    egui::scroll_area::ScrollSource { scroll_bar: true, drag: egui::scroll_area::DragScroll::OnTouch, mouse_wheel: false };

pub fn mount(ui: &Ui, t: &Palette, cell: Rect, photo: Photo, hot: bool) -> Rect {
    let chosen = photo.selected;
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
        p.rect_stroke(cell, 0., Stroke::new(if photo.active { 2.0 } else { 1.0 }, t.ring_active), StrokeKind::Inside);
    }
    let x = 8f32.min(cell.width() * 0.15);
    let y = 24f32.min(cell.height() * 0.33);
    cell.shrink2(vec2(x, y))
}

/// Reserve both margins for the metadata, even when images have mixed orientations.
pub fn caption(ui: &Ui, t: &Palette, r: Rect, format: &str, name: &str, ordinal: usize, marks: f32) {
    if r.width() < 42. || r.height() < 66. {
        return;
    }
    let p = ui.painter_at(r);
    let ink = t.ink;
    let dim = ink.lerp_to_gamma(t.cell, 0.15);
    let y = r.top() + 10.;
    let mut end = r.right() - 6.;
    if r.width() > 104. {
        end = p.text(pos2(end, y), Align2::RIGHT_CENTER, format, t.semibold(10.), dim).left() - 7.;
    }
    let x = r.left() + 6.;
    let g = super::one_line(&p, name, t.font(11.5), ink, (end - x).max(1.));
    p.galley(pos2(x, y - g.size().y / 2.), g, ink);
    ordinal_label(ui, t, r, ordinal, marks);
}
pub fn ordinal_label(ui: &Ui, t: &Palette, r: Rect, ordinal: usize, marks: f32) {
    let g = ui.painter().layout_no_wrap(ordinal.to_string(), t.font(10.5), t.text_dim);
    if r.width() - marks > g.size().x + 12. {
        ui.painter().galley(pos2(r.right() - g.size().x - 6., r.bottom() - 10. - g.size().y / 2.), g, t.text_dim);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Select(Request),
    Open(PhotoRef),
    Drag(PhotoRef),
    Paint(PhotoRef),
}

/// SDK photo targets expose keyboard and multi-click activations separately
/// from the underlying egui response. Resolve them exactly once at the source.
#[derive(Clone, Copy)]
pub enum Input {
    Grid { activated: bool, double: bool, painting: bool, secondary: bool },
    Film,
}

pub fn interaction(ui: &Ui, resp: &egui::Response, photo: PhotoRef, input: Input) -> Option<Action> {
    let (activated, double, painting, secondary) = match input {
        Input::Grid { activated, double, painting, secondary } => (activated, double, painting, secondary),
        Input::Film => (resp.clicked(), false, false, false),
    };
    if ui.is_sizing_pass() || !resp.enabled() {
        return None;
    }
    if painting {
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        return activated.then_some(Action::Paint(photo));
    }
    if double {
        return Some(Action::Open(photo));
    }
    if resp.drag_started_by(egui::PointerButton::Primary) {
        return Some(Action::Drag(photo));
    }
    if activated || (secondary && resp.secondary_clicked()) {
        let m = ui.input(|i| i.modifiers);
        let mode = if resp.secondary_clicked() {
            SelectionMode::Replace
        } else if m.command && (matches!(input, Input::Film) || !m.shift) {
            SelectionMode::Toggle
        } else if m.shift {
            SelectionMode::Range
        } else {
            SelectionMode::Replace
        };
        return Some(Action::Select(Request::Select(photo, mode)));
    }
    None
}

pub fn image(p: &egui::Painter, area: Rect, texture: Option<(egui::TextureId, [usize; 2])>, placeholder: Rect, skeleton: egui::Color32) -> Rect {
    if let Some((id, [w, h])) = texture {
        let size = vec2(w.max(1) as f32, h.max(1) as f32);
        let fit = Rect::from_center_size(area.center(), size * (area.size() / size).min_elem());
        p.image(id, fit, Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)), egui::Color32::WHITE);
        fit
    } else {
        p.rect_filled(placeholder, 0., skeleton);
        placeholder
    }
}
/// Should a scrolling photo strip (`key`: the grid, the filmstrip) bring the active photo into
/// view on this pass? Yes when the active photo changed since the strip was last drawn, or when
/// the strip was not drawn on the previous pass (view switch, panel shown again). Otherwise the
/// scroll position is the user's: time passing, finished renders, edits to the photo or a released
/// scroll bar never move it (issue #11).
pub fn follow_active(ctx: &egui::Context, key: egui::Id, active: Option<PhotoRef>, source: lightcraft_workspace_api::Source) -> bool {
    let pass = ctx.cumulative_pass_nr();
    let last: Option<(Option<PhotoRef>, lightcraft_workspace_api::Source, u64)> = ctx.data(|d| d.get_temp(key));
    ctx.data_mut(|d| d.insert_temp(key, (active, source, pass)));
    match last {
        Some((was, where_, drawn)) => follow_changed(was, where_, drawn, active, source, pass),
        None => true,
    }
}

/// Scroll when the active photo changes, the strip was not drawn last pass, or the same photo
/// sits in a different library source (another album) (#1142).
pub fn follow_changed(
    was: Option<PhotoRef>,
    where_was: lightcraft_workspace_api::Source,
    drawn: u64,
    active: Option<PhotoRef>,
    source: lightcraft_workspace_api::Source,
    pass: u64,
) -> bool {
    was != active || where_was != source || drawn.saturating_add(1) < pass
}
