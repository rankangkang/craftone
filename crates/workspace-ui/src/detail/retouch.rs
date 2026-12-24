//! Remove-tool spots, Red Eye circles and their canvas interactions.

use egui::{Color32, CursorIcon, Id, Painter, Pos2, Rect, Shape, Stroke, Ui, vec2};
use lightcraft_workspace_api::{
    PhotoRef,
    detail::{
        InteractionOwner, Point, ScreenPoint,
        retouch::{
            EYE_PIN_RADIUS, Intent, SpotBodies, SpotBody, SpotMode, SpotSnapshot, SpotUpdate, adds_point, eye_contains, eye_half_radii,
            eye_pin_under, feather_band, grab_radius, spot_under, touches, union_outline,
        },
    },
    tool_overlay,
};

use super::{CanvasKeys, Projection, api_screen, egui_screen};
use crate::{
    form::{measuring, register},
    mask_hit::Hit,
    text::Text,
};

pub use lightcraft_workspace_api::detail::retouch::{Eye, EyeSnapshot, OUTLINE_GAP, SPOT_BODIES};

/// A high-level result returned by the host after applying an intent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Applied {
    Done,
    Index(usize),
    Interaction(Option<InteractionOwner>),
}

/// Host bridge for validated command execution and error presentation.
pub trait Host {
    fn apply(&mut self, intent: &Intent) -> Result<Applied, String>;
    fn toast_error(&mut self, message: &str);
}

/// Remove tool gesture carried by the host.
#[derive(Clone, Debug, PartialEq)]
pub enum Gesture {
    Paint { photo: PhotoRef, points: Vec<Point> },
    Move { photo: PhotoRef, index: usize, source: bool, owner: Option<InteractionOwner> },
}

/// Red Eye ellipse being drawn, or an existing eye pin being moved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EyeGesture {
    Draw { photo: PhotoRef, a: Point },
    Move { photo: PhotoRef, index: usize, owner: Option<InteractionOwner> },
}

impl EyeGesture {
    pub fn photo(self) -> PhotoRef {
        match self {
            Self::Draw { photo, .. } | Self::Move { photo, .. } => photo,
        }
    }
}

/// Per-pass Remove view inputs owned by the host.
#[derive(Clone, Copy, Debug)]
pub struct SpotView<'a> {
    pub snapshot: &'a SpotSnapshot,
    pub tool: &'a str,
    pub tool_overlay: tool_overlay::Mode,
    pub pins_live: bool,
    pub brush_size: f64,
    pub brush_feather: f64,
    pub brush_opacity: f64,
    pub canvas: Rect,
}

/// Host command bridge, keyboard fallback and translations for the Remove overlay.
pub struct RemoveContext<'a> {
    pub host: &'a mut dyn Host,
    pub keys: &'a mut dyn CanvasKeys,
    pub text: &'a dyn Text,
}

struct SpotGeometry {
    grips: Vec<(usize, bool, Pos2, f32)>,
    bodies: Vec<SpotBody>,
}

fn spot_band_paint(band: (f32, f32)) -> (f32, f32) {
    (band.0, band.1 + OUTLINE_GAP)
}

fn draw_outline(p: &Painter, lines: &[Vec<Pos2>], light: Stroke, dashed: bool) {
    let dark = Stroke::new(light.width + 1.0, Color32::from_black_alpha(90));
    for stroke in [dark, light] {
        for line in lines {
            if dashed {
                p.extend(Shape::dashed_line(line, stroke, 6.0, 4.0));
            } else {
                p.add(Shape::line(line.clone(), stroke));
            }
        }
    }
}

fn draw_spot(p: &Painter, pts: &[Pos2], band: (f32, f32), light: Stroke, dashed: bool, feather: bool) {
    let centres: Vec<ScreenPoint> = pts.iter().copied().map(api_screen).collect();
    draw_outline(p, &outline_lines(&union_outline(&centres, band.1 + OUTLINE_GAP)), light, dashed);
    if feather && band.1 - band.0 >= 3.0 && band.0 >= 2.0 {
        for line in outline_lines(&union_outline(&centres, band.0)) {
            p.extend(Shape::dashed_line(&line, Stroke::new(1.0, Color32::from_white_alpha(110)), 3.0, 3.0));
        }
    }
}

fn outline_lines(lines: &[Vec<ScreenPoint>]) -> Vec<Vec<Pos2>> {
    lines.iter().map(|line| line.iter().copied().map(egui_screen).collect()).collect()
}

