//! Face/pet/focus regions and Masking canvas overlays.
//!
//! Layout, drawing and gesture policy live here; the host executes typed intents and owns
//! selection, tool and inline-name-editor state.

use std::sync::Arc;
use std::time::Duration;

use egui::{Color32, CursorIcon, Event, Galley, Key, Painter, PointerButton, Pos2, Rect, Response, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
pub use lightcraft_workspace_api::detail::masks::RegionEdit;
use lightcraft_workspace_api::dialogs::faces::{Editor, Hints, Setup};
use lightcraft_workspace_api::{
    PhotoRef,
    detail::{
        Bounds, InteractionOwner, Point, ScreenPoint,
        brush::record_pressure,
        masks::{
            BrushStroke, EditableShape, GradientGeometry, GradientKind, Grip, MaskDrag, MaskShape, MaskSnapshot, MaskView, PLACE_GRADIENT,
            RegionKind, RegionSnapshot, component_pin, drawn_linear, drawn_radial, ellipse_point, gradient_tool, hot_region,
            linear_guide as api_linear_guide, loop_runs as api_loop_runs, mask_handle_name, move_region, moved_shape, other_pin_at, own_pin_at,
            place_label as api_place_label, radial_body_contains, radial_outline as api_radial_outline, region_handle_centers, region_handle_rects,
            remove_button as api_remove_button, resize_region, runs as api_runs, split_jumps as api_split_jumps,
        },
    },
    geometry::Rect as ApiRect,
    tool_overlay,
};

use super::{
    BrushPainter, BrushPreview, CanvasKeys, Projection, SimpleBrushPainter, api_rect, api_screen, egui_rect, egui_screen, mask_projection, pen_force,
    pin,
};
use crate::{
    form::{measuring, register},
    mask_hit::Hit,
    text::Text,
    theme::Tokens,
};

const LIVE_STROKE_EVERY: f64 = 0.12;
const MASK_DRAG_LABEL: &str = "Edit Mask";
const GRADIENT_CLICK_HINT: &str = "Drag on the photo to draw the gradient · Esc cancels";

// ------------------------------------------------------------------------ regions

/// The face name being typed in the loupe.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NameEdit {
    pub photo: u64,
    pub index: usize,
    pub text: String,
    pub fresh: bool,
}

/// One call to the host's inline face-name editor.
pub struct NameEditorRequest<'a> {
    pub at: Pos2,
    pub photo: u64,
    pub index: usize,
    pub text: &'a mut String,
    pub fresh: &'a mut bool,
    pub candidates: &'a [(String, f32)],
    pub people: &'a [String],
    pub setup: Setup,
}

/// Host bridge for the native inline face-name editor.
pub trait NameEditorHost {
    fn edit(&mut self, ctx: &egui::Context, request: NameEditorRequest<'_>) -> Editor;
}

/// Read-only inputs for the region overlay.
pub struct RegionView<'a> {
    pub snapshot: &'a RegionSnapshot,
    pub hints: Option<&'a Hints>,
    pub people: &'a [String],
    pub setup: Setup,
}

/// A face box drag in progress, kept across frames by the UI.
#[derive(Clone, Debug, PartialEq)]
pub struct RegionDrag {
    pub photo: PhotoRef,
    pub index: usize,
    /// Normalized, upright (EXIF-oriented) photo coordinates.
    pub rect: Bounds,
}

/// One laid-out region label.
#[derive(Clone)]
pub struct RegionLabel {
    pub galley: Arc<Galley>,
    pub color: Color32,
    pub fill_alpha: u8,
    pub invitation: bool,
    pub rect: Rect,
    pub caret: Option<(f32, f32)>,
}

const REGION_HANDLE_CURSORS: [CursorIcon; 8] = [
    CursorIcon::ResizeNwSe,
    CursorIcon::ResizeVertical,
    CursorIcon::ResizeNeSw,
    CursorIcon::ResizeHorizontal,
    CursorIcon::ResizeNwSe,
    CursorIcon::ResizeVertical,
    CursorIcon::ResizeNeSw,
    CursorIcon::ResizeHorizontal,
];

fn region_screen_rect(bounds: Bounds, projection: &dyn Projection) -> Rect {
    Rect::from_two_pos(projection.screen(Point::new(bounds.x0, bounds.y0)), projection.screen(Point::new(bounds.x1, bounds.y1)))
}

/// The box whose controls show, keeping the controls on the held box while a button is down.
pub fn hot_box(ui: &Ui, boxes: &[(Bounds, Rect)], dragged: Option<usize>, pointer: Option<Pos2>, clip: Rect) -> Option<usize> {
    let key = egui::Id::unique("region-hot");
    let shown = ui.data(|d| d.get_temp::<usize>(key));
    let pressed = ui.input(|i| i.pointer.any_down());
    let api_boxes: Vec<(Bounds, ApiRect)> = boxes.iter().map(|(b, r)| (*b, api_rect(*r))).collect();
    let hot = hot_region(&api_boxes, dragged, pointer.map(api_screen), api_rect(clip), shown, pressed);
    if !measuring(ui) {
        ui.data_mut(|d| match hot {
            Some(i) => {
                d.insert_temp(key, i);
            }
            None => {
                d.remove_temp::<usize>(key);
            }
        });
    }
    hot
}

fn invitation_shown(rect: Rect, label: Rect, pointer: Option<Pos2>) -> bool {
    pointer.is_some_and(|h| rect.union(label).expand(3.0).contains(h))
}

/// Lay out each face box's label without overlaps, keeping names outside the view outside it.
pub fn layout_labels(
    p: &Painter,
    view: &RegionView<'_>,
    boxes: &[(Bounds, Rect)],
    (dragging, pointer): (bool, Option<Pos2>),
    clip: Rect,
    (pad, caret): (Vec2, f32),
    words: &dyn Text,
) -> Vec<Option<RegionLabel>> {
    let t = Tokens::get(p.ctx());
    let mut placed: Vec<Rect> = boxes
        .iter()
        .filter(|(_, b)| b.intersects(clip))
        .map(|(_, b)| egui_rect(api_remove_button(api_rect(*b), api_rect(clip))).expand(2.0))
        .collect();
    let mut labels: Vec<Option<RegionLabel>> = view
        .snapshot
        .regions
        .iter()
        .enumerate()
        .map(|(index, r)| {
            let is_face = r.kind == RegionKind::Face;
            let hint = view.hints.and_then(|h| h.by_index.get(&index));
            let (text, color, fill_alpha, invitation) = match (&r.name, hint.and_then(|h| h.suggestion.as_ref())) {
                (Some(n), _) => (n.clone(), Color32::from_gray(225), 235, false),
                (None, Some((n, _))) if is_face => (format!("{n}?"), Color32::from_gray(185), 200, false),
                (None, None) if is_face && !dragging => (words.label("Add name").to_string(), Color32::from_gray(150), 190, true),
                _ => return None,
            };
            let galley = p.layout_no_wrap(text, t.font(13.0), color);
            if invitation {
                return Some(RegionLabel { galley, color, fill_alpha, invitation, rect: Rect::NOTHING, caret: None });
            }
            let placed_api: Vec<ApiRect> = placed.iter().map(|r| api_rect(*r)).collect();
            let size = (galley.size().x + pad.x * 2.0, galley.size().y + pad.y * 2.0);
            let (rect, tip) = api_place_label(api_rect(boxes[index].1), size, api_rect(clip), &placed_api, caret);
            let rect = egui_rect(rect);
            if boxes[index].1.intersects(clip) {
                placed.push(rect);
            }
            Some(RegionLabel { galley, color, fill_alpha, invitation, rect, caret: tip })
        })
        .collect();
    for (index, label) in labels.iter_mut().enumerate() {
        if let Some(l) = label.as_mut().filter(|l| l.invitation) {
            let placed_api: Vec<ApiRect> = placed.iter().map(|r| api_rect(*r)).collect();
            let size = (l.galley.size().x + pad.x * 2.0, l.galley.size().y + pad.y * 2.0);
            let (rect, tip) = api_place_label(api_rect(boxes[index].1), size, api_rect(clip), &placed_api, caret);
            (l.rect, l.caret) = (egui_rect(rect), tip);
            if boxes[index].1.intersects(clip) && invitation_shown(boxes[index].1, l.rect, pointer) {
                placed.push(l.rect);
            }
        }
    }
    labels
}

