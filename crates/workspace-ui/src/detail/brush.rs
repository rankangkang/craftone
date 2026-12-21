//! Detail brush-wheel resizing and Alt+Ctrl brush-drag controls.

use std::time::Duration;

use egui::{Color32, Id, Pos2, Rect, Ui, vec2};
use lightcraft_workspace_api::{
    PhotoRef,
    detail::{
        InteractionOwner,
        brush::{
            BrushKind, EditDecision, Intent, WheelDelta, WheelEdit, WheelModifiers, WheelSnapshot, drag_brush_feather, drag_brush_size,
            resized_brush, resized_spot, settle_wheel_edit as settle_policy, sum_wheel_deltas, wheel_delta, wheel_edit_decision, wheel_target,
        },
        retouch::{SPOT_BODIES, SpotBodies, feather_band, spot_band, spot_under},
    },
};

use super::{Projection, api_screen, measuring, retouch::brush_circles};
use crate::text::Text;

const WHEEL_EDIT: &str = "brush-wheel-edit";
const WHEEL_EDIT_PAUSE: f64 = 0.5;

/// A high-level result returned by the host after applying an intent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Applied {
    Done,
    Interaction(Option<InteractionOwner>),
}

/// Host bridge for wheel-driven spot edits and next-stroke brush resizing.
pub trait Host {
    fn apply(&mut self, intent: &Intent) -> Result<Applied, String>;
}

#[derive(Clone, Copy, Debug)]
struct WheelEditState {
    photo: PhotoRef,
    spot: usize,
    last: f64,
    owner: Option<InteractionOwner>,
}

/// Per-pass brush-wheel view inputs.
#[derive(Clone, Copy, Debug)]
pub struct WheelView<'a> {
    pub snapshot: &'a WheelSnapshot,
    pub kind: Option<BrushKind>,
    pub remove: bool,
    pub brush_size: f64,
    pub brush_feather: f64,
}

/// Per-pass Alt+Ctrl brush-drag view inputs.
#[derive(Clone, Copy)]
pub struct DragView<'a> {
    pub photo: PhotoRef,
    pub kind: Option<BrushKind>,
    pub remove: bool,
    pub fill: bool,
    pub brush_size: f64,
    pub brush_feather: f64,
    pub canvas: Rect,
    pub projection: &'a dyn Projection,
}

fn wheel_edit_key() -> Id {
    Id::unique(WHEEL_EDIT)
}

fn toast_passes_wheel(ctx: &egui::Context, resp: &egui::Response) -> bool {
    ctx.read_response(Id::unique("toast-surface")).is_some_and(|toast| toast.contains_pointer())
        && ctx.input(|i| i.pointer.hover_pos()).is_some_and(|pos| resp.rect.contains(pos))
}

fn wheel_hovered(ctx: &egui::Context, resp: &egui::Response) -> bool {
    resp.hovered() || toast_passes_wheel(ctx, resp)
}

fn wheel_hover_pos(ctx: &egui::Context, resp: &egui::Response) -> Option<Pos2> {
    resp.hover_pos().or_else(|| toast_passes_wheel(ctx, resp).then(|| ctx.input(|i| i.pointer.hover_pos())).flatten())
}

fn end_wheel_edit(ui: &Ui, host: &mut dyn Host) {
    let state = ui.data(|d| d.get_temp::<WheelEditState>(wheel_edit_key()));
    if state.is_some() {
        ui.data_mut(|d| d.remove::<WheelEditState>(wheel_edit_key()));
    }
    let Some(state) = state else { return };
    if state.owner.is_some() {
        let _ = host.apply(&Intent::EndSpotEdit { photo: state.photo, owner: state.owner });
    }
}

fn end_wheel_edit_ctx(ctx: &egui::Context, host: &mut dyn Host) {
    let state = ctx.data(|d| d.get_temp::<WheelEditState>(wheel_edit_key()));
    if state.is_some() {
        ctx.data_mut(|d| d.remove::<WheelEditState>(wheel_edit_key()));
    }
    let Some(state) = state else { return };
    if state.owner.is_some() {
        let _ = host.apply(&Intent::EndSpotEdit { photo: state.photo, owner: state.owner });
    }
}

fn wheel_modifiers(modifiers: egui::Modifiers) -> WheelModifiers {
    if modifiers == egui::Modifiers::NONE {
        WheelModifiers::None
    } else if modifiers == egui::Modifiers::SHIFT {
        WheelModifiers::Shift
    } else {
        WheelModifiers::Other
    }
}