/// Draw the Remove brush rings at `at` for its feather band.
pub fn brush_circles(p: &Painter, at: Pos2, band: (f32, f32)) {
    for (radius, color) in [(band.1, Color32::WHITE), (band.0.max(1.0), Color32::from_white_alpha(140))] {
        p.circle_stroke(at, radius, Stroke::new(2.0, Color32::from_black_alpha(90)));
        p.circle_stroke(at, radius, Stroke::new(1.0, color));
    }
}

fn draw_spots(
    ui: &mut Ui,
    projection: &dyn Projection,
    view: &SpotView<'_>,
    gesture: &Option<Gesture>,
    p: &Painter,
    long: f64,
    active: Option<usize>,
) -> SpotGeometry {
    let photo = view.snapshot.photo;
    let mode = view.tool_overlay;
    let painting_auto = mode == tool_overlay::Mode::Auto && matches!(gesture, Some(Gesture::Paint { photo: origin, .. }) if *origin == photo);
    let moving = match gesture {
        Some(Gesture::Move { photo: origin, index, .. }) if *origin == photo => Some(*index),
        _ => None,
    };
    let mut pins = p.clone();
    if painting_auto {
        pins.set_invisible();
    }
    let mut grips = Vec::new();
    let mut bodies = Vec::new();
    let clip = p.clip_rect();
    for (i, s) in view.snapshot.spots.iter().enumerate() {
        let band = feather_band(s.mode == SpotMode::Fill, (s.size * long) as f32, s.feather as f32);
        let r = grab_radius(s, long);
        let selected = Some(i) == active;
        if !mode.shows(selected, view.pins_live) {
            continue;
        }
        let target: Vec<Pos2> = s.points.iter().map(|q| projection.screen(*q)).collect();
        let light = if selected { Stroke::new(1.25, Color32::from_white_alpha(230)) } else { Stroke::new(1.0, Color32::from_white_alpha(120)) };
        if touches(&target.iter().copied().map(api_screen).collect::<Vec<_>>(), r, api_rect(clip)) && moving != Some(i) {
            draw_spot(&pins, &target, band, light, false, selected);
        }
        let Some(&tq) = target.first() else { continue };
        if let Some(offset) = s.source_offset.filter(|_| selected) {
            let source: Vec<Pos2> = s.points.iter().map(|q| projection.screen(Point::new(q.x + offset.x, q.y + offset.y))).collect();
            if touches(&source.iter().copied().map(api_screen).collect::<Vec<_>>(), r, api_rect(clip)) {
                draw_spot(&pins, &source, band, Stroke::new(1.0, Color32::from_white_alpha(150)), true, false);
            }
            let sq = source[0];
            let dir = (tq - sq).normalized();
            let (from, by) = (sq + dir * r, (tq - sq) - dir * (2.0 * r).min((tq - sq).length()));
            p.arrow(from, by, Stroke::new(2.5, Color32::from_black_alpha(110)));
            p.arrow(from, by, Stroke::new(1.0, Color32::from_white_alpha(200)));
            register(ui, format!("spotSource:{i}"), Rect::from_center_size(sq, vec2(14.0, 14.0)));
            grips.push((i, true, sq, r));
            bodies.push(SpotBody { spot: i, source: true, points: source.iter().copied().map(api_screen).collect(), radius: r });
        }
        super::pin(&pins, tq, selected);
        register(ui, format!("spotPin:{i}"), Rect::from_center_size(tq, vec2(14.0, 14.0)));
        grips.push((i, false, tq, r));
        bodies.push(SpotBody { spot: i, source: false, points: target.iter().copied().map(api_screen).collect(), radius: r });
    }
    SpotGeometry { grips, bodies }
}