fn region_body_drag(
    ui: &mut Ui,
    projection: &dyn Projection,
    rect: Rect,
    (photo, index, norm): (PhotoRef, usize, Bounds),
    orientation: lightcraft_workspace_api::detail::masks::Orientation,
    drag_key: egui::Id,
    move_label: &str,
) -> Option<RegionEdit> {
    let body_key = egui::Id::unique(("region-body", index));
    let body = Hit::new(&format!("regionBody:{index}"), move_label).drag(true).pointer_only(true).show_at(ui, rect);
    if body.drag_started() {
        let press = ui.input(|i| i.pointer.press_origin()).unwrap_or_else(|| body.interact_pointer_pos().unwrap_or(rect.center()));
        let start = projection.norm(press);
        ui.data_mut(|d| d.insert_temp(body_key, (start, norm)));
    }
    if body.dragged() || body.drag_ended() {
        let pos = body.drag_pos();
        let shown = ui.data(|d| d.get_temp::<(Point, Bounds)>(body_key));
        if let (Some(pp), Some((start, shown))) = (pos, shown) {
            let now = projection.norm(pp);
            let moved = move_region(shown, start, now);
            if moved == shown {
                if ui.data(|d| d.get_temp::<RegionDrag>(drag_key).is_some()) {
                    ui.data_mut(|d| d.remove::<RegionDrag>(drag_key));
                }
            } else {
                ui.data_mut(|d| {
                    d.insert_temp(drag_key, RegionDrag { photo, index, rect: orientation.inverse().map_bounds(moved) });
                });
            }
            ui.ctx().request_repaint();
        }
    }
    if !body.drag_ended() {
        return None;
    }
    let edit = ui.data(|d| d.get_temp::<RegionDrag>(drag_key)).map(|d| RegionEdit::Resize(d.index, d.rect));
    ui.data_mut(|d| {
        d.remove::<RegionDrag>(drag_key);
        d.remove_temp::<(Point, Bounds)>(body_key);
    });
    edit
}

/// Draw the photo's face, pet and focus regions and interact with the hovered box.
pub fn region_overlay(
    ui: &mut Ui,
    p: &Painter,
    projection: &dyn Projection,
    view: &RegionView<'_>,
    editing: &mut Option<NameEdit>,
    names: &mut dyn NameEditorHost,
    words: &dyn Text,
) -> Option<RegionEdit> {
    let snapshot = view.snapshot;
    let clip = p.clip_rect();
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let is_measuring = measuring(ui);
    let drag_key = egui::Id::unique("region-drag");
    let all = &snapshot.regions;
    let stored = ui.data(|d| d.get_temp::<RegionDrag>(drag_key));
    let stored_present = stored.is_some();
    let live = stored.filter(|d| d.photo == snapshot.photo && d.index < all.len());
    if stored_present && live.is_none() && !is_measuring {
        ui.data_mut(|d| d.remove::<RegionDrag>(drag_key));
    }
    let boxes: Vec<(Bounds, Rect)> = all
        .iter()
        .enumerate()
        .map(|(index, region)| {
            let upright = live.as_ref().filter(|d| d.index == index).map_or(region.rect, |d| d.rect);
            let norm = snapshot.orientation.map_bounds(upright);
            (norm, region_screen_rect(norm, projection))
        })
        .collect();
    let hot = hot_box(ui, &boxes, live.as_ref().map(|d| d.index), pointer, clip);
    let (pad, caret) = (vec2(14.0, 7.0), 5.0);
    let labels = layout_labels(p, view, &boxes, (live.is_some(), pointer), clip, (pad, caret), words);
    let mut edit = None;
    for index in (0..all.len()).filter(|i| Some(*i) != hot).chain(hot) {
        let r = &all[index];
        let dragging = live.as_ref().filter(|d| d.index == index);
        let (norm, rect) = boxes[index];
        let on_top = hot == Some(index);
        p.rect_stroke(rect.expand(1.0), 0.0, Stroke::new(1.0, Color32::from_black_alpha(190)), StrokeKind::Outside);
        p.rect_stroke(rect, 0.0, Stroke::new(1.0, Color32::WHITE), StrokeKind::Outside);
        if !is_measuring {
            if snapshot.movable
                && let Some(moved) =
                    region_body_drag(ui, projection, rect, (snapshot.photo, index, norm), snapshot.orientation, drag_key, words.label("Move region"))
            {
                edit = Some(moved);
            }
            if dragging.is_some() || (live.is_none() && on_top) {
                for (h, c) in region_handle_centers(api_rect(rect)).into_iter().enumerate() {
                    let c = egui_screen(c);
                    let resp = Hit::new(&format!("regionHandle:{index}:{h}"), words.label("Resize region"))
                        .drag(true)
                        .pointer_only(true)
                        .show_at(ui, Rect::from_center_size(c, vec2(14.0, 14.0)));
                    if (resp.hovered() || resp.dragged())
                        && let Some(cursor) = REGION_HANDLE_CURSORS.get(h)
                    {
                        ui.ctx().set_cursor_icon(*cursor);
                    }
                    let sq = Rect::from_center_size(
                        c,
                        vec2(lightcraft_workspace_api::detail::masks::HANDLE_SQUARE, lightcraft_workspace_api::detail::masks::HANDLE_SQUARE),
                    );
                    let lit = resp.hovered() || resp.dragged();
                    p.rect_filled(sq, 0.0, if lit { Color32::from_rgb(120, 190, 255) } else { Color32::WHITE });
                    p.rect_stroke(sq, 0.0, Stroke::new(1.0, Color32::from_black_alpha(220)), StrokeKind::Outside);
                    if resp.dragged()
                        && let Some(pp) = resp.drag_pos()
                    {
                        let n = egui_rect(resize_region(api_rect(rect), h, api_screen(pp), 12.0));
                        let (a, b) = (projection.norm(n.min), projection.norm(n.max));
                        let shown = Bounds::new(a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y)).clamped_unit();
                        let new = snapshot.orientation.inverse().map_bounds(shown);
                        ui.data_mut(|d| d.insert_temp(drag_key, RegionDrag { photo: snapshot.photo, index, rect: new }));
                        ui.ctx().request_repaint();
                    }
                    if resp.drag_ended() {
                        if let Some(d) = ui.data(|d| d.get_temp::<RegionDrag>(drag_key)) {
                            edit = Some(RegionEdit::Resize(d.index, d.rect));
                        }
                        ui.data_mut(|d| d.remove::<RegionDrag>(drag_key));
                    }
                }
            }
            if dragging.is_none() && live.is_none() && on_top {
                let xr = egui_rect(api_remove_button(api_rect(rect), api_rect(clip)));
                let resp = Hit::new(&format!("regionRemove:{index}"), words.label("Remove region")).show_at(ui, xr);
                let fill = Color32::from_black_alpha(if resp.hovered() { 235 } else { 190 });
                p.rect_filled(xr, 2.0, fill);
                p.rect_stroke(xr, 2.0, Stroke::new(1.0, Color32::from_white_alpha(120)), StrokeKind::Inside);
                let (c, m) = (xr.center(), 3.5);
                let cross = Stroke::new(1.4, if resp.hovered() { Color32::WHITE } else { Color32::from_gray(210) });
                p.line_segment([c - vec2(m, m), c + vec2(m, m)], cross);
                p.line_segment([c - vec2(m, -m), c + vec2(m, -m)], cross);
                if resp.on_hover_text(words.label("Remove this face box (undo with Edit → Undo)")).clicked() {
                    edit = Some(RegionEdit::Remove(index));
                }
            }
        }
        let Some(label) = labels[index].clone() else { continue };
        let is_face = r.kind == RegionKind::Face;
        let hint = view.hints.and_then(|h| h.by_index.get(&index));
        let editing_this = editing.as_ref().is_some_and(|e| e.photo == snapshot.photo.id && e.index == index);
        if label.invitation && !(editing_this || invitation_shown(rect, label.rect, pointer)) {
            continue;
        }
        let fill = Color32::from_rgba_unmultiplied(56, 56, 56, label.fill_alpha);
        p.rect_filled(label.rect, 3.0, fill);
        p.rect_stroke(label.rect, 3.0, Stroke::new(1.0, Color32::from_black_alpha(160)), StrokeKind::Inside);
        if let Some((tip, base)) = label.caret {
            let cx = rect.center().x.clamp(label.rect.left() + caret + 4.0, label.rect.right() - caret - 4.0);
            p.add(Shape::convex_polygon(vec![pos2(cx - caret, base), pos2(cx + caret, base), pos2(cx, tip)], fill, Stroke::NONE));
        }
        p.galley(label.rect.min + pad, label.galley.clone(), label.color);
        if !is_measuring && is_face && live.is_none() {
            let resp = Hit::new(&format!("regionLabel:{index}"), words.label("Click to name this face")).show_at(ui, label.rect);
            if resp.on_hover_text(words.label("Click to name this face")).clicked() {
                let start = r.name.clone().or_else(|| hint.and_then(|h| h.suggestion.as_ref().map(|(n, _)| n.clone()))).unwrap_or_default();
                *editing = Some(NameEdit { photo: snapshot.photo.id, index, text: start, fresh: true });
            }
        }
        if !is_measuring
            && editing_this
            && let Some(e) = editing.as_mut()
        {
            let candidates = hint.map(|h| h.candidates.as_slice()).unwrap_or(&[]);
            let at = pos2(label.rect.left(), label.rect.bottom().max(rect.bottom()) + 8.0);
            let outcome = names.edit(
                ui.ctx(),
                NameEditorRequest {
                    at,
                    photo: snapshot.photo.id,
                    index,
                    text: &mut e.text,
                    fresh: &mut e.fresh,
                    candidates,
                    people: view.people,
                    setup: view.setup,
                },
            );
            match outcome {
                Editor::Submit(name) => edit = Some(RegionEdit::Name(index, name)),
                Editor::Setup => edit = Some(RegionEdit::SetUp),
                Editor::Cancel => *editing = None,
                Editor::Open => {}
            }
        }
    }
    edit
}

