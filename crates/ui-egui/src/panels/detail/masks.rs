//! Host adapter for face/pet/focus regions and Masking canvas overlays.
//!
//! Layout, drawing and gesture policy live in `lightcraft-workspace-ui`; snapshot reads and
//! registered-command adaptation live in `lightcraft-workspace-runtime`.

#[cfg(test)]
use egui::Vec2;
use egui::{Id, Painter, Pos2, Rect, Ui};
use lightcraft_develop::DevelopSettings;
use lightcraft_workspace_api::{
    PhotoRef,
    detail::{
        Point,
        masks::{EditableShape, Intent as MaskIntent, MaskBrush, MaskDrag, MaskView, RegionSnapshot},
    },
};
use lightcraft_workspace_runtime::detail::masks as runtime;
use lightcraft_workspace_ui::detail::{
    BrushPainter, BrushPreview, CanvasKeys, KeyInput,
    masks::{self as view, Applied, Canvas, Host, NameEdit as ViewNameEdit, NameEditorHost, NameEditorRequest, RegionView},
};

use super::geometry::{CanvasMap, MapProjection};
use super::host::{self, GestureKind, GestureMeta};
use super::{Gesture, LightcraftApp};
use crate::panels::workspace_text::HostText;

#[cfg(test)]
pub(crate) use lightcraft_workspace_api::detail::brush::record_pressure;
pub(crate) use lightcraft_workspace_api::detail::masks::gradient_tool;
#[cfg(test)]
pub(crate) use lightcraft_workspace_ui::detail::pen_force;

fn api_point(p: lightcraft_geom::Point) -> Point {
    Point::new(p.x, p.y)
}

fn engine_point(p: Point) -> lightcraft_geom::Point {
    lightcraft_geom::Point::new(p.x, p.y)
}

// ------------------------------------------------------------------------ regions

/// What the user did to a face box this frame.
pub(super) enum RegionEdit {
    /// The × was clicked.
    Remove(usize),
    /// A handle drag ended: the region's new box (normalized, upright frame).
    Resize(usize, lightcraft_geom::Rect),
    /// A name was typed or picked for the face.
    Name(usize, String),
    /// The name box's offer to set up face recognition was pressed.
    SetUp,
}

/// What the face/pet/focus regions of a photo are drawn from.
pub(super) struct RegionContext<'a> {
    pub photo: &'a lightcraft_catalog::Photo,
    /// the user's Rotate / Flip on top of the upright photo
    pub orient: lightcraft_geom::Orientation,
    pub hints: Option<&'a crate::panels::faces::Hints>,
    /// the names to offer when a region is named
    pub people: &'a [String],
    pub setup: crate::panels::faces::Setup,
    /// Dragging a box's body moves it: not while a tool that works on the photo owns the drag.
    pub movable: bool,
}

fn region_snapshot(regions: &RegionContext, library: u64) -> RegionSnapshot {
    runtime::regions_snapshot(library, 0, regions.photo, regions.orient, regions.movable)
}

struct RegionNames;

impl NameEditorHost for RegionNames {
    fn edit(&mut self, ctx: &egui::Context, request: NameEditorRequest<'_>) -> lightcraft_workspace_api::dialogs::faces::Editor {
        let mut edit =
            crate::state::NameEdit { photo: request.photo, index: request.index, text: std::mem::take(request.text), fresh: *request.fresh };
        let outcome = crate::panels::faces::name_editor(ctx, request.at, &mut edit, request.candidates, request.people, request.setup);
        *request.text = edit.text;
        *request.fresh = edit.fresh;
        outcome
    }
}

/// Face/pet/focus boxes over the photo, with body dragging, eight resize handles, the remove
/// button and the inline name editor.
pub(super) fn region_overlay(
    ui: &mut Ui,
    p: &Painter,
    map: &CanvasMap,
    regions: &RegionContext,
    editing: &mut Option<crate::state::NameEdit>,
) -> Option<RegionEdit> {
    let library = host::library(ui.ctx());
    let is_measuring = lightcraft_workspace_ui::form::measuring(ui);
    let snapshot = region_snapshot(regions, library);
    let projection = MapProjection { map };
    let view = RegionView { snapshot: &snapshot, hints: regions.hints, people: regions.people, setup: regions.setup };
    let mut edit = if is_measuring {
        editing.as_ref().map(|e| ViewNameEdit { photo: e.photo, index: e.index, text: e.text.clone(), fresh: e.fresh })
    } else {
        editing.take().map(|e| ViewNameEdit { photo: e.photo, index: e.index, text: e.text, fresh: e.fresh })
    };
    let mut names = RegionNames;
    let outcome = view::region_overlay(ui, p, &projection, &view, &mut edit, &mut names, &HostText);
    if !is_measuring {
        *editing = edit.map(|e| crate::state::NameEdit { photo: e.photo, index: e.index, text: e.text, fresh: e.fresh });
    }
    match outcome {
        Some(view::RegionEdit::Remove(index)) => Some(RegionEdit::Remove(index)),
        Some(view::RegionEdit::Resize(index, rect)) => {
            Some(RegionEdit::Resize(index, lightcraft_geom::Rect { x0: rect.x0, y0: rect.y0, x1: rect.x1, y1: rect.y1 }))
        }
        Some(view::RegionEdit::Name(index, name)) => Some(RegionEdit::Name(index, name)),
        Some(view::RegionEdit::SetUp) => Some(RegionEdit::SetUp),
        None => None,
    }
}

/// Validate a region edit against the active photo and run its registered command.
pub(super) fn apply_region_edit(app: &mut LightcraftApp, id: lightcraft_catalog::PhotoId, edit: &RegionEdit) {
    let photo = host::photo_ref(app, id);
    let intent = match edit {
        RegionEdit::Remove(index) => lightcraft_workspace_api::detail::masks::RegionIntent::Remove { photo, index: *index },
        RegionEdit::Resize(index, rect) => lightcraft_workspace_api::detail::masks::RegionIntent::Resize {
            photo,
            index: *index,
            rect: lightcraft_workspace_api::detail::Bounds::new(rect.x0, rect.y0, rect.x1, rect.y1),
        },
        RegionEdit::Name(index, name) => lightcraft_workspace_api::detail::masks::RegionIntent::Name { photo, index: *index, name: name.clone() },
        RegionEdit::SetUp => return,
    };
    if let Ok(commands) = runtime::region_commands(app.runtime().session(), &intent) {
        let _ = host::run_commands(app, commands);
    }
}

// ------------------------------------------------------------------------ masks

/// Where a mask component's pin sits (normalized), for shapes that have a place on the photo.
#[cfg(test)]
pub(crate) fn component_pin(shape: &lightcraft_develop::MaskShape) -> Option<lightcraft_geom::Point> {
    let pin = lightcraft_workspace_api::detail::masks::component_pin(&runtime::api_shape(shape))?;
    Some(engine_point(pin))
}