fn spot_keys(
    ui: &mut Ui,
    view: &SpotView<'_>,
    projection: &dyn Projection,
    grips: &[(usize, bool, Pos2, f32)],
    gesture: &mut Option<Gesture>,
    context: &mut RemoveContext<'_>,
) -> bool {
    let photo = view.snapshot.photo;
    for &(index, source, q, _) in grips {
        let at = projection.norm(q);
        let mut name = format!("{} {}", context.text.label("Spot"), index + 1);
        if source {
            name.push(' ');
            name.push_str(context.text.label("source"));
        }
        let size = view.snapshot.spots.get(index).map_or(0.0, |s| s.size);
        let value = format!("{}, {} {:.0}%", context.keys.position_text(at.x, at.y), context.text.label("size"), size * 100.0);
        let key = format!("spot:{index}:{}", if source { "source" } else { "target" });
        let input = context.keys.handle(ui, &key, &name, value, q);
        if (input.activated || input.delta.is_some()) && view.snapshot.active != Some(index) {
            let _ = context.host.apply(&Intent::SelectSpot { photo, index: Some(index) });
        }
        if let Some((dx, dy)) = input.delta {
            let owner = match context.host.apply(&Intent::BeginSpotEdit { photo, index }) {
                Ok(Applied::Interaction(owner)) => owner,
                _ => None,
            };
            let update = SpotUpdate { move_by: (!source).then_some((dx, dy)), move_source: source.then_some((dx, dy)), ..SpotUpdate::default() };
            let _ = context.host.apply(&Intent::UpdateSpot { photo, owner, index, update });
            let _ = context.host.apply(&Intent::EndSpotEdit { photo, owner });
            *gesture = None;
        }
    }
    let Some(mode) = lightcraft_workspace_api::detail::retouch::spot_brush(view.tool) else { return false };
    let key = Id::unique("lc-spot-placement");
    let place: (f64, f64) = ui.data(|m| m.get_temp(key)).unwrap_or((0.5, 0.5));
    let q = projection.screen(Point::new(place.0, place.1));
    let input =
        context.keys.handle(ui, "spot:new", context.text.label("New spot (Return adds it here)"), context.keys.position_text(place.0, place.1), q);
    if let Some((dx, dy)) = input.delta {
        let moved = ((place.0 + dx).clamp(0.0, 1.0), (place.1 + dy).clamp(0.0, 1.0));
        ui.data_mut(|m| m.insert_temp(key, moved));
    }
    if context.keys.has_focus(ui.ctx()) && ui.memory(|m| m.has_focus(context.keys.id("spot:new"))) {
        let long = projection.rect().width().max(projection.rect().height()) as f64;
        let r = (view.brush_size * long) as f32;
        ui.painter().circle_stroke(q, r, Stroke::new(1.0, Color32::WHITE));
    }
    if input.activated {
        let _ = context.host.apply(&Intent::AddSpot {
            photo,
            mode: SpotMode::from_key(mode).unwrap_or_default(),
            points: vec![Point::new(place.0, place.1)],
            size: view.brush_size,
            feather: view.brush_feather,
            opacity: view.brush_opacity,
        });
        return true;
    }
    false
}