// ------------------------------------------------------------------------ masks

/// The brush stroke being painted on a mask, kept across frames by the host.
#[derive(Clone, Debug, PartialEq)]
pub struct BrushState {
    pub photo: PhotoRef,
    pub points: Vec<Point>,
    pub pressure: Vec<f32>,
    pub live: Option<(f64, usize)>,
    pub owner: Option<InteractionOwner>,
}

/// A mask handle or brush gesture carried across frames.
#[derive(Clone, Debug, PartialEq)]
pub enum Gesture {
    Handle(MaskDrag),
    Brush(BrushState),
}

/// What the host did with a mask intent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Applied {
    Done,
    Interaction(Option<InteractionOwner>),
}

/// Host bridge for typed mask intents and session reads after an interaction begins.
pub trait Host {
    fn apply(&mut self, intent: &lightcraft_workspace_api::detail::masks::Intent) -> Result<Applied, String>;
    fn current_shape(&self, photo: PhotoRef, mask: u32, component: usize) -> Option<EditableShape>;
    fn current_on_photo(&self, photo: PhotoRef, mask: u32) -> Option<bool>;
    fn created_component(&self, photo: PhotoRef) -> Option<(u32, usize, EditableShape)>;
    fn focus_component(&mut self, mask: u32, component: usize);
    fn hover_mask(&mut self, mask: Option<u32>);
    fn clear_tool(&mut self);
    fn toast(&mut self, ctx: &egui::Context, message: &str);
    fn toast_error(&mut self, ctx: &egui::Context, message: &str);
}

/// All per-pass inputs for the Masking canvas.
pub struct Canvas<'a> {
    pub ui: &'a mut Ui,
    pub resp: &'a Response,
    pub projection: &'a dyn Projection,
    pub snapshot: &'a MaskSnapshot,
    pub view: &'a MaskView<'a>,
    pub clip: Rect,
    pub gesture: &'a mut Option<Gesture>,
    pub painter: &'a mut dyn BrushPainter,
    pub host: &'a mut dyn Host,
    pub keys: &'a mut dyn CanvasKeys,
    pub words: &'a dyn Text,
}

#[derive(Clone, Copy, Debug)]
struct MaskHandle {
    mask: u32,
    comp: usize,
    handle: u8,
    at: Point,
    on_pane: Option<Pos2>,
}

struct OutlineContext<'a> {
    ui: &'a Ui,
    p: &'a Painter,
    projection: &'a dyn Projection,
    long: (f64, f64),
}

fn component_outline(ctx: &OutlineContext<'_>, at: (u32, usize), shape: &MaskShape, sel: bool, handles: &mut Vec<MaskHandle>) {
    let (mask, ci) = at;
    let stroke_a: u8 = if sel { 230 } else { 170 };
    match shape {
        MaskShape::Radial { center, rx, ry, angle, .. } => {
            let mapper = |p: Point| ctx.projection.try_screen(p).map(api_screen);
            for run in api_radial_outline(*center, *rx, *ry, *angle, ctx.long, &mapper) {
                ctx.p.add(Shape::line(run.into_iter().map(egui_screen).collect(), Stroke::new(1.5, Color32::from_white_alpha(stroke_a))));
            }
            if sel {
                let on_pane = |n: Point| ctx.projection.try_screen(n).filter(|q| ctx.p.clip_rect().contains(*q));
                for (i, a_deg) in [0.0_f64, 90.0, 180.0, 270.0].into_iter().enumerate() {
                    let n = ellipse_point(*center, *rx, *ry, *angle, a_deg.to_radians(), ctx.long);
                    let q = on_pane(n);
                    if let Some(q) = q {
                        ctx.p.circle_stroke(q, 5.0, Stroke::new(1.5, Color32::WHITE));
                        register(ctx.ui, format!("maskHandle:{mask}:{ci}:{}", i + 1), Rect::from_center_size(q, vec2(14.0, 14.0)));
                    }
                    handles.push(MaskHandle { mask, comp: ci, handle: i as u8 + 1, at: n, on_pane: q });
                }
                let (s, co) = angle.to_radians().sin_cos();
                let rot_r = rx + 0.08;
                let rot_n = Point::new(center.x + (rot_r * co) * ctx.long.0, center.y + (rot_r * s) * ctx.long.1);
                let rot_q = on_pane(rot_n);
                let h1_q = on_pane(Point::new(center.x + (rx * co) * ctx.long.0, center.y + (rx * s) * ctx.long.1));
                if let Some(rot_q) = rot_q {
                    if let Some(h1_q) = h1_q {
                        ctx.p.line_segment([h1_q, rot_q], Stroke::new(1.0, Color32::from_white_alpha(200)));
                    }
                    ctx.p.circle_stroke(rot_q, 4.0, Stroke::new(1.5, Color32::WHITE));
                    register(ctx.ui, format!("maskHandle:{mask}:{ci}:5"), Rect::from_center_size(rot_q, vec2(14.0, 14.0)));
                }
                handles.push(MaskHandle { mask, comp: ci, handle: 5, at: rot_n, on_pane: rot_q });
            }
        }
        MaskShape::Linear { start, end } => {
            let (a, b) = (ctx.projection.screen(*start), ctx.projection.screen(*end));
            let (a1, a2): (u8, u8) = if sel { (230, 110) } else { (170, 80) };
            for (at, alpha) in [(*start, a1), (*end, a2)] {
                let guide = |p: Point| api_screen(ctx.projection.screen(p));
                let try_guide = |p: Point| ctx.projection.try_screen(p).map(api_screen);
                for run in api_linear_guide(*start, *end, at, ctx.long, ctx.projection.warped(), &guide, &try_guide) {
                    let guide = ctx.p.with_clip_rect(ctx.projection.rect());
                    let run: Vec<Pos2> = run.into_iter().map(egui_screen).collect();
                    guide.add(Shape::line(run.clone(), Stroke::new(2.5, Color32::from_black_alpha(alpha / 2))));
                    guide.add(Shape::line(run, Stroke::new(1.0, Color32::from_white_alpha(alpha))));
                }
            }
            if sel {
                for (i, (n, q)) in [(*start, a), (*end, b)].into_iter().enumerate() {
                    let q = ctx.p.clip_rect().contains(q).then_some(q);
                    if let Some(q) = q {
                        ctx.p.circle_stroke(q, 5.0, Stroke::new(1.5, Color32::WHITE));
                        register(ctx.ui, format!("maskHandle:{mask}:{ci}:{i}"), Rect::from_center_size(q, vec2(14.0, 14.0)));
                    }
                    handles.push(MaskHandle { mask, comp: ci, handle: i as u8 + 1, at: n, on_pane: q });
                }
            }
        }
        _ => {}
    }
}

fn handle_dot(p: &Painter, q: Pos2) {
    p.circle_filled(q, 5.0, Color32::from_black_alpha(160));
    p.circle_stroke(q, 5.0, Stroke::new(1.0, Color32::from_black_alpha(135)));
    p.circle_stroke(q, 4.0, Stroke::new(1.25, Color32::WHITE));
}