struct HostKeys;

impl CanvasKeys for HostKeys {
    fn id(&self, key: &str) -> Id {
        crate::canvas_keys::id(key)
    }

    fn has_focus(&self, ctx: &egui::Context) -> bool {
        crate::canvas_keys::has_focus(ctx)
    }

    fn position_text(&self, x: f64, y: f64) -> String {
        crate::canvas_keys::position_text(x, y)
    }

    fn handle(&mut self, ui: &mut Ui, key: &str, name: &str, value: String, at: Pos2) -> KeyInput {
        let keys = crate::canvas_keys::handle(ui, key, name, value, at);
        KeyInput { delta: keys.delta, activated: keys.activated }
    }
}

struct MaskHost<'a> {
    app: &'a mut LightcraftApp,
    ctx: egui::Context,
}

impl MaskHost<'_> {
    fn apply_object(&mut self, intent: &MaskIntent) -> Applied {
        let commands = match runtime::commands(self.app.runtime().session(), intent) {
            Ok(commands) => commands,
            Err(error) => {
                self.app.ai_error(&self.ctx, error, Some(("object", "new")));
                return Applied::Done;
            }
        };
        for (id, params) in commands {
            if let Err(error) = self.app.run_typed(id, params) {
                self.app.ai_error(&self.ctx, error, Some(("object", "new")));
                return Applied::Done;
            }
        }
        if matches!(intent, MaskIntent::ObjectPoint { .. })
            && let Some(mid) = self.app.runtime().session().active_mask
        {
            self.app.ui.detail_due = Some((self.app.tick_now() + 1.0, mid));
        }
        Applied::Done
    }
}

impl Host for MaskHost<'_> {
    fn apply(&mut self, intent: &MaskIntent) -> Result<Applied, String> {
        if matches!(intent, MaskIntent::ObjectPoint { .. } | MaskIntent::ObjectBox { .. }) {
            return Ok(self.apply_object(intent));
        }
        let commands = runtime::commands(self.app.runtime().session(), intent)?;
        let result = host::run_commands(self.app, commands)?;
        Ok(match intent {
            MaskIntent::BeginInteraction { .. } => Applied::Interaction(host::interaction_owner(self.app, intent.photo(), &result)),
            _ => Applied::Done,
        })
    }

    fn current_shape(&self, photo: PhotoRef, mask: u32, component: usize) -> Option<EditableShape> {
        runtime::current_shape(self.app.runtime().session(), photo, mask, component)
    }

    fn current_on_photo(&self, photo: PhotoRef, mask: u32) -> Option<bool> {
        runtime::mask_on_photo(self.app.runtime().session(), photo, mask)
    }

    fn created_component(&self, photo: PhotoRef) -> Option<(u32, usize, EditableShape)> {
        runtime::created_component(self.app.runtime().session(), photo)
    }

    fn focus_component(&mut self, mask: u32, component: usize) {
        self.app.ui.mask_focus = self.app.runtime().active_photo_id().map(|id| (id, mask, component));
    }

    fn hover_mask(&mut self, mask: Option<u32>) {
        self.app.ui.mask_hover = mask.and_then(|mid| self.app.runtime().active_photo_id().map(|id| (id, mid)));
    }

    fn clear_tool(&mut self) {
        self.app.ui.tool.clear();
    }

    fn toast(&mut self, ctx: &egui::Context, message: &str) {
        self.app.toast(ctx, message);
    }

    fn toast_error(&mut self, ctx: &egui::Context, message: &str) {
        self.app.toast_error(ctx, message);
    }
}

struct LivePainter<'a> {
    live: &'a mut Option<crate::brush_live::LiveStroke>,
    per_radius: bool,
    by_stroke: bool,
}

impl BrushPainter for LivePainter<'_> {
    fn paint(&mut self, ui: &Ui, painter: &Painter, preview: BrushPreview<'_>) {
        let params = crate::brush_live::LiveParams {
            clip: preview.clip,
            scale: ui.ctx().pixels_per_point(),
            r: preview.radius,
            hard: preview.hard,
            flow: preview.flow,
            density: preview.density,
            per_radius: self.per_radius,
            by_stroke: self.by_stroke,
            color: preview.color,
            opacity: preview.opacity,
        };
        crate::brush_live::paint(self.live, ui.ctx(), painter, params, preview.points, preview.pressure);
    }

    fn clear(&mut self) {
        *self.live = None;
    }
}

/// Colour Range eyedropper: sample the displayed photo at the clicked point.
pub(super) fn color_range_pick(app: &mut LightcraftApp, ui: &egui::Ui, resp: &egui::Response, map: &CanvasMap) {
    let Some(photo) = host::active_photo(app) else { return };
    let Some(id) = app.runtime().active_photo_id() else { return };
    let Some(d) = app.runtime().session().develop_of(id) else { return };
    let Some(snapshot) = runtime::read_masks_for(app.runtime().session(), photo, &d) else { return };
    let projection = MapProjection { map };
    let focused = crate::panels::masking::focused(app);
    let mut host = MaskHost { app, ctx: ui.ctx().clone() };
    view::color_range_pick(ui, resp, &projection, &snapshot, focused, &mut host);
}

