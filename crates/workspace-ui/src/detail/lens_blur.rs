//! Lens Blur focus-shape and refinement-brush overlays.

use egui::{Color32, CursorIcon, Pos2, Rect, Shape, Stroke, Ui, vec2};
use lightcraft_workspace_api::detail::{
    InteractionOwner, Point, ScreenPoint,
    brush::BrushGesture,
    lens_blur::{BrushMode, BrushSnapshot, FocusEllipse, Handle, Intent, ShapeGesture, ShapeSnapshot, brush_radii, handles, hit, outline, update},
};

use super::{BrushPainter, BrushPreview, Projection, SimpleBrushPainter, api_screen, egui_screen, frame_long_norm, pen_force, pin, record_pressure};
use crate::form::{measuring, register};

/// A high-level result returned by the host after applying an intent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Applied {
    Done,
    Interaction(Option<InteractionOwner>),
}

/// Host bridge for validated command execution.
pub trait Host {
    fn apply(&mut self, intent: &Intent) -> Result<Applied, String>;
    fn toast(&mut self, message: &str);
}

fn project(projection: &dyn Projection, p: Point) -> ScreenPoint {
    api_screen(projection.screen(p))
}

/// Lens Blur's fixed focus shape: outline, centre pin, width and height handles.
pub fn shape_overlay(
    ui: &mut Ui,
    resp: &egui::Response,
    projection: &dyn Projection,
    snapshot: &ShapeSnapshot,
    clip: Rect,
    gesture: &mut Option<ShapeGesture>,
    host: &mut dyn Host,
) {
    let Some(area) = snapshot.area else { return };
    let measuring_now = measuring(ui);
    let p = ui.painter_at(clip);
    let long = frame_long_norm(projection);
    let pts: Vec<Pos2> = outline(area, long, 72, |p| project(projection, p)).into_iter().map(egui_screen).collect();
    p.add(Shape::closed_line(pts.clone(), Stroke::new(3.0, Color32::from_black_alpha(140))));
    p.add(Shape::closed_line(pts, Stroke::new(1.5, Color32::from_white_alpha(235))));
    let (c, hx, hy) = handles(area, long, |p| project(projection, p));
    let (c, hx, hy) = (egui_screen(c), egui_screen(hx), egui_screen(hy));
    pin(&p, c, true);
    for h in [hx, hy] {
        p.circle_filled(h, 5.5, Color32::WHITE);
        p.circle_stroke(h, 5.5, Stroke::new(1.5, Color32::from_black_alpha(160)));
    }
    for (name, q) in [("center", c), ("width", hx), ("height", hy)] {
        register(ui, format!("lensBlurArea:{name}"), Rect::from_center_size(q, vec2(14.0, 14.0)));
    }
    if measuring_now {
        return;
    }
    if gesture.as_ref().is_some_and(|g| g.photo != snapshot.photo) {
        *gesture = None;
    }
    let at = (api_screen(c), api_screen(hx), api_screen(hy));
    let hit_at = |q: Pos2| hit(area, long, at, api_screen(q), projection.norm(q));
    if let Some(q) = resp.hover_pos()
        && let Some(icon) = match hit_at(q) {
            Some(Handle::Width) => Some(CursorIcon::ResizeHorizontal),
            Some(Handle::Height) => Some(CursorIcon::ResizeVertical),
            Some(Handle::Move) => Some(CursorIcon::Move),
            None => None,
        }
    {
        ui.ctx().set_cursor_icon(icon);
    }
    if resp.drag_started()
        && let Some(q) = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos())
        && let Some(handle) = hit_at(q)
    {
        let owner = match host.apply(&Intent::BeginShape { photo: snapshot.photo }) {
            Ok(Applied::Interaction(owner)) => owner,
            _ => None,
        };
        *gesture = Some(ShapeGesture { photo: snapshot.photo, handle, original: area, owner });
    }
    if resp.dragged()
        && let Some(current) = *gesture
        && current.photo == snapshot.photo
        && let Some(q) = resp.interact_pointer_pos()
    {
        let now = projection.norm(q);
        let press = ui.input(|i| i.pointer.press_origin()).unwrap_or(q);
        let moved = update(current.original, current.handle, projection.norm(press), now, long);
        let _ = host.apply(&Intent::UpdateShape { photo: snapshot.photo, owner: current.owner, area: moved });
    }
    if resp.drag_stopped() && gesture.is_some() {
        let owner = gesture.take().and_then(|g| g.owner);
        let _ = host.apply(&Intent::EndShape { photo: snapshot.photo, owner });
    }
}