fn object_marks(p: &Painter, projection: &dyn Projection, snapshot: &MaskSnapshot, active: Option<u32>) {
    let pending = snapshot.pending.as_ref();
    for m in snapshot.masks.iter().filter(|m| Some(m.id) == active) {
        let map = mask_projection(projection, m.on_photo);
        for (k, c) in m.components.iter().enumerate() {
            if let MaskShape::Object { hint, exclude, .. } = &c.shape {
                let (hint, exclude) = match pending.filter(|q| (q.mask, q.component) == (m.id, k)) {
                    Some(q) => (&q.hint, &q.exclude),
                    None => (hint, exclude),
                };
                for (pts, col) in [(hint, Color32::from_rgb(40, 200, 90)), (exclude, Color32::from_rgb(230, 60, 60))] {
                    for pt in pts {
                        let q = map.screen(*pt);
                        p.circle_filled(q, 5.0, col);
                        handle_dot(p, q);
                    }
                }
            }
        }
    }
}

struct KeyContext<'a> {
    ui: &'a mut Ui,
    projection: &'a dyn Projection,
    snapshot: &'a MaskSnapshot,
    clip: Rect,
    armed: bool,
    host: &'a mut dyn Host,
    keys: &'a mut dyn CanvasKeys,
    words: &'a dyn Text,
}

fn mask_keys(ctx: &mut KeyContext<'_>, handles: &[MaskHandle]) {
    let long = frame_long_norm(ctx.projection);
    for &MaskHandle { mask: mid, comp: ci, handle, at, on_pane } in handles {
        let Some(m) = ctx.snapshot.masks.iter().find(|m| m.id == mid) else { continue };
        let Some(shape) = m.components.get(ci).map(|c| &c.shape) else { continue };
        let map = mask_projection(ctx.projection, m.on_photo);
        let key = format!("mask:{mid}:{ci}:{handle}");
        let q = match on_pane {
            Some(q) => q,
            None if ctx.ui.ctx().memory(|mem| mem.has_focus(ctx.keys.id(&key))) => ctx.clip.clamp(map.screen(at)),
            None => continue,
        };
        let mask_name = if m.name.trim().is_empty() { format!("{} {mid}", ctx.words.label("Mask")) } else { m.name.clone() };
        let name = format!("{mask_name} {}", ctx.words.label(mask_handle_name(shape, handle)));
        let value = ctx.keys.position_text(at.x, at.y);
        let keys = ctx.keys.handle(ctx.ui, &key, &name, value, q);
        if ctx.armed {
            continue;
        }
        if keys.activated && ctx.snapshot.active != Some(mid) {
            let _ = ctx.host.apply(&lightcraft_workspace_api::detail::masks::Intent::Select { photo: ctx.snapshot.photo, id: Some(mid) });
        }
        let Some((dx, dy)) = keys.delta else { continue };
        if ctx.snapshot.active != Some(mid) {
            let _ = ctx.host.apply(&lightcraft_workspace_api::detail::masks::Intent::Select { photo: ctx.snapshot.photo, id: Some(mid) });
        }
        let owner = match ctx
            .host
            .apply(&lightcraft_workspace_api::detail::masks::Intent::BeginInteraction { photo: ctx.snapshot.photo, label: MASK_DRAG_LABEL })
        {
            Ok(Applied::Interaction(owner)) => owner,
            _ => None,
        };
        let (shape_now, now) = match (ctx.host.current_shape(ctx.snapshot.photo, mid, ci), ctx.host.current_on_photo(ctx.snapshot.photo, mid)) {
            (Some(s), Some(on)) => (Some(s), mask_projection(ctx.projection, on)),
            (Some(s), None) => (Some(s), map),
            _ => (EditableShape::from_snapshot(shape), map),
        };
        let Some(shape_now) = shape_now else { continue };
        let at = if now.warped() == map.warped() { at } else { now.norm(map.screen(at)) };
        let to = Point::new(at.x + dx, at.y + dy);
        let new_shape = moved_shape(&shape_now, handle, Point::new(dx, dy), to, long, false, false);
        let _ = ctx.host.apply(&lightcraft_workspace_api::detail::masks::Intent::UpdateShape {
            photo: ctx.snapshot.photo,
            owner,
            mask: mid,
            component: ci,
            shape: new_shape,
        });
        let _ = ctx.host.apply(&lightcraft_workspace_api::detail::masks::Intent::EndInteraction { photo: ctx.snapshot.photo, owner });
    }
}

fn gradient_wait_release() -> egui::Id {
    egui::Id::unique("lc-gradient-wait-release")
}

fn gradient_press() -> egui::Id {
    egui::Id::unique("lc-gradient-press")
}

/// Memory key: a gradient tool was picked while a press was down, so that press draws nothing.
pub fn gradient_wait_release_id() -> egui::Id {
    gradient_wait_release()
}

/// Memory key: where the press the photo took began while a gradient tool is picked.
pub fn gradient_press_id() -> egui::Id {
    gradient_press()
}

/// Parse `draw:linear`, `draw:radial`, `draw:linear:subtract`, and similar tool ids.
pub fn gradient_tool_id(tool: &str) -> Option<(&str, Option<&str>)> {
    gradient_tool(tool)
}

fn photo_press(ui: &Ui, resp: &Response) -> Option<Pos2> {
    let key = gradient_press();
    if ui.input(|i| i.pointer.primary_pressed()) {
        let at = ui.input(|i| i.pointer.press_origin()).filter(|_| resp.is_pointer_button_down_on());
        ui.data_mut(|d| {
            if let Some(p) = at {
                d.insert_temp(key, p);
            } else {
                d.remove::<Pos2>(key);
            }
        });
    }
    ui.data(|d| d.get_temp::<Pos2>(key))
}

/// Where a primary release among this frame's events let go.
fn released_at(ui: &Ui) -> Option<Pos2> {
    ui.input(|i| {
        i.events.iter().find_map(|e| match e {
            Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, .. } => Some(*pos),
            _ => None,
        })
    })
}

/// Whether a press at `at` lands on the pane the photo shows in.
pub fn press_in_clip(clip: Rect, at: Option<Pos2>) -> bool {
    at.is_some_and(|q| clip.contains(q))
}

/// Where the primary press that ended in a click began, kept across the release frame.
pub fn click_press_origin(ui: &Ui, id: egui::Id) -> Option<Pos2> {
    let key = id.with("press-origin");
    if ui.input(|i| i.pointer.primary_pressed()) {
        let at = ui
            .input(|i| {
                i.events.iter().rev().find_map(|e| match e {
                    Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, .. } => Some(*pos),
                    _ => None,
                })
            })
            .or_else(|| ui.input(|i| i.pointer.press_origin()));
        ui.data_mut(|d| match at {
            Some(p) => {
                d.insert_temp(key, p);
            }
            None => {
                d.remove::<Pos2>(key);
            }
        });
    }
    ui.data(|d| d.get_temp::<Pos2>(key))
}

struct GradientContext<'a> {
    ui: &'a mut Ui,
    resp: &'a Response,
    projection: &'a dyn Projection,
    clip: Rect,
    snapshot: &'a MaskSnapshot,
    view: &'a MaskView<'a>,
    kind: GradientKind,
    op: Option<&'static str>,
    gesture: &'a mut Option<Gesture>,
    host: &'a mut dyn Host,
    keys: &'a mut dyn CanvasKeys,
    words: &'a dyn Text,
}