/// The mouse wheel over the photo resizes the brush in use and, over a Remove spot, that spot.
pub fn brush_wheel(ui: &mut Ui, resp: &egui::Response, view: &WheelView<'_>, host: &mut dyn Host) {
    if measuring(ui) {
        return;
    }
    let id = Id::unique("brush-wheel");
    let now = ui.input(|i| i.time);
    let hovered = if view.remove {
        ui.data(|d| d.get_temp::<SpotBodies>(Id::unique(SPOT_BODIES))).filter(|bodies| bodies.photo == Some(view.snapshot.photo)).and_then(
            |mut bodies| {
                for body in &mut bodies.bodies {
                    if let Some(spot) = view.snapshot.spots.get(body.spot) {
                        body.radius = spot.grab_radius(bodies.long);
                    }
                }
                spot_under(&bodies.bodies, bodies.active, api_screen(wheel_hover_pos(ui.ctx(), resp)?)).map(|(index, ..)| index)
            },
        )
    } else {
        None
    };
    let in_use = view.kind.is_some() && wheel_hovered(ui.ctx(), resp);
    if let Some(edit) = ui.data(|d| d.get_temp::<WheelEditState>(wheel_edit_key()))
        && edit.photo != view.snapshot.photo
    {
        end_wheel_edit(ui, host);
    }
    if let Some(edit) = ui.data(|d| d.get_temp::<WheelEditState>(wheel_edit_key())) {
        let pressed = ui.input(|i| i.pointer.any_down());
        match wheel_edit_decision(Some(WheelEdit { spot: edit.spot, last: edit.last }), in_use, pressed, hovered, now) {
            EditDecision::End => end_wheel_edit(ui, host),
            EditDecision::Continue => ui.ctx().request_repaint_after(Duration::from_secs_f64(WHEEL_EDIT_PAUSE)),
            EditDecision::Idle => {}
        }
    }
    if !in_use {
        ui.data_mut(|d| d.remove_temp::<bool>(id));
        return;
    }
    let Some(kind) = view.kind else { return };
    let line = ui.ctx().options(|o| o.input_options.line_scroll_speed).max(1.0);
    let ours = |e: &egui::Event| match e {
        egui::Event::MouseWheel { unit, delta, modifiers, .. } if delta.is_finite() => {
            let points = *unit == egui::MouseWheelUnit::Point;
            wheel_delta(points, line, delta.x, delta.y, wheel_modifiers(*modifiers))
        }
        _ => None,
    };
    let delta = sum_wheel_deltas(ui.input(|i| i.events.iter().filter_map(ours).collect::<Vec<_>>()));
    if !delta.is_zero() {
        ui.input_mut(|i| i.events.retain(|e| ours(e).is_none()));
        ui.data_mut(|d| d.insert_temp(id, true));
        let Some(target) = wheel_target(in_use, kind, hovered) else { return };
        match target {
            lightcraft_workspace_api::detail::brush::WheelTarget::Spot(index) => {
                let Some(spot) = view.snapshot.spots.iter().find(|s| s.index == index) else { return };
                if view.snapshot.active_spot != Some(index) {
                    let _ = host.apply(&Intent::SelectSpot { photo: view.snapshot.photo, index: Some(index) });
                }
                let owner = match ui.data(|d| d.get_temp::<WheelEditState>(wheel_edit_key())) {
                    Some(edit) => {
                        ui.data_mut(|d| d.insert_temp(wheel_edit_key(), WheelEditState { last: now, ..edit }));
                        edit.owner
                    }
                    None => {
                        let owner = match host.apply(&Intent::BeginSpotEdit { photo: view.snapshot.photo, index }) {
                            Ok(Applied::Interaction(owner)) => owner,
                            Ok(Applied::Done) => None,
                            Err(_) => return,
                        };
                        ui.data_mut(|d| {
                            d.insert_temp(wheel_edit_key(), WheelEditState { photo: view.snapshot.photo, spot: index, last: now, owner });
                        });
                        owner
                    }
                };
                ui.ctx().request_repaint_after(Duration::from_secs_f64(WHEEL_EDIT_PAUSE));
                let (next_size, next_feather) = resized_spot(spot.size, spot.feather, delta);
                let size = (next_size != spot.size).then_some(next_size);
                let feather = (next_feather != spot.feather).then_some(next_feather);
                if size.is_some() || feather.is_some() {
                    let _ = host.apply(&Intent::UpdateSpot { photo: view.snapshot.photo, owner, index, size, feather });
                }
            }
            lightcraft_workspace_api::detail::brush::WheelTarget::Brush(kind) => {
                if view.remove && view.snapshot.active_spot.is_some() {
                    let _ = host.apply(&Intent::SelectSpot { photo: view.snapshot.photo, index: None });
                }
                let (size, feather) = resized_brush(kind, view.brush_size, view.brush_feather, delta);
                let _ = host.apply(&Intent::ResizeBrush { photo: view.snapshot.photo, kind, size, feather, delta });
            }
        }
    }
    if ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false) {
        if ui.input(|i| i.smooth_scroll_delta == egui::Vec2::ZERO) {
            ui.data_mut(|d| d.remove_temp::<bool>(id));
        }
        ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
    }
}