/// The Remove tool on the photo: outlines, pins, selection, target/source dragging and painting.
pub fn remove_overlay(
    ui: &mut Ui,
    resp: &egui::Response,
    projection: &dyn Projection,
    view: &SpotView<'_>,
    gesture: &mut Option<Gesture>,
    context: &mut RemoveContext<'_>,
) {
    let is_measuring = measuring(ui);
    let photo = view.snapshot.photo;
    let long = f64::from(projection.rect().width().max(projection.rect().height()));
    let active = view.snapshot.active.filter(|i| *i < view.snapshot.spots.len());
    let p = ui.painter_at(view.canvas);
    let SpotGeometry { grips, bodies } = draw_spots(ui, projection, view, gesture, &p, long, active);
    if is_measuring {
        if let Some(Gesture::Paint { photo: origin, points }) = gesture
            && *origin == photo
        {
            let screen: Vec<Pos2> = points.iter().map(|q| projection.screen(*q)).collect();
            let r = (view.brush_size * long) as f32;
            let band = feather_band(view.tool == "fill", r, view.brush_feather as f32);
            draw_spot(&p, &screen, band, Stroke::new(1.25, Color32::from_white_alpha(230)), false, true);
        }
        return;
    }
    if matches!(gesture, Some(Gesture::Paint { photo: origin, .. } | Gesture::Move { photo: origin, .. }) if *origin != photo) {
        *gesture = None;
    }
    if spot_keys(ui, view, projection, &grips, gesture, context) {
        return;
    }
    let r = (view.brush_size * long) as f32;
    let band = feather_band(view.tool == "fill", r, view.brush_feather as f32);
    let hit = |q: Pos2| spot_under(&bodies, active, api_screen(q));
    let hover = resp.hover_pos().and_then(hit);
    ui.data_mut(|m| m.insert_temp(Id::unique(SPOT_BODIES), SpotBodies { photo: Some(photo), bodies: bodies.clone(), active, long }));
    let brush = lightcraft_workspace_api::detail::retouch::spot_brush(view.tool);
    if let Some(h) = resp.hover_pos() {
        if hover.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        } else if brush.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::None);
            brush_circles(&p, h, spot_band_paint(band));
        }
    }
    let press = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos());
    if resp.drag_started()
        && let Some((index, source, ..)) = press.and_then(hit)
    {
        if Some(index) != active {
            let _ = context.host.apply(&Intent::SelectSpot { photo, index: Some(index) });
        }
        let owner = match context.host.apply(&Intent::BeginSpotEdit { photo, index }) {
            Ok(Applied::Interaction(owner)) => owner,
            _ => None,
        };
        *gesture = Some(Gesture::Move { photo, index, source, owner });
    }
    if let Some(Gesture::Move { photo: origin, index, source, owner }) = gesture.clone()
        && origin == photo
    {
        if resp.dragged()
            && let Some(q) = resp.interact_pointer_pos()
        {
            let (n, n0) = (projection.norm(q), projection.norm(q - resp.drag_delta()));
            let dn = (n.x - n0.x, n.y - n0.y);
            if dn != (0.0, 0.0) {
                let update = SpotUpdate { move_by: (!source).then_some(dn), move_source: source.then_some(dn), ..SpotUpdate::default() };
                let _ = context.host.apply(&Intent::UpdateSpot { photo, owner, index, update });
            }
        }
        if resp.drag_stopped() {
            *gesture = None;
            let _ = context.host.apply(&Intent::EndSpotEdit { photo, owner });
        }
        return;
    }
    if resp.clicked()
        && let Some((index, ..)) = press.and_then(hit)
    {
        let _ = context.host.apply(&Intent::SelectSpot { photo, index: Some(index) });
        return;
    }
    if brush.is_some()
        && let Some(q) = resp.interact_pointer_pos()
        && (resp.drag_started() || resp.dragged() || resp.clicked() || resp.drag_stopped_by(egui::PointerButton::Primary))
    {
        let n = projection.norm(q);
        match gesture {
            Some(Gesture::Paint { photo: origin, points }) if *origin == photo => {
                let last = points.last().map(|l| projection.screen(*l));
                let add = last.is_none_or(|l| adds_point(api_screen(l), api_screen(q), r, resp.drag_stopped_by(egui::PointerButton::Primary)));
                if add {
                    points.push(n);
                }
            }
            _ => *gesture = Some(Gesture::Paint { photo, points: vec![n] }),
        }
    }
    if let Some(Gesture::Paint { photo: origin, points }) = gesture
        && *origin == photo
    {
        let screen: Vec<Pos2> = points.iter().map(|q| projection.screen(*q)).collect();
        draw_spot(&p, &screen, band, Stroke::new(1.25, Color32::from_white_alpha(230)), false, true);
    }
    if (resp.drag_stopped() || resp.clicked())
        && let Some(Gesture::Paint { photo: origin, points }) = gesture.take()
        && origin == photo
        && let Some(mode) = brush
    {
        let _ = context.host.apply(&Intent::AddSpot {
            photo,
            mode: SpotMode::from_key(mode).unwrap_or_default(),
            points,
            size: view.brush_size,
            feather: view.brush_feather,
            opacity: view.brush_opacity,
        });
    }
}