fn draw_gradient(ctx: &mut GradientContext<'_>) {
    let photo = ctx.snapshot.photo;
    let active = ctx.snapshot.active;
    let focused = ctx.view.focused_component;
    let key_name = ctx.words.label(ctx.kind.label());
    let value = ctx.keys.position_text(0.5, 0.5);
    let keys = ctx.keys.handle(ctx.ui, "mask:new", key_name, value, ctx.projection.screen(Point::new(0.5, 0.5)));
    let press = photo_press(ctx.ui, ctx.resp);
    let _ = click_press_origin(ctx.ui, ctx.resp.id);
    if keys.activated {
        ctx.host.clear_tool();
        let intent = lightcraft_workspace_api::detail::masks::Intent::DrawGradient {
            photo,
            owner: None,
            mask: active,
            component: focused,
            kind: ctx.kind,
            op: ctx.op,
            geometry: None,
        };
        if let Err(e) = ctx.host.apply(&intent) {
            ctx.host.toast(ctx.ui.ctx(), &e);
        }
        return;
    }
    if ctx.resp.hovered() {
        ctx.ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
    }
    let wait = gradient_wait_release();
    if ctx.ui.data(|d| d.get_temp::<bool>(wait)).unwrap_or(false) {
        if ctx.ui.input(|i| i.pointer.any_down()) {
            return;
        }
        ctx.ui.data_mut(|d| d.remove::<bool>(wait));
        return;
    }
    if ctx.resp.clicked() {
        ctx.host.toast(ctx.ui.ctx(), ctx.words.label(GRADIENT_CLICK_HINT));
        return;
    }
    let let_go = released_at(ctx.ui).and_then(|b| {
        ctx.ui.data_mut(|d| d.remove::<Pos2>(gradient_press()));
        Some((press?, b))
    });
    let (a, b, stopped) = match let_go {
        Some((a, b)) => (a, b, true),
        None => {
            let (Some(a), Some(b)) = (ctx.ui.input(|i| i.pointer.press_origin()), ctx.resp.interact_pointer_pos()) else { return };
            if !ctx.resp.dragged() {
                return;
            }
            (a, b, false)
        }
    };
    if !press_in_clip(ctx.clip, Some(a)) {
        return;
    }
    if a.distance(b) < 2.0 {
        if stopped {
            ctx.host.toast(ctx.ui.ctx(), ctx.words.label(GRADIENT_CLICK_HINT));
        }
        return;
    }
    ctx.host.clear_tool();
    let begin = lightcraft_workspace_api::detail::masks::Intent::BeginInteraction {
        photo,
        label: if ctx.op.is_some() { MASK_DRAG_LABEL } else { "Add Mask" },
    };
    let owner = match ctx.host.apply(&begin) {
        Ok(Applied::Interaction(owner)) => owner,
        _ => None,
    };
    let on_photo = ctx.op.is_none() || active.and_then(|m| ctx.host.current_on_photo(photo, m)).unwrap_or(true);
    let map = mask_projection(ctx.projection, on_photo);
    let a = map.norm(a);
    let b = map.norm(b);
    let long = frame_long_norm(ctx.projection);
    let (alt, shift) = ctx.ui.input(|i| (i.modifiers.alt, i.modifiers.shift));
    let (geometry, handle) = match ctx.kind {
        GradientKind::Linear => {
            let (start, end) = drawn_linear(a, b, long, alt, shift);
            (GradientGeometry::Linear { start, end }, 7)
        }
        GradientKind::Radial => {
            let (center, rx, ry) = drawn_radial(a, b, long, alt, shift);
            (GradientGeometry::Radial { center, rx, ry }, 6)
        }
    };
    let intent = lightcraft_workspace_api::detail::masks::Intent::DrawGradient {
        photo,
        owner,
        mask: active,
        component: focused,
        kind: ctx.kind,
        op: ctx.op,
        geometry: Some(geometry),
    };
    if let Err(e) = ctx.host.apply(&intent) {
        let _ = ctx.host.apply(&lightcraft_workspace_api::detail::masks::Intent::EndInteraction { photo, owner });
        ctx.host.toast(ctx.ui.ctx(), &e);
        return;
    }
    let made = ctx.host.created_component(photo);
    match made {
        Some((mask, comp, original)) if !stopped => {
            *ctx.gesture = Some(Gesture::Handle(MaskDrag { photo, mask, component: comp, handle, original, owner }));
        }
        _ => {
            let _ = ctx.host.apply(&lightcraft_workspace_api::detail::masks::Intent::EndInteraction { photo, owner });
        }
    }
}

struct GripContext<'a> {
    ui: &'a mut Ui,
    resp: &'a Response,
    projection: &'a dyn Projection,
    snapshot: &'a MaskSnapshot,
    view: &'a MaskView<'a>,
    clip: Rect,
    grips: &'a [Grip],
    gesture: &'a mut Option<Gesture>,
    host: &'a mut dyn Host,
}

fn grip_gestures(ctx: &mut GripContext<'_>) {
    let long = frame_long_norm(ctx.projection);
    let active = ctx.snapshot.active;
    let placing = ctx.view.placing();
    let grips = ctx.grips;
    if placing && ctx.resp.hovered() {
        ctx.ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
    }
    let hit = |q: Pos2| {
        grips
            .iter()
            .filter(|g| g.at.distance(api_screen(q)) < 10.0)
            .min_by(|a, b| {
                (Some(a.mask) != active, a.at.distance(api_screen(q)))
                    .partial_cmp(&(Some(b.mask) != active, b.at.distance(api_screen(q))))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .copied()
    };
    let press = click_press_origin(ctx.ui, ctx.resp.id);
    if ctx.resp.clicked()
        && let Some(q) = ctx.resp.interact_pointer_pos()
        && press_in_clip(ctx.clip, press)
        && let Some(g) = hit(q)
    {
        if Some(g.mask) != active {
            let _ = ctx.host.apply(&lightcraft_workspace_api::detail::masks::Intent::Select { photo: ctx.snapshot.photo, id: Some(g.mask) });
        }
        if ctx.view.workflow_active && ctx.snapshot.masks.iter().any(|m| m.id == g.mask && m.components.len() > 1) {
            ctx.host.focus_component(g.mask, g.component);
        }
    }
    if ctx.resp.drag_started()
        && let Some(q) = ctx.ui.input(|i| i.pointer.press_origin()).or(ctx.resp.interact_pointer_pos())
        && press_in_clip(ctx.clip, Some(q))
    {
        let mut grip = hit(q).map(|g| (g.mask, g.component, g.handle));
        if grip.is_none()
            && let Some(m) = ctx.snapshot.masks.iter().find(|m| Some(m.id) == active)
        {
            let map = mask_projection(ctx.projection, m.on_photo);
            let at = map.norm(q);
            if placing {
                let ci = ctx.view.focused_component.unwrap_or(0);
                if let Some(shape) = m.components.get(ci).map(|c| &c.shape)
                    && matches!((ctx.view.tool, shape), ("linear", MaskShape::Linear { .. }) | ("radial", MaskShape::Radial { .. }))
                {
                    grip = Some((m.id, ci, PLACE_GRADIENT));
                }
            }
            if grip.is_none()
                && let Some(ci) = ctx.view.focused_component
                && let Some(c) = m.components.get(ci)
            {
                let editable = EditableShape::from_snapshot(&c.shape);
                let inside = editable.as_ref().is_some_and(|s| matches!(s, EditableShape::Linear { .. }) || radial_body_contains(s, at, long));
                grip = inside.then_some((m.id, ci, 0));
            }
            if grip.is_none()
                && ctx.view.focused_component.is_none()
                && let Some(ci) =
                    m.components.iter().position(|c| EditableShape::from_snapshot(&c.shape).is_some_and(|s| radial_body_contains(&s, at, long)))
            {
                grip = Some((m.id, ci, 0));
            }
            if grip.is_none()
                && ctx.view.focused_component.is_none()
                && m.components.first().is_some_and(|c| matches!(c.shape, MaskShape::Linear { .. }))
            {
                grip = Some((m.id, 0, 0));
            }
        }
        if let Some((mask, comp, handle)) = grip
            && ctx.snapshot.masks.iter().find(|m| m.id == mask).and_then(|m| m.components.get(comp)).is_some()
        {
            if placing {
                ctx.host.clear_tool();
            }
            if Some(mask) != active {
                let _ = ctx.host.apply(&lightcraft_workspace_api::detail::masks::Intent::Select { photo: ctx.snapshot.photo, id: Some(mask) });
            }
            let owner = match ctx
                .host
                .apply(&lightcraft_workspace_api::detail::masks::Intent::BeginInteraction { photo: ctx.snapshot.photo, label: MASK_DRAG_LABEL })
            {
                Ok(Applied::Interaction(owner)) => owner,
                _ => None,
            };
            let original = ctx.host.current_shape(ctx.snapshot.photo, mask, comp).or_else(|| {
                ctx.snapshot
                    .masks
                    .iter()
                    .find(|m| m.id == mask)
                    .and_then(|m| m.components.get(comp))
                    .and_then(|c| EditableShape::from_snapshot(&c.shape))
            });
            if let Some(original) = original {
                *ctx.gesture = Some(Gesture::Handle(MaskDrag { photo: ctx.snapshot.photo, mask, component: comp, handle, original, owner }));
            }
        }
    }
    let stopped = ctx.resp.drag_stopped() && matches!(ctx.gesture, Some(Gesture::Handle(_)));
    if (ctx.resp.dragged() || stopped)
        && let Some(Gesture::Handle(drag)) = ctx.gesture.clone()
        && let Some(q) = ctx.resp.interact_pointer_pos()
    {
        if drag.photo != ctx.snapshot.photo {
            *ctx.gesture = None;
            return;
        }
        let on_photo = ctx
            .host
            .current_on_photo(ctx.snapshot.photo, drag.mask)
            .unwrap_or_else(|| ctx.snapshot.masks.iter().find(|m| m.id == drag.mask).is_none_or(|m| m.on_photo));
        let map = mask_projection(ctx.projection, on_photo);
        let n = map.norm(q);
        let press_origin = ctx.ui.input(|i| i.pointer.press_origin()).or(press).unwrap_or(q);
        let n0 = map.norm(press_origin);
        let dn = Point::new(n.x - n0.x, n.y - n0.y);
        let (alt, shift) = ctx.ui.input(|i| (i.modifiers.alt, i.modifiers.shift));
        let new_shape = moved_shape(&drag.original, drag.handle, dn, n, long, alt, shift);
        let _ = ctx.host.apply(&lightcraft_workspace_api::detail::masks::Intent::UpdateShape {
            photo: ctx.snapshot.photo,
            owner: drag.owner,
            mask: drag.mask,
            component: drag.component,
            shape: new_shape,
        });
    }
    if stopped && let Some(Gesture::Handle(drag)) = ctx.gesture.take() {
        let _ = ctx.host.apply(&lightcraft_workspace_api::detail::masks::Intent::EndInteraction { photo: ctx.snapshot.photo, owner: drag.owner });
    }
}

struct ObjectContext<'a> {
    ui: &'a mut Ui,
    resp: &'a Response,
    projection: &'a dyn Projection,
    snapshot: &'a MaskSnapshot,
    grips: &'a [Grip],
    clip: Rect,
    host: &'a mut dyn Host,
}

fn object_drag(ctx: &mut ObjectContext<'_>) {
    let id = ctx.resp.id.with(("object-box", ctx.snapshot.photo.library, ctx.snapshot.photo.id, ctx.snapshot.active));
    if ctx.resp.drag_started_by(PointerButton::Primary)
        && let Some(origin) = ctx.ui.input(|i| i.pointer.press_origin())
    {
        ctx.ui.data_mut(|d| d.insert_temp(id, origin));
    }
    if ctx.ui.input(|i| i.key_pressed(Key::Escape)) {
        ctx.ui.data_mut(|d| d.remove::<Pos2>(id));
        return;
    }
    let end = ctx.resp.drag_stopped_by(PointerButton::Primary);
    let Some(origin) = ctx.ui.data_mut(|d| if end { d.remove_temp::<Pos2>(id) } else { d.get_temp::<Pos2>(id) }) else { return };
    if !end && !ctx.resp.dragged_by(PointerButton::Primary) {
        return;
    }
    let Some(q) = ctx.resp.interact_pointer_pos() else { return };
    let r = Rect::from_two_pos(origin, q).intersect(ctx.projection.rect());
    if r.width() < 2.0 || r.height() < 2.0 {
        return;
    }
    let t = Tokens::get(ctx.ui.ctx());
    ctx.ui.painter().rect_stroke(r, 0.0, Stroke::new(3.0, t.inset), StrokeKind::Inside);
    ctx.ui.painter().rect_stroke(r, 0.0, Stroke::new(1.5, t.accent), StrokeKind::Inside);
    if end && let Some(bounds) = box_on_photo(r, ctx.projection) {
        let _ = ctx.host.apply(&lightcraft_workspace_api::detail::masks::Intent::ObjectBox {
            photo: ctx.snapshot.photo,
            mask: ctx.snapshot.active,
            component: None,
            bounds,
        });
    }
}

fn object_tool(ctx: &mut ObjectContext<'_>) {
    if ctx.resp.hovered() {
        ctx.ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
    }
    object_drag(ctx);
    let press = click_press_origin(ctx.ui, ctx.resp.id);
    if !(ctx.resp.clicked() && ctx.resp.interact_pointer_pos().is_some() && press_in_clip(ctx.clip, press)) {
        return;
    }
    let Some(q) = ctx.resp.interact_pointer_pos() else { return };
    if let Some(mid) = other_pin_at(ctx.grips, ctx.snapshot.active, api_screen(q)) {
        let _ = ctx.host.apply(&lightcraft_workspace_api::detail::masks::Intent::Select { photo: ctx.snapshot.photo, id: Some(mid) });
        let has_object =
            ctx.snapshot.masks.iter().find(|m| m.id == mid).is_some_and(|m| m.components.iter().any(|c| matches!(c.shape, MaskShape::Object { .. })));
        if !has_object {
            ctx.host.clear_tool();
        }
        return;
    }
    if own_pin_at(ctx.grips, ctx.snapshot.active, api_screen(q)) {
        return;
    }
    let on_photo = ctx.snapshot.active.and_then(|id| ctx.snapshot.masks.iter().find(|m| m.id == id)).is_none_or(|m| m.on_photo);
    let n = mask_projection(ctx.projection, on_photo).norm(q);
    let exclude = ctx.ui.input(|i| i.modifiers.alt);
    let _ = ctx.host.apply(&lightcraft_workspace_api::detail::masks::Intent::ObjectPoint {
        photo: ctx.snapshot.photo,
        mask: ctx.snapshot.active,
        point: n,
        exclude,
    });
}

fn live_due(live: Option<(f64, usize)>, len: usize, now: f64) -> bool {
    match live {
        None => len >= 2,
        Some((at, sent)) => len > sent && (now - at >= LIVE_STROKE_EVERY || now < at || now.is_nan()),
    }
}

struct BrushContext<'a> {
    ui: &'a mut Ui,
    resp: &'a Response,
    projection: &'a dyn Projection,
    snapshot: &'a MaskSnapshot,
    view: &'a MaskView<'a>,
    clip: Rect,
    gesture: &'a mut Option<Gesture>,
    painter: &'a mut dyn BrushPainter,
    host: &'a mut dyn Host,
}