/// The Masking tool on the photo: outlines, pins, handles, drawing tools and brush strokes.
pub(super) fn mask_overlay(app: &mut LightcraftApp, ui: &mut egui::Ui, resp: &egui::Response, map: &CanvasMap, d: &DevelopSettings, clip: Rect) {
    let Some(photo) = host::active_photo(app) else { return };
    let is_measuring = lightcraft_workspace_ui::form::measuring(ui);
    let Some(snapshot) = runtime::read_masks_for(app.runtime().session(), photo, d) else { return };
    let projection = MapProjection { map };
    let tool = app.ui.tool.clone();
    let adjusting = super::adjusting(app);
    let pins_live = pins_live(app, resp, map);
    let focused = crate::panels::masking::focused(app);
    let preview = app.ui.component_preview.as_ref().map(|(_, mid, index, _)| (*mid, *index));
    let colored = matches!(
        lightcraft_pipeline::MaskView::parse(&app.ui.mask_overlay_mode).unwrap_or_default(),
        lightcraft_pipeline::MaskView::Color | lightcraft_pipeline::MaskView::ColorOnBw
    );
    let mask = app.runtime().session().active_mask.and_then(|id| d.masks.iter().find(|m| m.id == id));
    let visible = mask.is_none_or(|m| m.visible);
    let all = app.ui.mask_overlay_all && (visible || d.masks.iter().any(|m| m.visible && !m.components.is_empty()));
    let red = if all { visible } else { mask.is_none_or(|m| super::overlay_shown(app, m)) } && !(colored && app.ui.mask_overlay_opacity <= 0.0);
    let opacity = if app.ui.mask_overlay_opacity > 0.0 { app.ui.mask_overlay_opacity / 100.0 } else { 110.0 / 255.0 };
    let view_state = MaskView {
        tool: &tool,
        mask_pins: app.ui.mask_pins,
        mask_overlay_all: app.ui.mask_overlay_all,
        tool_overlay: host::overlay_mode(app.ui.tool_overlay),
        pins_live,
        adjusting,
        workflow_active: app.ui.workflow.is_some(),
        component_preview: preview,
        focused_component: focused,
        tint: red.then_some((app.ui.mask_overlay_color, opacity.clamp(0.0, 1.0))),
        brush: MaskBrush {
            size: f64::from(app.ui.brush_size),
            feather: f64::from(app.ui.brush_feather),
            flow: f64::from(app.ui.brush_flow),
            density: f64::from(app.ui.brush_density),
            erase: app.ui.brush_erase,
            auto_mask: app.ui.brush_auto_mask,
            pressure: app.ui.brush_pressure,
        },
    };
    let previous = app.gesture.clone();
    let mut gesture = match &previous {
        Some(Gesture::MaskHandle { mask, comp, handle, original_shape }) => {
            let meta = host::gesture_meta(ui.ctx(), GestureKind::MaskHandle);
            runtime::editable_shape(original_shape).map(|original| {
                view::Gesture::Handle(MaskDrag {
                    photo: meta.map_or(photo, |m| m.photo),
                    mask: *mask,
                    component: *comp,
                    handle: *handle,
                    original,
                    owner: meta.and_then(|m| m.owner),
                })
            })
        }
        Some(Gesture::Brush { points, pressure, live }) => {
            let meta = host::gesture_meta(ui.ctx(), GestureKind::Brush);
            Some(view::Gesture::Brush(view::BrushState {
                photo: meta.map_or(photo, |m| m.photo),
                points: points.iter().copied().map(api_point).collect(),
                pressure: pressure.clone(),
                live: *live,
                owner: meta.and_then(|m| m.owner),
            }))
        }
        _ => None,
    };
    let per_radius = lightcraft_pipeline::masks::flow_per_radius(d);
    let by_stroke = lightcraft_pipeline::masks::stroke_feather(d) && !app.ui.brush_auto_mask;
    let mut live = if is_measuring { None } else { app.brush_live.take() };
    let mut host = MaskHost { app, ctx: ui.ctx().clone() };
    let mut painter = LivePainter { live: &mut live, per_radius, by_stroke };
    let mut keys = HostKeys;
    {
        let mut canvas = Canvas {
            ui,
            resp,
            projection: &projection,
            snapshot: &snapshot,
            view: &view_state,
            clip,
            gesture: &mut gesture,
            painter: &mut painter,
            host: &mut host,
            keys: &mut keys,
            words: &HostText,
        };
        view::mask_overlay(&mut canvas);
    }
    let app = host.app;
    if is_measuring {
        return;
    }
    app.brush_live = live;
    match gesture {
        Some(view::Gesture::Handle(drag)) => {
            app.gesture = Some(Gesture::MaskHandle {
                mask: drag.mask,
                comp: drag.component,
                handle: drag.handle,
                original_shape: runtime::engine_shape(&drag.original),
            });
            host::remember_gesture(ui.ctx(), Some(GestureMeta { kind: GestureKind::MaskHandle, photo: drag.photo, owner: drag.owner }));
        }
        Some(view::Gesture::Brush(brush)) => {
            app.gesture =
                Some(Gesture::Brush { points: brush.points.into_iter().map(engine_point).collect(), pressure: brush.pressure, live: brush.live });
            host::remember_gesture(ui.ctx(), Some(GestureMeta { kind: GestureKind::Brush, photo: brush.photo, owner: brush.owner }));
        }
        None => {
            if matches!(previous, Some(Gesture::MaskHandle { .. } | Gesture::Brush { .. })) {
                app.gesture = None;
                host::remember_gesture(ui.ctx(), None);
            }
        }
    }
}

// ------------------------------------------------------------------------ geometry and persistence helpers

/// Memory key: a gradient tool was picked while a press was down, so that press draws nothing.
pub(crate) fn gradient_wait_release() -> Id {
    view::gradient_wait_release_id()
}

/// Memory key: where the press the photo took began while a gradient tool is picked.
pub(crate) fn gradient_press() -> Id {
    view::gradient_press_id()
}

/// Long-edge units → normalized units for x and y from the displayed frame.
#[cfg(test)]
pub(super) fn frame_long_norm(map: &CanvasMap) -> (f64, f64) {
    let base = map.for_mask(false);
    let projection = MapProjection { map: &base };
    view::frame_long_norm(&projection)
}

/// A radial gradient's ellipse as screen runs, cut where the warp cannot place a sample.
#[cfg(test)]
pub(super) fn radial_outline(map: &CanvasMap, center: lightcraft_geom::Point, rx: f64, ry: f64, angle: f64) -> Vec<Vec<Pos2>> {
    let base = map.for_mask(false);
    let base_projection = MapProjection { map: &base };
    let projection = lightcraft_workspace_ui::detail::mask_projection(&base_projection, map.warped());
    view::radial_outline(&projection, api_point(center), rx, ry, angle)
}

/// A closed curve sampled in `steps` steps, cut wherever a step jumps or cannot be placed.
#[cfg(test)]
pub(super) fn loop_runs(steps: usize, at: impl Fn(f64) -> Option<Pos2>) -> Vec<Vec<Pos2>> {
    view::loop_runs(steps, at)
}

/// A linear gradient's perpendicular guide through `at`, following a warp in steps when needed.
#[cfg(test)]
pub(super) fn linear_guide(
    map: &CanvasMap,
    start: lightcraft_geom::Point,
    end: lightcraft_geom::Point,
    at: lightcraft_geom::Point,
) -> Vec<Vec<Pos2>> {
    let base = map.for_mask(false);
    let base_projection = MapProjection { map: &base };
    let projection = lightcraft_workspace_ui::detail::mask_projection(&base_projection, map.warped());
    view::linear_guide(&projection, api_point(start), api_point(end), api_point(at))
}

/// Cut screen runs where a step is far longer than the run's usual step.
#[cfg(test)]
pub(super) fn split_jumps(runs: Vec<Vec<Pos2>>) -> Vec<Vec<Pos2>> {
    view::split_jumps(runs)
}

/// The unbroken runs (two points or more) of a sampled line whose missing samples cut it.
#[cfg(test)]
pub(super) fn runs(samples: impl IntoIterator<Item = Option<Pos2>>) -> Vec<Vec<Pos2>> {
    view::runs(samples)
}