/// Every frame, whatever is drawn: end a wheel edit whose loupe is gone or that has paused.
pub fn settle_wheel_edit(ctx: &egui::Context, drawn: bool, host: &mut dyn Host) {
    if craft::ui::runtime::measure::active(ctx) {
        return;
    }
    let Some(edit) = ctx.data(|d| d.get_temp::<WheelEditState>(wheel_edit_key())) else { return };
    let now = ctx.input(|i| i.time);
    if settle_policy(Some(WheelEdit { spot: edit.spot, last: edit.last }), drawn, now) {
        end_wheel_edit_ctx(ctx, host);
    }
}

/// ⌃⌥-drag (or ⌥-right-drag) resizes and feathers the brush in use.
pub fn brush_drag(ui: &mut Ui, resp: &egui::Response, view: &DragView<'_>, host: &mut dyn Host, text: &dyn Text) -> bool {
    let id = Id::unique("brush-resize");
    if measuring(ui) {
        return ui.data(|d| d.get_temp::<(Pos2, f64, f64)>(id).is_some());
    }
    let Some(kind) = view.kind else {
        ui.data_mut(|d| d.remove_temp::<(Pos2, f64, f64)>(id));
        return false;
    };
    let remove = kind == BrushKind::Remove;
    let (mods, secondary) = ui.input(|i| (i.modifiers, i.pointer.secondary_down()));
    if resp.drag_started()
        && mods.alt
        && (mods.ctrl || secondary)
        && let Some(origin) = ui.input(|i| i.pointer.press_origin())
    {
        if remove {
            let _ = host.apply(&Intent::SelectSpot { photo: view.photo, index: None });
        }
        ui.data_mut(|d| d.insert_temp(id, (origin, view.brush_size, view.brush_feather)));
    }
    let Some((origin, s0, f0)) = ui.data(|d| d.get_temp::<(Pos2, f64, f64)>(id)) else { return false };
    let (bounds, feather_limits) = (kind.size_bounds(), (0.0, 100.0));
    let (mut size, mut feather) = (view.brush_size, view.brush_feather);
    if let Some(q) = ui.input(|i| i.pointer.latest_pos()) {
        let dv = q - origin;
        size = drag_brush_size(s0, dv.x).clamp(bounds.0, bounds.1);
        feather = drag_brush_feather(f0, dv.y).clamp(feather_limits.0, feather_limits.1);
        if (size - view.brush_size).abs() > 1e-12 || (feather - view.brush_feather).abs() > 1e-12 {
            let _ = host.apply(&Intent::ResizeBrush { photo: view.photo, kind, size, feather, delta: WheelDelta::default() });
        }
    }
    let long = view.projection.rect().width().max(view.projection.rect().height());
    let r = (size * f64::from(long)) as f32;
    let p = ui.painter_at(view.canvas);
    ui.ctx().set_cursor_icon(egui::CursorIcon::None);
    let band = if remove { spot_band(feather_band(view.fill, r, feather as f32)) } else { (r * (1.0 - feather as f32 / 100.0), r) };
    brush_circles(&p, origin, band);
    let label = format!("{} {:.0} · {} {:.0}", text.label("Size"), size * 1000.0, text.label("Feather"), feather);
    let at = origin + vec2(0.0, r + 14.0);
    let galley = p.layout_no_wrap(label, egui::FontId::proportional(12.0), Color32::WHITE);
    let rect = Rect::from_center_size(at, galley.size() + vec2(10.0, 4.0));
    p.rect_filled(rect, 4.0, Color32::from_black_alpha(160));
    p.galley(rect.center() - galley.size() / 2.0, galley, Color32::WHITE);
    if !ui.input(|i| i.pointer.any_down()) {
        ui.data_mut(|d| d.remove_temp::<(Pos2, f64, f64)>(id));
    }
    true
}