fn live_stroke(ctx: &mut BrushContext<'_>, active: Option<u32>, density: f64) {
    let now = ctx.ui.input(|i| i.time);
    let Some(Gesture::Brush(g)) = ctx.gesture.as_ref() else { return };
    if g.photo != ctx.snapshot.photo || !live_due(g.live, g.points.len(), now) {
        return;
    }
    let first = g.live.is_none();
    let points = g.points.clone();
    let pressure = g.pressure.clone();
    let mut owner = g.owner;
    if first {
        owner = match ctx.host.apply(&lightcraft_workspace_api::detail::masks::Intent::BeginInteraction { photo: ctx.snapshot.photo, label: "Brush" })
        {
            Ok(Applied::Interaction(owner)) => owner,
            _ => owner,
        };
    }
    let erase = ctx.view.brush.erase != ctx.ui.input(|i| i.modifiers.alt);
    let stroke = BrushStroke {
        points: points.clone(),
        size: ctx.view.brush.size,
        feather: ctx.view.brush.feather,
        flow: ctx.view.brush.flow,
        density,
        erase,
        auto_mask: ctx.view.brush.auto_mask,
        pressure,
    };
    let sent = ctx.host.apply(&lightcraft_workspace_api::detail::masks::Intent::BrushStroke {
        photo: ctx.snapshot.photo,
        owner,
        mask: active,
        component: ctx.view.focused_component,
        stroke,
        connect: false,
        continue_stroke: !first,
    });
    if sent.is_ok() {
        if let Some(Gesture::Brush(g)) = ctx.gesture.as_mut() {
            g.live = Some((now, points.len()));
            g.owner = owner;
        }
    } else if first {
        let _ = ctx.host.apply(&lightcraft_workspace_api::detail::masks::Intent::EndInteraction { photo: ctx.snapshot.photo, owner });
    }
    ctx.ui.ctx().request_repaint_after(Duration::from_secs_f64(LIVE_STROKE_EVERY));
}