/// Canvas inputs and host targets for [`brush_overlay`].
pub struct BrushOverlay<'a> {
    pub snapshot: &'a BrushSnapshot,
    pub clip: Rect,
    pub gesture: &'a mut Option<BrushGesture>,
    pub painter: &'a mut dyn BrushPainter,
    pub host: &'a mut dyn Host,
}

/// Lens Blur Brush Refinement: cursor circles and live Focus/Blur strokes.
pub fn brush_overlay(ui: &mut Ui, resp: &egui::Response, projection: &dyn Projection, overlay: BrushOverlay<'_>) {
    let BrushOverlay { snapshot, clip, gesture, painter, host } = overlay;
    let measuring_now = measuring(ui);
    let long = f64::from(projection.rect().width().max(projection.rect().height()));
    let p = ui.painter_at(clip);
    let (r, hard) = brush_radii(snapshot.size, snapshot.feather, long);
    let preview_hard = r * (1.0 - (snapshot.feather / 100.0).clamp(0.0, 1.0) as f32);
    let focus = snapshot.mode == BrushMode::Focus;
    let color = if focus { [70, 200, 120] } else { [230, 70, 70] };
    if let Some(h) = resp.hover_pos() {
        if !measuring_now {
            ui.ctx().set_cursor_icon(CursorIcon::None);
        }
        p.circle_stroke(h, r, Stroke::new(1.0, Color32::WHITE));
        p.circle_stroke(h, hard.max(r * 0.05), Stroke::new(1.0, Color32::from_white_alpha(120)));
    }
    if measuring_now {
        if let Some(g) = gesture.as_ref().filter(|g| g.photo == snapshot.photo) {
            let screen: Vec<Pos2> = g.points.iter().map(|q| projection.screen(*q)).collect();
            let mut simple = SimpleBrushPainter;
            let preview = BrushPreview {
                clip,
                radius: r,
                hard: preview_hard,
                flow: (snapshot.flow / 100.0).clamp(0.0, 1.0) as f32,
                density: (snapshot.amount / 100.0).clamp(0.0, 1.0) as f32,
                color,
                opacity: 0.45,
                points: &screen,
                pressure: &g.pressure,
            };
            simple.paint(ui, &p, preview);
        }
        return;
    }
    if gesture.as_ref().is_some_and(|g| g.photo != snapshot.photo) {
        *gesture = None;
    }
    if let Some(q) = resp.interact_pointer_pos()
        && (resp.drag_started() || resp.dragged() || resp.clicked())
    {
        let n = projection.norm(q);
        let force = if snapshot.pressure { ui.input(pen_force) } else { None };
        match gesture {
            Some(g) if g.points.last() == Some(&n) => {}
            Some(g) => {
                record_pressure(&mut g.pressure, g.points.len(), force);
                g.points.push(n);
            }
            None => {
                let mut pressure = Vec::new();
                record_pressure(&mut pressure, 0, force);
                *gesture = Some(BrushGesture { photo: snapshot.photo, points: vec![n], pressure, live: None });
            }
        }
    }
    if let Some(g) = gesture.as_ref().filter(|g| g.photo == snapshot.photo) {
        let screen: Vec<Pos2> = g.points.iter().map(|q| projection.screen(*q)).collect();
        let preview = BrushPreview {
            clip,
            radius: r,
            hard: preview_hard,
            flow: (snapshot.flow / 100.0).clamp(0.0, 1.0) as f32,
            density: (snapshot.amount / 100.0).clamp(0.0, 1.0) as f32,
            color,
            opacity: 0.45,
            points: &screen,
            pressure: &g.pressure,
        };
        painter.paint(ui, &p, preview);
    } else {
        painter.clear();
    }
    if (resp.drag_stopped() || resp.clicked())
        && let Some(g) = gesture.take()
    {
        painter.clear();
        let erase = ui.ctx().input(|i| i.modifiers.alt);
        let intent = Intent::BrushStroke {
            photo: snapshot.photo,
            owner: None,
            mode: snapshot.mode,
            points: g.points,
            size: snapshot.size,
            feather: snapshot.feather,
            flow: snapshot.flow,
            amount: snapshot.amount,
            erase,
            auto_mask: snapshot.auto_mask,
            pressure: g.pressure,
        };
        if let Err(error) = host.apply(&intent) {
            host.toast(&error);
        }
    }
}

/// Screen position of a handle id, for tests and adapters.
pub fn handle_position(area: FocusEllipse, projection: &dyn Projection, handle: Handle) -> Pos2 {
    let (c, hx, hy) = handles(area, frame_long_norm(projection), |p| project(projection, p));
    egui_screen(match handle {
        Handle::Move => c,
        Handle::Width => hx,
        Handle::Height => hy,
    })
}