/// Where a box's label goes, avoiding `placed` and the pane edges.
#[cfg(test)]
pub(super) fn place_label(rect: Rect, size: Vec2, clip: Rect, placed: &[Rect], caret: f32) -> (Rect, Option<(f32, f32)>) {
    view::place_label(rect, size, clip, placed, caret)
}

/// Auto's condition for the Tool Overlay (Shift+H): the pointer is over the photo, or a pin is
/// being dragged.
pub(super) fn pins_live(app: &LightcraftApp, resp: &egui::Response, map: &CanvasMap) -> bool {
    resp.hover_pos().is_some_and(|q| map.rect.contains(q))
        || matches!(app.gesture, Some(Gesture::SpotMove { .. } | Gesture::MaskHandle { .. }))
        || crate::canvas_keys::has_focus(&resp.ctx)
}

#[cfg(test)]
pub(super) fn pin(p: &Painter, c: Pos2, sel: bool) {
    lightcraft_workspace_ui::detail::pin(p, c, sel);
}

#[cfg(test)]
use lightcraft_workspace_api::detail::Bounds as ApiBounds;

#[cfg(test)]
fn remove_button(rect: Rect, clip: Rect) -> Rect {
    view::remove_button(rect, clip)
}

#[cfg(test)]
fn handle_rects(rect: Rect) -> impl Iterator<Item = Rect> {
    view::handle_rects(rect)
}

#[cfg(test)]
fn hot_box(ui: &Ui, boxes: &[(lightcraft_geom::Rect, Rect)], dragged: Option<usize>, pointer: Option<Pos2>, clip: Rect) -> Option<usize> {
    let boxes: Vec<(ApiBounds, Rect)> = boxes.iter().map(|(r, b)| (ApiBounds::new(r.x0, r.y0, r.x1, r.y1), *b)).collect();
    view::hot_box(ui, &boxes, dragged, pointer, clip)
}

#[cfg(test)]
fn layout_labels(
    p: &Painter,
    regions: &RegionContext,
    boxes: &[(lightcraft_geom::Rect, Rect)],
    (dragging, pointer): (bool, Option<Pos2>),
    clip: Rect,
    (pad, caret): (Vec2, f32),
) -> Vec<Option<view::RegionLabel>> {
    let snapshot = region_snapshot(regions, 0);
    let view = RegionView { snapshot: &snapshot, hints: regions.hints, people: regions.people, setup: regions.setup };
    let boxes: Vec<(ApiBounds, Rect)> = boxes.iter().map(|(r, b)| (ApiBounds::new(r.x0, r.y0, r.x1, r.y1), *b)).collect();
    view::layout_labels(p, &view, &boxes, (dragging, pointer), clip, (pad, caret), &HostText)
}

#[cfg(test)]
fn box_on_photo(map: &CanvasMap, r: Rect) -> Option<[f64; 4]> {
    let projection = MapProjection { map };
    let b = view::box_on_photo(r, &projection)?;
    Some([b.x0, b.y0, b.x1, b.y1])
}

#[cfg(test)]
#[test]
fn object_rectangle_tracks_the_same_photo_region_across_zoom_and_pan() {
    let f = lightcraft_pipeline::geometry::Frame::new(640, 320, &DevelopSettings::default(), true);
    let select = |r: Rect| {
        let map = CanvasMap::new(&f, r);
        let a = map.screen(lightcraft_geom::Point::new(0.3, 0.2));
        let b = map.screen(lightcraft_geom::Point::new(0.6, 0.7));
        box_on_photo(&map, Rect::from_two_pos(b, a)).unwrap()
    };
    let a = select(Rect::from_min_size(egui::pos2(10., 20.), egui::vec2(320., 160.)));
    let b = select(Rect::from_min_size(egui::pos2(-250., -100.), egui::vec2(1280., 640.)));
    assert!(a.iter().zip(b).all(|(v, w)| (v - w).abs() < 1e-6));
    assert!(a[0] < a[2] && a[1] < a[3]);
}

#[cfg(test)]
mod press_clip_tests {
    use super::*;
    use lightcraft_workspace_ui::detail::masks::{click_press_origin, press_in_clip};

    #[test]
    fn a_press_outside_the_pane_is_not_a_mask_gesture() {
        let after = Rect::from_min_size(egui::pos2(200.0, 0.0), egui::vec2(200.0, 400.0));
        assert!(press_in_clip(after, Some(egui::pos2(300.0, 100.0))));
        assert!(!press_in_clip(after, Some(egui::pos2(100.0, 100.0))), "the Before pane");
        assert!(!press_in_clip(after, None));
    }

    #[test]
    fn a_click_keeps_the_press_position_not_the_release_position() {
        let ctx = egui::Context::default();
        let after = Rect::from_min_size(egui::pos2(200.0, 0.0), egui::vec2(200.0, 400.0));
        let id = egui::Id::unique("canvas");
        let frame = |events: Vec<egui::Event>| {
            let mut seen = None;
            ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| seen = click_press_origin(ui, id)).drop_without_applying_deltas();
            seen
        };
        let button =
            |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        assert_eq!(frame(vec![]), None, "no press seen: the click does not count");
        let before = egui::pos2(100.0, 100.0);
        frame(vec![egui::Event::PointerMoved(before), button(before, true)]);
        let release = egui::pos2(210.0, 100.0);
        let seen = frame(vec![egui::Event::PointerMoved(release), button(release, false)]);
        assert!(!press_in_clip(after, seen), "pressed in Before, released in After");
        // press and release in one frame (a tap)
        let tap = frame(vec![egui::Event::PointerMoved(before), button(before, true), button(release, false)]);
        assert!(!press_in_clip(after, tap), "one-frame press in Before, release in After");
        let inside = egui::pos2(300.0, 100.0);
        let tap = frame(vec![egui::Event::PointerMoved(inside), button(inside, true), button(inside, false)]);
        assert!(press_in_clip(after, tap), "one-frame tap inside After counts");
    }
}

#[cfg(test)]
mod pen_tests {
    use super::*;

    #[test]
    fn pen_pressure_is_recorded_per_point_and_absent_for_a_mouse() {
        let mut p = Vec::new();
        record_pressure(&mut p, 0, None);
        record_pressure(&mut p, 1, None);
        assert!(p.is_empty(), "a mouse: no pressure list");
        // the first force covers the points before it, a frame without one repeats the last
        record_pressure(&mut p, 2, Some(0.4));
        record_pressure(&mut p, 3, None);
        record_pressure(&mut p, 4, Some(0.9));
        assert_eq!(p, vec![0.4, 0.4, 0.4, 0.4, 0.9]);

        let mut i = egui::InputState::default();
        assert_eq!(pen_force(&i), None);
        let touch = |force| egui::Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(1),
            phase: egui::TouchPhase::Move,
            pos: egui::pos2(1.0, 1.0),
            force,
        };
        i.events = vec![touch(Some(0.3)), touch(Some(f32::NAN)), touch(None)];
        assert_eq!(pen_force(&i), Some(0.3), "the latest usable force");
        i.events = vec![touch(Some(4.0))];
        assert_eq!(pen_force(&i), Some(1.0));
    }
}