fn brush_tool(ctx: &mut BrushContext<'_>) {
    let active = ctx.snapshot.active;
    let mask = active.and_then(|id| ctx.snapshot.masks.iter().find(|m| m.id == id));
    let on_photo = mask.is_none_or(|m| m.on_photo);
    let map = mask_projection(ctx.projection, on_photo);
    let long = f64::from(ctx.projection.rect().width().max(ctx.projection.rect().height()));
    let r = (ctx.view.brush.size * long) as f32;
    let density = ctx.view.brush.density.clamp(1.0, 100.0);
    let feather = ctx.view.brush.feather;
    let hard = r * (1.0 - (feather / 100.0).clamp(0.0, 1.0) as f32).max(0.05);
    let measuring_now = measuring(ctx.ui);
    if let Some(h) = ctx.resp.hover_pos() {
        if !measuring_now {
            ctx.ui.ctx().set_cursor_icon(CursorIcon::None);
        }
        let mut canvas = ctx.ui.painter_at(ctx.resp.rect);
        if ctx.view.adjusting {
            canvas.set_invisible();
        }
        canvas.circle_stroke(h, r, Stroke::new(1.0, Color32::WHITE));
        canvas.circle_stroke(h, hard, Stroke::new(1.0, Color32::from_white_alpha(120)));
    }
    if measuring_now {
        if let Some((color, opacity)) = ctx.view.tint
            && let Some(Gesture::Brush(g)) = ctx.gesture.as_ref()
            && g.live.is_none()
            && g.photo == ctx.snapshot.photo
        {
            let screen: Vec<Pos2> = g.points.iter().map(|p| map.screen(*p)).collect();
            let mut p = ctx.ui.painter_at(ctx.clip);
            if ctx.view.adjusting {
                p.set_invisible();
            }
            let mut simple = SimpleBrushPainter;
            simple.paint(
                ctx.ui,
                &p,
                BrushPreview {
                    clip: ctx.clip,
                    radius: r,
                    hard: r * (1.0 - (feather / 100.0).clamp(0.0, 1.0) as f32),
                    flow: (ctx.view.brush.flow / 100.0).clamp(0.0, 1.0) as f32,
                    density: (density / 100.0) as f32,
                    color,
                    opacity,
                    points: &screen,
                    pressure: &g.pressure,
                },
            );
        }
        return;
    }
    if let Some(Gesture::Brush(g)) = ctx.gesture.as_ref()
        && g.photo != ctx.snapshot.photo
    {
        *ctx.gesture = None;
    }
    if matches!(ctx.gesture.as_ref(), Some(Gesture::Brush(g)) if g.live.is_some())
        && !ctx.resp.drag_stopped()
        && !ctx.resp.clicked()
        && !ctx.ui.input(|i| i.pointer.any_down())
        && let Some(Gesture::Brush(g)) = ctx.gesture.take()
    {
        let _ = ctx.host.apply(&lightcraft_workspace_api::detail::masks::Intent::EndInteraction { photo: g.photo, owner: g.owner });
    }
    if let Some(q) = ctx.resp.interact_pointer_pos()
        && (ctx.resp.drag_started() || ctx.resp.dragged() || ctx.resp.clicked())
    {
        let n = map.norm(q);
        let force = if ctx.view.brush.pressure { ctx.ui.input(pen_force) } else { None };
        match ctx.gesture.as_mut() {
            Some(Gesture::Brush(g)) if g.photo == ctx.snapshot.photo => {
                if g.points.last() != Some(&n) {
                    record_pressure(&mut g.pressure, g.points.len(), force);
                    g.points.push(n);
                }
            }
            _ if !(ctx.resp.drag_started() || ctx.resp.clicked()) => {}
            _ => {
                let mut pressure = Vec::new();
                record_pressure(&mut pressure, 0, force);
                *ctx.gesture = Some(Gesture::Brush(BrushState { photo: ctx.snapshot.photo, points: vec![n], pressure, live: None, owner: None }));
            }
        }
    }
    let red = ctx.view.tint.is_some();
    if !red {
        live_stroke(ctx, active, density);
    }
    let preview = ctx.view.tint.and_then(|tint| {
        let Some(Gesture::Brush(g)) = ctx.gesture.as_ref() else { return None };
        (g.live.is_none() && g.photo == ctx.snapshot.photo).then_some((g, tint))
    });
    if let Some((g, (color, opacity))) = preview {
        let screen: Vec<Pos2> = g.points.iter().map(|p| map.screen(*p)).collect();
        let mut p = ctx.ui.painter_at(ctx.clip);
        if ctx.view.adjusting {
            p.set_invisible();
        }
        ctx.painter.paint(
            ctx.ui,
            &p,
            BrushPreview {
                clip: ctx.clip,
                radius: r,
                hard: r * (1.0 - (feather / 100.0).clamp(0.0, 1.0) as f32),
                flow: (ctx.view.brush.flow / 100.0).clamp(0.0, 1.0) as f32,
                density: (density / 100.0) as f32,
                color,
                opacity,
                points: &screen,
                pressure: &g.pressure,
            },
        );
    } else {
        ctx.painter.clear();
    }
    let release = (ctx.resp.drag_stopped() || ctx.resp.clicked()) && matches!(ctx.gesture, Some(Gesture::Brush(_)));
    if release && let Some(Gesture::Brush(g)) = ctx.gesture.take() {
        ctx.painter.clear();
        let pts = g.points;
        let (alt, shift) = ctx.resp.ctx.input(|i| (i.modifiers.alt, i.modifiers.shift));
        let erase = ctx.view.brush.erase != alt;
        let connect = shift && ctx.resp.clicked() && pts.len() == 1;
        let stroke = BrushStroke {
            points: pts,
            size: ctx.view.brush.size,
            feather: ctx.view.brush.feather,
            flow: ctx.view.brush.flow,
            density,
            erase,
            auto_mask: ctx.view.brush.auto_mask,
            pressure: g.pressure,
        };
        let intent = lightcraft_workspace_api::detail::masks::Intent::BrushStroke {
            photo: ctx.snapshot.photo,
            owner: g.owner,
            mask: active,
            component: ctx.view.focused_component,
            stroke,
            connect: connect && g.live.is_none(),
            continue_stroke: g.live.is_some(),
        };
        if let Err(e) = ctx.host.apply(&intent) {
            ctx.host.toast_error(ctx.ui.ctx(), &e);
        }
        if g.live.is_some() {
            let _ = ctx.host.apply(&lightcraft_workspace_api::detail::masks::Intent::EndInteraction { photo: ctx.snapshot.photo, owner: g.owner });
        }
    }
}

/// Colour Range eyedropper: sample the displayed photo at the clicked point.
pub fn color_range_pick(
    ui: &Ui,
    resp: &Response,
    projection: &dyn Projection,
    snapshot: &MaskSnapshot,
    focused_component: Option<usize>,
    host: &mut dyn Host,
) {
    if measuring(ui) {
        return;
    }
    if resp.clicked()
        && let Some(q) = resp.interact_pointer_pos()
    {
        let n = projection.norm(q);
        let add = ui.input(|i| i.modifiers.shift);
        let intent = lightcraft_workspace_api::detail::masks::Intent::SampleColor {
            photo: snapshot.photo,
            mask: snapshot.active,
            component: focused_component,
            point: n,
            add,
        };
        if let Err(e) = host.apply(&intent) {
            host.toast(ui.ctx(), &e);
        }
    }
}