/// Draw the Red Eye correction ellipses and their centre pins, and handle drawing, selection and
/// pin dragging.
pub fn eye_overlay(
    ui: &mut Ui,
    resp: &egui::Response,
    projection: &dyn Projection,
    snapshot: &EyeSnapshot,
    gesture: &mut Option<EyeGesture>,
    host: &mut dyn Host,
    text: &dyn Text,
) {
    let is_measuring = measuring(ui);
    let origin = projection.screen(Point::new(0.0, 0.0));
    let per_long = projection.screen(Point::new(1.0, 0.0)).distance(origin).max(projection.screen(Point::new(0.0, 1.0)).distance(origin));
    let p = ui.painter().clone();
    let pin_points: Vec<ScreenPoint> = snapshot.eyes.iter().map(|eye| api_screen(projection.screen(eye.center))).collect();
    let mut pin_interacted = false;
    for (i, eye) in snapshot.eyes.iter().enumerate() {
        let c = projection.screen(eye.center);
        let r = vec2(eye.rx as f32 * per_long, eye.ry as f32 * per_long);
        let selected = Some(i) == snapshot.selected;
        let color = if selected { Color32::WHITE } else { Color32::from_white_alpha(150) };
        p.add(Shape::ellipse_stroke(c, r, Stroke::new(if selected { 1.5 } else { 1.0 }, color)));
        if is_measuring {
            super::pin(&p, c, selected);
            continue;
        }
        let pin_hit = Hit::new(&format!("eyePin:{i}"), format!("{} {}", text.label("Red Eye"), i + 1))
            .selected(selected)
            .drag(true)
            .id(Id::unique(("eye-pin", snapshot.photo.library, snapshot.photo.id, i)))
            .show_at(ui, Rect::from_center_size(c, vec2(EYE_PIN_RADIUS * 2.0, EYE_PIN_RADIUS * 2.0)));
        super::pin(&p, c, selected);
        if pin_hit.clicked() {
            let _ = host.apply(&Intent::SelectEye { photo: snapshot.photo, index: i });
            pin_interacted = true;
        }
        if pin_hit.drag_started() {
            pin_interacted = true;
            if snapshot.selected != Some(i) {
                let _ = host.apply(&Intent::SelectEye { photo: snapshot.photo, index: i });
            }
            if let Ok(applied) = host.apply(&Intent::BeginEyeEdit { photo: snapshot.photo, index: i }) {
                let owner = match applied {
                    Applied::Interaction(owner) => owner,
                    _ => None,
                };
                *gesture = Some(EyeGesture::Move { photo: snapshot.photo, index: i, owner });
            }
        }
        if let Some(EyeGesture::Move { photo, index, owner }) = *gesture
            && photo == snapshot.photo
            && index == i
        {
            if (pin_hit.dragged() || pin_hit.drag_ended())
                && let Some(q) = pin_hit.drag_pos()
            {
                let delta = ui.input(|input| input.pointer.delta());
                let (now, before) = (projection.norm(q), projection.norm(q - delta));
                let center = Point::new((eye.center.x + now.x - before.x).clamp(0.0, 1.0), (eye.center.y + now.y - before.y).clamp(0.0, 1.0));
                if center != eye.center {
                    let _ = host.apply(&Intent::MoveEye { photo, owner, index, center });
                }
                pin_interacted = true;
            }
            if pin_hit.drag_ended() {
                let _ = host.apply(&Intent::EndEyeEdit { photo, owner });
                *gesture = None;
                pin_interacted = true;
            }
        }
    }
    if is_measuring {
        return;
    }
    if gesture.is_some_and(|g| g.photo() != snapshot.photo) {
        *gesture = None;
    }
    if let Some(hover) = ui.input(|input| input.pointer.hover_pos()).filter(|q| projection.rect().contains(*q)) {
        let over_pin = eye_pin_under(&pin_points, snapshot.selected, api_screen(hover)).is_some();
        ui.ctx().set_cursor_icon(if over_pin || matches!(gesture, Some(EyeGesture::Move { .. })) { CursorIcon::Grab } else { CursorIcon::Crosshair });
    }
    if let Some(EyeGesture::Move { photo, owner, .. }) = *gesture
        && (!ui.input(|input| input.pointer.any_down()) || resp.drag_stopped())
    {
        let _ = host.apply(&Intent::EndEyeEdit { photo, owner });
        *gesture = None;
    }
    if pin_interacted || matches!(gesture, Some(EyeGesture::Move { .. })) {
        return;
    }
    if resp.drag_started()
        && let Some(q) = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos())
    {
        *gesture = Some(EyeGesture::Draw { photo: snapshot.photo, a: projection.norm(q) });
    }
    if let Some(EyeGesture::Draw { a, .. }) = *gesture
        && let Some(q) = resp.interact_pointer_pos()
    {
        let (a, b) = (projection.screen(a), q);
        p.add(Shape::ellipse_stroke(a.lerp(b, 0.5), ((b - a) / 2.0).abs(), Stroke::new(1.0, Color32::WHITE)));
    }
    if resp.drag_stopped() {
        if let Some(EyeGesture::Draw { photo: origin, a }) = gesture.take()
            && origin == snapshot.photo
            && let Some(q) = resp.interact_pointer_pos()
        {
            let (sa, sb) = (projection.screen(a), q);
            if let Some((rx, ry)) = eye_half_radii(api_screen(sa), api_screen(sb), per_long) {
                let c = projection.norm(sa.lerp(sb, 0.5));
                let _ = host.apply(&Intent::AddEye { photo: snapshot.photo, center: c, rx, ry, pet: snapshot.pet });
            }
        }
    } else if resp.clicked()
        && let Some(q) = resp.interact_pointer_pos()
        && let Some(i) = snapshot.eyes.iter().position(|e| eye_contains(e, api_screen(projection.screen(e.center)), per_long, api_screen(q)))
    {
        let _ = host.apply(&Intent::SelectEye { photo: snapshot.photo, index: i });
    }
}

fn api_rect(r: Rect) -> lightcraft_workspace_api::geometry::Rect {
    lightcraft_workspace_api::geometry::Rect::new(r.min.x, r.min.y, r.max.x, r.max.y)
}