#[cfg(test)]
mod region_drag_tests {
    use super::*;
    use lightcraft_workspace_api::detail::masks::HANDLE_SQUARE;
    use lightcraft_workspace_ui::detail::masks::RegionDrag;

    /// A 400 × 400 px loupe showing a 100 × 100 photo with these face boxes (so 0.01 is 4 px): its context, and a
    /// frame runner.
    fn loupe(regions: Vec<lightcraft_geom::Rect>) -> (egui::Context, impl FnMut(&[egui::Event]) -> Option<RegionEdit>) {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        crate::theme::apply(&ctx);
        crate::LightcraftApp::new(lightcraft_engine::Session::with_demo(), crate::Services::default()).install_framework(&ctx);
        let canvas = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(400.0, 400.0));
        let frame = lightcraft_pipeline::geometry::Frame::new(100, 100, &DevelopSettings::default(), true);
        let map = CanvasMap::new(&frame, canvas);
        let mut photo = lightcraft_catalog::Photo::new(
            lightcraft_catalog::PhotoId(1),
            lightcraft_catalog::Source::Demo { scene: 0 },
            "a.jpg",
            "JPEG",
            100,
            100,
            "2026-10-01T00:00:00",
        );
        photo.meta.regions = regions
            .into_iter()
            .map(|rect| lightcraft_meta::Region { rect, kind: lightcraft_meta::RegionKind::Face, name: Some("Jane".into()), description: None })
            .collect();
        let mut editing = None;
        let runner = ctx.clone();
        let frame = move |events: &[egui::Event]| {
            let mut edit = None;
            let mut output = ctx.run_ui(egui::RawInput { screen_rect: Some(canvas), events: events.to_vec(), ..Default::default() }, |ui| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
                    let p = ui.painter_at(canvas);
                    let regions = RegionContext {
                        photo: &photo,
                        orient: lightcraft_geom::Orientation::Normal,
                        hints: None,
                        people: &[],
                        setup: crate::panels::faces::Setup::Running,
                        movable: true,
                    };
                    edit = region_overlay(ui, &p, &map, &regions, &mut editing);
                });
            });
            output.textures_delta.clear();
            edit
        };
        (runner, frame)
    }

    fn click(at: Pos2) -> [egui::Event; 2] {
        let press = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        [press(true), press(false)]
    }

    /// A box's × stays clickable when a smaller box lies over it: reaching the × doesn't hand the controls to the
    /// smaller box.
    #[test]
    fn a_face_box_keeps_its_remove_button_under_a_smaller_box() {
        // a big box at 80..240 px (its × at about (223, 97)) and a small one over that corner at 208..240 x 80..104
        let big = lightcraft_geom::Rect { x0: 0.2, y0: 0.2, x1: 0.6, y1: 0.6 };
        let small = lightcraft_geom::Rect { x0: 0.52, y0: 0.2, x1: 0.6, y1: 0.26 };
        let (_, mut frame) = loupe(vec![big, small]);
        frame(&[egui::Event::PointerMoved(egui::pos2(150.0, 180.0))]);
        frame(&[]);
        frame(&[egui::Event::PointerMoved(egui::pos2(223.0, 97.0))]);
        frame(&[]);
        let [down, up] = click(egui::pos2(223.0, 97.0));
        let edits = [frame(&[down]), frame(&[up]), frame(&[])];
        assert!(edits.iter().any(|e| matches!(e, Some(RegionEdit::Remove(0)))), "the big box's × removes it");
    }

    /// A box's × is in view wherever the box is: beside a small box with room on either side, inside the box when
    /// there is none, and for a large box whose corner is out of view (zoomed in), at the edge of the view. Inside a
    /// box it is clear of the handles.
    #[test]
    fn a_face_box_remove_button_stays_in_view() {
        let clip = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(400.0, 400.0));
        for b in [
            Rect::from_min_max(egui::pos2(100.0, 100.0), egui::pos2(120.0, 120.0)),
            Rect::from_min_max(egui::pos2(370.0, 100.0), egui::pos2(398.0, 120.0)),
            Rect::from_min_max(egui::pos2(0.0, 100.0), egui::pos2(390.0, 120.0)),
            Rect::from_min_max(egui::pos2(100.0, 100.0), egui::pos2(166.0, 166.0)),
            Rect::from_min_max(egui::pos2(200.0, -100.0), egui::pos2(700.0, 300.0)),
            Rect::from_min_max(egui::pos2(-300.0, -300.0), egui::pos2(700.0, 700.0)),
            // its top edge near the view's bottom and its middle near the view's right: kept in view, the corner's ×
            // would land on the top-middle handle
            Rect::from_min_max(egui::pos2(-100.0, 390.0), egui::pos2(890.0, 1000.0)),
            Rect::from_min_max(egui::pos2(-100.0, -600.0), egui::pos2(890.0, 8.0)),
        ] {
            let x = remove_button(b, clip);
            assert!(clip.contains_rect(x), "{b:?}");
            assert!(!handle_rects(b).any(|h| h.intersects(x)), "{b:?}: the × is clear of the handles");
        }
    }

    /// The pointer on a big box keeps the big box's controls, even right beside a small box inside it; on the small
    /// box, the small box has them.
    #[test]
    fn a_pointer_on_a_big_face_box_keeps_its_controls_beside_a_small_one() {
        let ctx = egui::Context::default();
        let clip = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(400.0, 400.0));
        let norm = lightcraft_geom::Rect { x0: 0.0, y0: 0.0, x1: 0.1, y1: 0.1 };
        let boxes = [
            (norm, Rect::from_min_max(egui::pos2(80.0, 80.0), egui::pos2(240.0, 240.0))),
            (norm, Rect::from_min_max(egui::pos2(150.0, 150.0), egui::pos2(166.0, 166.0))),
        ];
        let mut hot = Vec::new();
        let mut output = ctx.run_ui(egui::RawInput { screen_rect: Some(clip), ..Default::default() }, |ui| {
            hot.push(hot_box(ui, &boxes, None, Some(egui::pos2(145.0, 158.0)), clip));
            hot.push(hot_box(ui, &boxes, None, Some(egui::pos2(158.0, 158.0)), clip));
        });
        output.textures_delta.clear();
        assert_eq!(hot, [Some(0), Some(1)]);
    }

    /// A small box inside a big one: coming from the big box, the pointer reaches the outer half of the small box's
    /// corner handle, where the square is drawn, and the small box has the controls there.
    #[test]
    fn a_pointer_from_a_big_face_box_reaches_a_small_boxs_handle() {
        let ctx = egui::Context::default();
        let clip = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(400.0, 400.0));
        let norm = lightcraft_geom::Rect { x0: 0.0, y0: 0.0, x1: 0.1, y1: 0.1 };
        let (big, small) = (
            Rect::from_min_max(egui::pos2(80.0, 80.0), egui::pos2(240.0, 240.0)),
            Rect::from_min_max(egui::pos2(150.0, 150.0), egui::pos2(166.0, 166.0)),
        );
        let boxes = [(norm, big), (norm, small)];
        // on the big box, then just outside the small box's top-left corner, on that corner's square
        let outside_corner = small.min - egui::vec2(HANDLE_SQUARE / 2.0 - 1.0, HANDLE_SQUARE / 2.0 - 1.0);
        assert!(big.contains(outside_corner) && !small.contains(outside_corner));
        let mut hot = Vec::new();
        let mut output = ctx.run_ui(egui::RawInput { screen_rect: Some(clip), ..Default::default() }, |ui| {
            hot.push(hot_box(ui, &boxes, None, Some(egui::pos2(120.0, 120.0)), clip));
            hot.push(hot_box(ui, &boxes, None, Some(outside_corner), clip));
        });
        output.textures_delta.clear();
        assert_eq!(hot, [Some(0), Some(1)]);
    }

    /// A small box over a big box's corner: on the small box, the small box has the controls; on the big box's corner
    /// square there, the big box has them, and off it again the small box.
    #[test]
    fn a_big_face_boxs_corner_inside_a_small_box_can_be_reached() {
        let ctx = egui::Context::default();
        let clip = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(400.0, 400.0));
        let norm = lightcraft_geom::Rect { x0: 0.0, y0: 0.0, x1: 0.1, y1: 0.1 };
        let (big, small) = (
            Rect::from_min_max(egui::pos2(80.0, 80.0), egui::pos2(240.0, 240.0)),
            Rect::from_min_max(egui::pos2(220.0, 220.0), egui::pos2(280.0, 280.0)),
        );
        let boxes = [(norm, big), (norm, small)];
        let corner = big.max - egui::vec2(1.0, 1.0);
        assert!(small.contains(corner));
        let mut hot = Vec::new();
        let mut output = ctx.run_ui(egui::RawInput { screen_rect: Some(clip), ..Default::default() }, |ui| {
            for at in [egui::pos2(260.0, 260.0), corner, egui::pos2(260.0, 260.0)] {
                hot.push(hot_box(ui, &boxes, None, Some(at), clip));
            }
        });
        output.textures_delta.clear();
        assert_eq!(hot, [Some(1), Some(0), Some(1)]);
    }

    /// A small box inside a bigger one keeps its controls while the pointer crosses the gap between it and its ×.
    #[test]
    fn a_small_face_box_keeps_its_controls_on_the_way_to_its_remove_button() {
        let clip = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(400.0, 400.0));
        let norm = lightcraft_geom::Rect { x0: 0.0, y0: 0.0, x1: 0.1, y1: 0.1 };
        for size in [40.0_f32, 48.0, 56.0, 64.0] {
            for step in [2.0_f32, 5.0] {
                for small_first in [false, true] {
                    let big = (norm, Rect::from_min_max(egui::pos2(20.0, 20.0), egui::pos2(380.0, 380.0)));
                    let small = (norm, Rect::from_min_size(egui::pos2(100.0, 100.0), egui::vec2(size, size)));
                    let (boxes, small_i) = if small_first { ([small, big], 0) } else { ([big, small], 1) };
                    let x = remove_button(small.1, clip).center();
                    let ctx = egui::Context::default();
                    let mut at = small.1.center();
                    let mut last = None;
                    loop {
                        let pointer = at;
                        let mut output = ctx.run_ui(egui::RawInput { screen_rect: Some(clip), ..Default::default() }, |ui| {
                            last = hot_box(ui, &boxes, None, Some(pointer), clip);
                        });
                        output.textures_delta.clear();
                        assert_eq!(last, Some(small_i), "size {size}, step {step}, pointer {pointer:?}");
                        if at.distance(x) < 0.5 {
                            break;
                        }
                        let d = x - at;
                        at += if d.length() <= step { d } else { d.normalized() * step };
                    }
                }
            }
        }
    }

    /// The "Add name" invitation of a nameless face under the pointer sits against it, however many nameless faces
    /// are beside it.
    #[test]
    fn a_hovered_face_invites_a_name_against_it_among_many() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        crate::theme::apply(&ctx);
        let canvas = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(400.0, 400.0));
        // ten 24 px boxes side by side, 4 px apart: each invitation is wider than a box and its gap
        let boxes: Vec<(lightcraft_geom::Rect, Rect)> = (0..10u8)
            .map(|i| {
                let s = Rect::from_min_size(egui::pos2(20.0 + f32::from(i) * 28.0, 200.0), egui::vec2(24.0, 24.0));
                let n = |v: f32| f64::from(v) / 400.0;
                (lightcraft_geom::Rect { x0: n(s.left()), y0: n(s.top()), x1: n(s.right()), y1: n(s.bottom()) }, s)
            })
            .collect();
        let mut photo = lightcraft_catalog::Photo::new(
            lightcraft_catalog::PhotoId(1),
            lightcraft_catalog::Source::Demo { scene: 0 },
            "a.jpg",
            "JPEG",
            100,
            100,
            "2026-10-01T00:00:00",
        );
        photo.meta.regions = boxes
            .iter()
            .map(|(rect, _)| lightcraft_meta::Region { rect: *rect, kind: lightcraft_meta::RegionKind::Face, name: None, description: None })
            .collect();
        let mut against = None;
        let mut output = ctx.run_ui(egui::RawInput { screen_rect: Some(canvas), ..Default::default() }, |ui| {
            let regions = RegionContext {
                photo: &photo,
                orient: lightcraft_geom::Orientation::Normal,
                hints: None,
                people: &[],
                setup: crate::panels::faces::Setup::Running,
                movable: true,
            };
            let labels =
                layout_labels(&ui.painter_at(canvas), &regions, &boxes, (false, Some(boxes[8].1.center())), canvas, (egui::vec2(14.0, 7.0), 5.0));
            against = labels[8].as_ref().map(|l| l.invitation && l.caret.is_some());
        });
        output.textures_delta.clear();
        assert_eq!(against, Some(true), "the hovered face's invitation has its caret on the face");
    }

    /// Invitations that show together don't overlap, also when the pointer is on one's label inside another's box.
    #[test]
    fn invitations_shown_together_stay_apart() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        crate::theme::apply(&ctx);
        let canvas = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(400.0, 400.0));
        // the labels of these screen boxes, with the pointer where it is (nameless faces on a 100 × 100 photo)
        let labels_of = |screen: &[Rect], pointer: Option<Pos2>| -> Vec<Rect> {
            let boxes: Vec<(lightcraft_geom::Rect, Rect)> = screen
                .iter()
                .map(|s| {
                    let n = |v: f32| f64::from(v) / 400.0;
                    (lightcraft_geom::Rect { x0: n(s.left()), y0: n(s.top()), x1: n(s.right()), y1: n(s.bottom()) }, *s)
                })
                .collect();
            let mut photo = lightcraft_catalog::Photo::new(
                lightcraft_catalog::PhotoId(1),
                lightcraft_catalog::Source::Demo { scene: 0 },
                "a.jpg",
                "JPEG",
                100,
                100,
                "2026-10-01T00:00:00",
            );
            photo.meta.regions = boxes
                .iter()
                .map(|(rect, _)| lightcraft_meta::Region { rect: *rect, kind: lightcraft_meta::RegionKind::Face, name: None, description: None })
                .collect();
            let mut rects = Vec::new();
            let mut output = ctx.run_ui(egui::RawInput { screen_rect: Some(canvas), ..Default::default() }, |ui| {
                let regions = RegionContext {
                    photo: &photo,
                    orient: lightcraft_geom::Orientation::Normal,
                    hints: None,
                    people: &[],
                    setup: crate::panels::faces::Setup::Running,
                    movable: true,
                };
                let labels = layout_labels(&ui.painter_at(canvas), &regions, &boxes, (false, pointer), canvas, (egui::vec2(14.0, 7.0), 5.0));
                rects = labels.iter().filter_map(|l| l.as_ref().map(|l| l.rect)).collect();
            });
            output.textures_delta.clear();
            rects
        };
        // a small box A, and where its invitation goes
        let a = Rect::from_min_max(egui::pos2(100.0, 200.0), egui::pos2(124.0, 224.0));
        let label_a = labels_of(&[a], None)[0];
        // a large box B that starts just above A's label's bottom edge, so the pointer on the foot of A's label is in
        // B (and not near A), and whose own invitation, above it, would lie over A's label
        let b = Rect::from_min_max(egui::pos2(a.center().x - 50.0, label_a.bottom() - 6.0), egui::pos2(a.center().x + 50.0, label_a.bottom() + 64.0));
        let pointer = egui::pos2(label_a.center().x, label_a.bottom() - 2.0);
        assert!(b.contains(pointer) && !a.expand(3.0).contains(pointer), "the pointer is on A's label, in B and not near A");
        let shown = labels_of(&[a, b], Some(pointer));
        assert_eq!(shown[0], label_a, "A's invitation is where it was");
        assert!(!shown[0].intersects(shown[1]), "{shown:?}");
    }

    /// The names of faces outside the view stay outside it, and take no room from the names in view, also when their
    /// boxes overlap each other.
    #[test]
    fn names_of_faces_outside_the_view_are_not_pulled_into_it() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        crate::theme::apply(&ctx);
        let canvas = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(400.0, 400.0));
        let labels_of = |screen: &[Rect]| -> Vec<Rect> {
            let boxes: Vec<(lightcraft_geom::Rect, Rect)> = screen
                .iter()
                .map(|s| {
                    let n = |v: f32| f64::from(v) / 400.0;
                    (lightcraft_geom::Rect { x0: n(s.left()), y0: n(s.top()), x1: n(s.right()), y1: n(s.bottom()) }, *s)
                })
                .collect();
            let mut photo = lightcraft_catalog::Photo::new(
                lightcraft_catalog::PhotoId(1),
                lightcraft_catalog::Source::Demo { scene: 0 },
                "a.jpg",
                "JPEG",
                100,
                100,
                "2026-10-01T00:00:00",
            );
            photo.meta.regions = boxes
                .iter()
                .map(|(rect, _)| lightcraft_meta::Region {
                    rect: *rect,
                    kind: lightcraft_meta::RegionKind::Face,
                    name: Some("Jane Doe".into()),
                    description: None,
                })
                .collect();
            let mut rects = Vec::new();
            let mut output = ctx.run_ui(egui::RawInput { screen_rect: Some(canvas), ..Default::default() }, |ui| {
                let regions = RegionContext {
                    photo: &photo,
                    orient: lightcraft_geom::Orientation::Normal,
                    hints: None,
                    people: &[],
                    setup: crate::panels::faces::Setup::Running,
                    movable: true,
                };
                let labels = layout_labels(&ui.painter_at(canvas), &regions, &boxes, (false, None), canvas, (egui::vec2(14.0, 7.0), 5.0));
                rects = labels.iter().map(|l| l.as_ref().map_or(Rect::NOTHING, |l| l.rect)).collect();
            });
            output.textures_delta.clear();
            rects
        };
        let seen = Rect::from_min_max(egui::pos2(150.0, 300.0), egui::pos2(190.0, 340.0));
        let alone = labels_of(&[seen])[0];
        let off = [
            // two overlapping boxes straight below the view
            Rect::from_min_max(egui::pos2(150.0, 500.0), egui::pos2(210.0, 560.0)),
            Rect::from_min_max(egui::pos2(170.0, 510.0), egui::pos2(230.0, 570.0)),
            // a row of them above and to the left, and another below and to the right
            Rect::from_min_max(egui::pos2(-300.0, -200.0), egui::pos2(-250.0, -150.0)),
            Rect::from_min_max(egui::pos2(-280.0, -190.0), egui::pos2(-230.0, -140.0)),
            Rect::from_min_max(egui::pos2(600.0, 500.0), egui::pos2(650.0, 550.0)),
            Rect::from_min_max(egui::pos2(620.0, 510.0), egui::pos2(670.0, 560.0)),
        ];
        let mut screen = off.to_vec();
        screen.push(seen);
        let labels = labels_of(&screen);
        for (label, b) in labels.iter().zip(&screen).take(off.len()) {
            assert!(!label.intersects(canvas), "the name of the face at {b:?} is out of view, at {label:?}");
        }
        assert_eq!(labels[off.len()], alone, "the names out of view take no room from the one in view");
    }

    /// A drag left over from another photo doesn't move a box of the one shown now, whether or not that photo has a
    /// box at the drag's index.
    #[test]
    fn a_drag_from_another_photo_is_dropped() {
        for index in [0, 5] {
            let (ctx, mut frame) = loupe(vec![lightcraft_geom::Rect { x0: 0.2, y0: 0.2, x1: 0.4, y1: 0.4 }]);
            frame(&[]);
            // the overlay keeps its drag in the context's data; this one is from photo 2, and the loupe shows photo 1
            let stale =
                RegionDrag { photo: lightcraft_workspace_api::PhotoRef { library: 0, id: 2 }, index, rect: ApiBounds::new(0.1, 0.1, 0.2, 0.2) };
            ctx.data_mut(|d| d.insert_temp(egui::Id::unique("region-drag"), stale));
            frame(&[egui::Event::PointerMoved(egui::pos2(120.0, 120.0))]);
            frame(&[]);
            assert!(ctx.data(|d| d.get_temp::<RegionDrag>(egui::Id::unique("region-drag"))).is_none(), "the stale drag at {index} is dropped");
        }
    }

    /// egui drops its own drag when another button comes up (a stray secondary click) or the pointer is reported gone
    /// for a moment, with the primary button still held: a dragged corner and a dragged body both follow the pointer to
    /// where the drag is let go all the same. So does one nothing interrupts, whose first move already leaves the box.
    #[test]
    fn a_face_box_drag_goes_on_when_egui_drops_its_own() {
        let button = |pos, button, pressed| egui::Event::PointerButton { pos, button, pressed, modifiers: egui::Modifiers::NONE };
        let (primary, secondary) = (egui::PointerButton::Primary, egui::PointerButton::Secondary);
        let mut failed = Vec::new();
        // the box is at 80..160 px on screen: its bottom-right corner, then its body
        for start in [egui::pos2(160.0, 160.0), egui::pos2(120.0, 120.0)] {
            let at = |by: f32| start + egui::vec2(by, by);
            let click = vec![button(at(20.0), secondary, true), button(at(20.0), secondary, false)];
            for (what, interruption) in [("nothing", vec![]), ("secondary click", click), ("pointer gone", vec![egui::Event::PointerGone])] {
                let (_, mut frame) = loupe(vec![lightcraft_geom::Rect { x0: 0.2, y0: 0.2, x1: 0.4, y1: 0.4 }]);
                frame(&[egui::Event::PointerMoved(start)]);
                frame(&[]);
                frame(&[button(start, primary, true)]);
                frame(&[egui::Event::PointerMoved(at(10.0))]);
                frame(&[egui::Event::PointerMoved(at(20.0))]);
                for event in interruption {
                    frame(&[event]);
                }
                frame(&[egui::Event::PointerMoved(at(50.0))]);
                frame(&[egui::Event::PointerMoved(at(80.0))]);
                let edits = [frame(&[button(at(80.0), primary, false)]), frame(&[]), frame(&[])];
                let moved = edits.into_iter().flatten().find_map(|e| if let RegionEdit::Resize(0, r) = e { Some(r) } else { None });
                // 80 px on the 400 px photo
                if !moved.is_some_and(|r| (r.x1 - 0.6).abs() < 0.02 && (r.y1 - 0.6).abs() < 0.02) {
                    failed.push((what, start, moved));
                }
            }
        }
        assert!(failed.is_empty(), "{failed:?}");
    }

    /// Dragging the body of a face box (not a handle) moves the whole box by the drag, keeps its
    /// size, and stays inside the photo; the move is reported once, on release.
    #[test]
    fn a_moved_face_box_keeps_its_size_and_stays_inside_the_photo() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        crate::theme::apply(&ctx);
        // the face box's × is a framework control: its runtime is installed before the first pass
        crate::LightcraftApp::new(lightcraft_engine::Session::with_demo(), crate::Services::default()).install_framework(&ctx);
        let canvas = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(400.0, 400.0));
        let frame = lightcraft_pipeline::geometry::Frame::new(100, 100, &DevelopSettings::default(), true);
        let map = CanvasMap::new(&frame, canvas);
        let mut photo = lightcraft_catalog::Photo::new(
            lightcraft_catalog::PhotoId(1),
            lightcraft_catalog::Source::Demo { scene: 0 },
            "a.jpg",
            "JPEG",
            100,
            100,
            "2026-10-01T00:00:00",
        );
        photo.meta.regions = vec![lightcraft_meta::Region {
            rect: lightcraft_geom::Rect { x0: 0.2, y0: 0.2, x1: 0.4, y1: 0.4 },
            kind: lightcraft_meta::RegionKind::Face,
            name: Some("Jane".to_string()),
            description: None,
        }];
        let mut editing = None;
        let mut run_frame = |events: &[egui::Event]| -> Option<RegionEdit> {
            let mut edit = None;
            let mut output = ctx.run_ui(egui::RawInput { screen_rect: Some(canvas), events: events.to_vec(), ..Default::default() }, |ui| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
                    let p = ui.painter_at(canvas);
                    let regions = RegionContext {
                        photo: &photo,
                        orient: lightcraft_geom::Orientation::Normal,
                        hints: None,
                        people: &[],
                        setup: crate::panels::faces::Setup::Running,
                        movable: true,
                    };
                    edit = region_overlay(ui, &p, &map, &regions, &mut editing);
                });
            });
            output.textures_delta.clear();
            edit
        };
        // the box is at 80..160 px on screen; drag its centre (120, 120) by 40 x 20 px
        let press =
            |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        run_frame(&[egui::Event::PointerMoved(egui::pos2(120.0, 120.0))]);
        run_frame(&[press(egui::pos2(120.0, 120.0), true)]);
        run_frame(&[egui::Event::PointerMoved(egui::pos2(140.0, 130.0))]);
        run_frame(&[egui::Event::PointerMoved(egui::pos2(160.0, 140.0))]);
        let edit = run_frame(&[press(egui::pos2(160.0, 140.0), false)]);
        assert!(matches!(edit, Some(RegionEdit::Resize(0, _))), "dragging the face box body reports the moved box");
        let Some(RegionEdit::Resize(index, moved)) = edit else { return };
        assert_eq!(index, 0);
        assert!(((moved.x1 - moved.x0) - 0.2).abs() < 0.02, "width kept: {moved:?}");
        assert!(((moved.y1 - moved.y0) - 0.2).abs() < 0.02, "height kept: {moved:?}");
        assert!((moved.x0 - 0.3).abs() < 0.02 && (moved.y0 - 0.25).abs() < 0.02, "moved by the drag: {moved:?}");
        assert!(moved.x0 >= 0.0 && moved.y0 >= 0.0 && moved.x1 <= 1.0 && moved.y1 <= 1.0, "inside the photo: {moved:?}");
    }
}

#[cfg(test)]
mod host_compat_tests {
    use super::*;

    #[test]
    fn host_compat_mask_exports_keep_linear_pin_and_painter_geometry() {
        let shape =
            lightcraft_develop::MaskShape::Linear { start: lightcraft_geom::Point::new(0.2, 0.3), end: lightcraft_geom::Point::new(0.6, 0.7) };
        let at = component_pin(&shape).expect("linear gradient pin");
        assert!((at.x - 0.4).abs() < 1e-12 && (at.y - 0.5).abs() < 1e-12);
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| pin(ui.painter(), Pos2::new(20.0, 20.0), true));
        assert!(!output.shapes.is_empty(), "the pin painted its circles");
        output.textures_delta.clear();
    }
}