/// The Masking tool on the photo: outlines, pins, handles, drawing tools and brush strokes.
pub fn mask_overlay(canvas: &mut Canvas<'_>) {
    let is_measuring = measuring(canvas.ui);
    let active = canvas.snapshot.active;
    let long = frame_long_norm(canvas.projection);
    let mut painter = canvas.ui.painter_at(canvas.clip);
    if canvas.view.adjusting {
        painter.set_invisible();
    }
    let p = &painter;
    let mode = canvas.view.tool_overlay;
    let mut pins = p.clone();
    if mode == tool_overlay::Mode::Auto && matches!(canvas.gesture, Some(Gesture::Brush(_))) {
        pins.set_invisible();
    }
    let mut handles: Vec<MaskHandle> = Vec::new();
    for m in &canvas.snapshot.masks {
        let sel = Some(m.id) == active;
        let map = mask_projection(canvas.projection, m.on_photo);
        let show_outline = sel || (canvas.view.mask_overlay_all && m.visible && !m.components.is_empty());
        let preview = canvas.view.component_preview.filter(|(mid, _)| *mid == m.id).map(|(_, i)| i);
        let focus = preview.or(canvas.view.focused_component).filter(|i| sel && *i < m.components.len());
        for (ci, c) in m.components.iter().enumerate() {
            if focus.is_some_and(|i| i != ci) {
                continue;
            }
            if show_outline {
                let outline = OutlineContext { ui: canvas.ui, p, projection: &map, long };
                component_outline(&outline, (m.id, ci), &c.shape, sel, &mut handles);
            }
            if canvas.view.mask_pins
                && mode.shows(sel, canvas.view.pins_live)
                && let Some(at) = component_pin(&c.shape)
            {
                let q = map.screen(at);
                pin(&pins, q, sel);
                let on_pane = canvas.clip.contains(q).then_some(q);
                if let Some(q) = on_pane {
                    register(canvas.ui, format!("maskPin:{}:{ci}", m.id), Rect::from_center_size(q, vec2(14.0, 14.0)));
                }
                handles.push(MaskHandle { mask: m.id, comp: ci, handle: 0, at, on_pane });
            }
        }
    }
    let grips: Vec<Grip> =
        handles.iter().filter_map(|h| Some(Grip { mask: h.mask, component: h.comp, handle: h.handle, at: api_screen(h.on_pane?) })).collect();
    if is_measuring {
        object_marks(p, canvas.projection, canvas.snapshot, active);
        if canvas.view.tool == "brush" {
            let mask = active.and_then(|id| canvas.snapshot.masks.iter().find(|m| m.id == id));
            let map = mask_projection(canvas.projection, mask.is_none_or(|m| m.on_photo));
            let long = f64::from(canvas.projection.rect().width().max(canvas.projection.rect().height()));
            let r = (canvas.view.brush.size * long) as f32;
            if let Some((color, opacity)) = canvas.view.tint
                && let Some(Gesture::Brush(g)) = canvas.gesture.as_ref()
                && g.live.is_none()
                && g.photo == canvas.snapshot.photo
            {
                let screen: Vec<Pos2> = g.points.iter().map(|p| map.screen(*p)).collect();
                let mut p = canvas.ui.painter_at(canvas.clip);
                if canvas.view.adjusting {
                    p.set_invisible();
                }
                let mut simple = SimpleBrushPainter;
                simple.paint(
                    canvas.ui,
                    &p,
                    BrushPreview {
                        clip: canvas.clip,
                        radius: r,
                        hard: r * (1.0 - (canvas.view.brush.feather / 100.0).clamp(0.0, 1.0) as f32),
                        flow: (canvas.view.brush.flow / 100.0).clamp(0.0, 1.0) as f32,
                        density: (canvas.view.brush.density.clamp(1.0, 100.0) / 100.0) as f32,
                        color,
                        opacity,
                        points: &screen,
                        pressure: &g.pressure,
                    },
                );
            }
        }
        return;
    }
    if let Some(Gesture::Handle(drag)) = canvas.gesture.as_ref()
        && drag.photo != canvas.snapshot.photo
    {
        *canvas.gesture = None;
    }
    if let Some(h) = canvas.resp.hover_pos() {
        let hovered = grips.iter().filter(|g| g.handle == 0 && g.at.distance(api_screen(h)) < 9.0).min_by(|a, b| {
            (Some(a.mask) != active, a.at.distance(api_screen(h)))
                .partial_cmp(&(Some(b.mask) != active, b.at.distance(api_screen(h))))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        if let Some(g) = hovered {
            canvas.host.hover_mask(Some(g.mask));
        }
    }
    let armed = gradient_tool(canvas.view.tool);
    {
        let mut keys = KeyContext {
            ui: canvas.ui,
            projection: canvas.projection,
            snapshot: canvas.snapshot,
            clip: canvas.clip,
            armed: armed.is_some(),
            host: canvas.host,
            keys: canvas.keys,
            words: canvas.words,
        };
        mask_keys(&mut keys, &handles);
    }
    object_marks(p, canvas.projection, canvas.snapshot, active);
    if let Some((kind, op)) = armed {
        let kind = match kind {
            "linear" => GradientKind::Linear,
            _ => GradientKind::Radial,
        };
        let op = op.and_then(|op| match op {
            "add" => Some("add"),
            "subtract" => Some("subtract"),
            "intersect" => Some("intersect"),
            _ => None,
        });
        let mut gradient = GradientContext {
            ui: canvas.ui,
            resp: canvas.resp,
            projection: canvas.projection,
            clip: canvas.clip,
            snapshot: canvas.snapshot,
            view: canvas.view,
            kind,
            op,
            gesture: canvas.gesture,
            host: canvas.host,
            keys: canvas.keys,
            words: canvas.words,
        };
        draw_gradient(&mut gradient);
        return;
    }
    if canvas.view.tool == "colorRange" {
        if canvas.resp.hovered() {
            canvas.ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }
        color_range_pick(canvas.ui, canvas.resp, canvas.projection, canvas.snapshot, canvas.view.focused_component, canvas.host);
        return;
    }
    if canvas.view.tool == "object" {
        let mut object = ObjectContext {
            ui: canvas.ui,
            resp: canvas.resp,
            projection: canvas.projection,
            snapshot: canvas.snapshot,
            grips: &grips,
            clip: canvas.clip,
            host: canvas.host,
        };
        object_tool(&mut object);
        return;
    }
    if canvas.view.tool == "brush" {
        let mut brush = BrushContext {
            ui: canvas.ui,
            resp: canvas.resp,
            projection: canvas.projection,
            snapshot: canvas.snapshot,
            view: canvas.view,
            clip: canvas.clip,
            gesture: canvas.gesture,
            painter: canvas.painter,
            host: canvas.host,
        };
        brush_tool(&mut brush);
        return;
    }
    let mut grip = GripContext {
        ui: canvas.ui,
        resp: canvas.resp,
        projection: canvas.projection,
        snapshot: canvas.snapshot,
        view: canvas.view,
        clip: canvas.clip,
        grips: &grips,
        gesture: canvas.gesture,
        host: canvas.host,
    };
    grip_gestures(&mut grip);
}

// ------------------------------------------------------------------------ pure geometry wrappers

/// Long-edge units → normalized units for x and y from the displayed frame.
pub fn frame_long_norm(projection: &dyn Projection) -> (f64, f64) {
    super::frame_long_norm(projection)
}

/// A radial gradient's ellipse as screen runs, cut where the warp cannot place a sample.
pub fn radial_outline(projection: &dyn Projection, center: Point, rx: f64, ry: f64, angle: f64) -> Vec<Vec<Pos2>> {
    let long = frame_long_norm(projection);
    let mapper = |p: Point| projection.try_screen(p).map(api_screen);
    api_radial_outline(center, rx, ry, angle, long, &mapper).into_iter().map(|r| r.into_iter().map(egui_screen).collect()).collect()
}

/// A closed curve sampled in `steps` steps, cut wherever a step jumps or cannot be placed.
pub fn loop_runs(steps: usize, at: impl Fn(f64) -> Option<Pos2>) -> Vec<Vec<Pos2>> {
    let mapped = |a: f64| at(a).map(api_screen);
    api_loop_runs(steps, mapped).into_iter().map(|r| r.into_iter().map(egui_screen).collect()).collect()
}

/// A linear gradient's perpendicular guide through `at`, following a warp in steps when needed.
pub fn linear_guide(projection: &dyn Projection, start: Point, end: Point, at: Point) -> Vec<Vec<Pos2>> {
    let long = frame_long_norm(projection);
    let screen = |p: Point| api_screen(projection.screen(p));
    let try_screen = |p: Point| projection.try_screen(p).map(api_screen);
    api_linear_guide(start, end, at, long, projection.warped(), &screen, &try_screen)
        .into_iter()
        .map(|r| r.into_iter().map(egui_screen).collect())
        .collect()
}

/// Cut screen runs where a step is far longer than the run's usual step.
pub fn split_jumps(runs: Vec<Vec<Pos2>>) -> Vec<Vec<Pos2>> {
    let api: Vec<Vec<ScreenPoint>> = runs.into_iter().map(|r| r.into_iter().map(api_screen).collect()).collect();
    api_split_jumps(api).into_iter().map(|r| r.into_iter().map(egui_screen).collect()).collect()
}

/// The unbroken runs (two points or more) of a sampled line whose missing samples cut it.
pub fn runs(samples: impl IntoIterator<Item = Option<Pos2>>) -> Vec<Vec<Pos2>> {
    api_runs(samples.into_iter().map(|q| q.map(api_screen))).into_iter().map(|r| r.into_iter().map(egui_screen).collect()).collect()
}

/// Enclose a dragged screen rectangle in its normalized photo coordinates.
pub fn box_on_photo(rect: Rect, projection: &dyn Projection) -> Option<Bounds> {
    let norm = |q: ScreenPoint| projection.mask_point(egui_screen(q));
    lightcraft_workspace_api::detail::masks::box_on_photo(api_rect(rect), &norm)
}

/// Where a box's label goes, avoiding `placed` and the pane edges.
pub fn place_label(rect: Rect, size: Vec2, clip: Rect, placed: &[Rect], caret: f32) -> (Rect, Option<(f32, f32)>) {
    let api_placed: Vec<ApiRect> = placed.iter().map(|r| api_rect(*r)).collect();
    let (r, c) = api_place_label(api_rect(rect), (size.x, size.y), api_rect(clip), &api_placed, caret);
    (egui_rect(r), c)
}

/// Where a region box's remove button goes.
pub fn remove_button(rect: Rect, clip: Rect) -> Rect {
    egui_rect(api_remove_button(api_rect(rect), api_rect(clip)))
}

/// The eight resize-handle hit rectangles of a region box.
pub fn handle_rects(rect: Rect) -> impl Iterator<Item = Rect> {
    region_handle_rects(api_rect(rect)).into_iter().map(egui_rect)
}

/// A region's editable normalization orientation.
pub fn orientation_map_bounds(orientation: lightcraft_workspace_api::detail::masks::Orientation, bounds: Bounds) -> Bounds {
    orientation.map_bounds(bounds)
}
