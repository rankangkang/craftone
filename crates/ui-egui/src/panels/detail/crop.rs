#[cfg(test)]
mod cursor;

#[cfg(test)]
use egui::Color32;
use egui::{CursorIcon, Pos2, Rect, pos2, vec2};
use lightcraft_workspace_api::{
    PhotoRef,
    crop::{CropGeometry as ApiGeometry, CropOverlay as ApiOverlay, CropStyle as ApiStyle},
    detail::{
        InteractionOwner, Point as ApiPoint, ScreenPoint,
        crop::{CropSnapshot, CropState, CropTool, Guide, GuideHit, Hit, Intent, ScreenGeometry},
    },
};
use lightcraft_workspace_runtime::detail::crop as runtime;
use lightcraft_workspace_ui::detail::crop::{self as ui_crop, GuidedPreview, Hold};
use lightcraft_workspace_ui::form::measuring;

use super::geometry::{CropMapProjection, api_geometry, api_point, engine_point};
use super::{CanvasMap, DevelopSettings, Frame, Gesture, LightcraftApp, PhotoId, Point};

pub(super) use lightcraft_workspace_api::detail::crop::{display_angle, shortest_arc, straighten_angle};

pub(crate) type CropOwner = ((u64, u64), u64);

fn photo_ref(app: &LightcraftApp, id: PhotoId) -> PhotoRef {
    PhotoRef { library: app.runtime().library_generation(), id: id.0 }
}

fn api_overlay(overlay: crate::state::CropOverlay) -> ApiOverlay {
    use crate::state::CropOverlay as O;
    match overlay {
        O::Thirds => ApiOverlay::Thirds,
        O::Grid => ApiOverlay::Grid,
        O::Golden => ApiOverlay::Golden,
        O::Diagonal => ApiOverlay::Diagonal,
        O::Triangle => ApiOverlay::Triangle,
        O::Spiral => ApiOverlay::Spiral,
        O::None => ApiOverlay::None,
    }
}

fn api_style(app: &LightcraftApp) -> ApiStyle {
    if app.ui.settings.crop_lightroom() { ApiStyle::Lightroom } else { ApiStyle::Photoshop }
}

fn crop_state(app: &LightcraftApp, id: PhotoId, preview: Option<ApiGeometry>) -> CropState {
    let tool = CropTool::from_name(&app.ui.tool);
    CropState {
        tool,
        style: api_style(app),
        overlay: api_overlay(app.ui.crop_overlay),
        overlay_orientation: app.ui.crop_overlay_orient,
        pan: app.ui.crop_pan_norm,
        selected_guide: if tool == CropTool::GuidedUpright {
            app.ui.selected_guide.filter(|(photo, _)| *photo == id.0).map(|(_, i)| i)
        } else {
            None
        },
        preview,
        size: None,
    }
}

fn interaction_owner(owner: CropOwner) -> InteractionOwner {
    let ((library, id), serial) = owner;
    InteractionOwner { photo: PhotoRef { library, id }, serial }
}

fn run_intent(app: &mut LightcraftApp, intent: &Intent) -> Result<serde_json::Value, String> {
    let commands = runtime::commands(app.runtime().session(), intent)?;
    let mut result = serde_json::Value::Null;
    for (id, params) in commands {
        result = app.run(id, params)?;
    }
    Ok(result)
}

fn loupe_clip(app: &LightcraftApp, ui: &egui::Ui) -> Rect {
    app.canvas_rect.map_or(ui.clip_rect(), |c| c.intersect(ui.clip_rect()))
}

// ------------------------------------------------------------------------ crop

pub(super) fn crop_overlay(
    app: &mut LightcraftApp,
    ui: &mut egui::Ui,
    resp: &egui::Response,
    map: &CanvasMap,
    frame: &Frame,
    d: &DevelopSettings,
    id: PhotoId,
) {
    let is_measuring = measuring(ui);
    if !is_measuring {
        drop_foreign_crop_gesture(app, id);
        end_stale_crop_gesture(app, ui, resp);
        if app.ui.tool != "guidedUpright" || app.ui.selected_guide.is_some_and(|(photo, i)| photo != id.0 || i >= d.geometry.guides.len()) {
            app.ui.selected_guide = None;
        }
    }
    if app.ui.tool == "guidedUpright" {
        guided_overlay(app, ui, resp, map, frame, d, id);
        return;
    }
    let preview = app.crop_tool_preview().map(api_geometry);
    let Some(snapshot) = runtime::read(app.runtime().session(), photo_ref(app, id), crop_state(app, id, preview)) else { return };
    let projection = CropMapProjection::new(map, frame);
    let geo = ui_crop::screen_geometry(&snapshot, &projection);
    let lr = ui_crop::lightroom(&snapshot);
    let pan = ui_crop::pan_offset(&snapshot, &projection);
    let angle = snapshot.geometry.angle;
    let clip = loupe_clip(app, ui);
    let cmd_drag = !is_measuring && resp.drag_started() && ui.input(|i| i.modifiers.command);
    let straighten_active =
        app.ui.tool == "straighten" || cmd_drag || matches!(app.gesture, Some(Gesture::StraightenLine { .. } | Gesture::CropRotate { .. }));
    if straighten_active {
        ui_crop::draw_straighten_grid(ui, &geo, clip);
    }
    if app.ui.tool == "straighten" {
        straighten_overlay(app, ui, resp, false, if lr { angle } else { 0.0 }, frame, photo_ref(app, id));
        return;
    }
    if cmd_drag || matches!(app.gesture, Some(Gesture::StraightenLine { .. })) {
        straighten_overlay(app, ui, resp, true, if lr { angle } else { 0.0 }, frame, photo_ref(app, id));
        return;
    }
    if resp.hovered() && ui.input(|i| i.modifiers.command) && !measuring(ui) {
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
    }
    ui_crop::draw_box(ui, &snapshot, &projection, &geo, clip);
    if is_measuring {
        return;
    }
    if crop_keys(app, ui, &projection, &snapshot, &geo, photo_ref(app, id)) {
        return;
    }
    CropView { app, ui, resp, map, frame, id, snapshot: &snapshot, geo: &geo, lr, pan, angle, box_updated: false }.interact();
}

/// The crop tool's pointer pass for one frame.
struct CropView<'a> {
    app: &'a mut LightcraftApp,
    ui: &'a mut egui::Ui,
    resp: &'a egui::Response,
    map: &'a CanvasMap,
    frame: &'a Frame,
    id: PhotoId,
    snapshot: &'a CropSnapshot,
    geo: &'a ScreenGeometry,
    /// Lightroom style: the box is axis-aligned and the image turns under it.
    lr: bool,
    /// The display offset of the image under the box (Lightroom style).
    pan: egui::Vec2,
    /// The crop's angle, in degrees.
    angle: f64,
    /// This frame's new-box drag was applied.
    box_updated: bool,
}

impl CropView<'_> {
    fn to_crop_space(&self, q: Pos2, angle: f64) -> ApiPoint {
        let projection = CropMapProjection::new(self.map, self.frame);
        ui_crop::crop_to_space(&projection, q, angle, self.lr, self.pan)
    }

    fn on_photo(&self, q: Pos2) -> bool {
        let projection = CropMapProjection::new(self.map, self.frame);
        ui_crop::on_photo(&projection, self.snapshot, q, self.pan)
    }

    fn inside(&self, q: Pos2) -> bool {
        let projection = CropMapProjection::new(self.map, self.frame);
        ui_crop::inside(&projection, self.snapshot, q, self.pan)
    }

    fn near_handle(&self, q: Pos2) -> bool {
        lightcraft_workspace_api::detail::crop::hit_handle(&self.geo.handles, ScreenPoint::new(q.x, q.y), 12.0).is_some()
    }

    fn rotating(&self) -> bool {
        matches!(self.app.gesture, Some(Gesture::CropRotate { .. }))
    }

    fn pointer(&self) -> Option<Pos2> {
        self.resp.hover_pos().or_else(|| if self.rotating() { self.ui.input(|i| i.pointer.latest_pos()) } else { None })
    }

    fn set_cursor(&mut self, q: Pos2) {
        let hold = Hold {
            handle: match self.app.gesture {
                Some(Gesture::CropHandle { handle, .. }) => Some(handle),
                Some(Gesture::CropPan { .. }) => Some(8),
                _ => None,
            },
            rotating: self.rotating(),
            new_box: matches!(self.app.gesture, Some(Gesture::CropNewBox { .. })),
        };
        let projection = CropMapProjection::new(self.map, self.frame);
        let presentation = ui_crop::cursor_for(self.snapshot, &projection, self.geo, q, hold);
        ui_crop::apply_cursor(self.ui, presentation, self.app.headless_host);
    }

    fn double_click_applies(&self) -> bool {
        self.resp.double_clicked() && self.resp.interact_pointer_pos().is_some_and(|q| self.inside(q) && !self.near_handle(q))
    }

    fn press_origin(&self) -> Option<Pos2> {
        if !self.resp.drag_started() {
            return None;
        }
        self.ui.input(|i| i.pointer.press_origin()).or_else(|| self.resp.interact_pointer_pos())
    }

    fn begin(&mut self, q: Pos2) -> bool {
        let photo = photo_ref(self.app, self.id);
        if let Err(e) = run_intent(self.app, &Intent::Begin { photo, label: "Crop" }) {
            self.app.ui.status = e;
            let _ = self.app.runtime_mut().session_mut().cancel_interaction();
            return false;
        }
        if let Err(e) = self.app.begin_crop() {
            self.app.ui.status = e;
            let _ = self.app.runtime_mut().session_mut().cancel_interaction();
            return false;
        }
        let d = self.app.runtime().session().develop_of(self.id).unwrap_or_default();
        let (start_rect, start_angle) = (d.crop.geometry.rect, d.crop.geometry.angle);
        let inside = self.inside(q);
        let on_photo = self.on_photo(q);
        let hit = self
            .geo
            .quad()
            .map(|quad| {
                lightcraft_workspace_api::detail::crop::crop_hit(quad, &self.geo.handles, ScreenPoint::new(q.x, q.y), inside, self.lr, on_photo)
            })
            .unwrap_or(Hit::Rotate);
        let rotate = |pivot: Pos2| Gesture::CropRotate { start_angle, last: (q - pivot).angle(), turn: 0.0, pivot, start_rect };
        let gesture = match hit {
            Hit::Handle(handle) => Gesture::CropHandle { handle, start: start_rect, angle: start_angle },
            Hit::Inside if self.lr => Gesture::CropPan { start_rect, pan0: self.app.ui.crop_pan_norm },
            Hit::Inside => Gesture::CropHandle { handle: 8, start: start_rect, angle: start_angle },
            Hit::NewBox => {
                let origin = self.ui.input(|i| i.pointer.press_origin()).unwrap_or(q);
                Gesture::CropNewBox { a0: engine_point(self.to_crop_space(origin, start_angle)), applied: false }
            }
            Hit::RotateBand | Hit::Rotate => {
                let pivot = if self.lr { self.map.screen(Point::new(0.5, 0.5)) + self.pan } else { pos2(self.geo.centre.x, self.geo.centre.y) };
                rotate(pivot)
            }
        };
        self.app.gesture = Some(gesture);
        self.app.crop_owner = crop_owner(self.app, self.id);
        true
    }

    fn lost(&mut self) -> bool {
        drop_foreign_crop_gesture(self.app, self.id)
    }

    fn drag(&mut self, q: Pos2) -> Option<f64> {
        let gesture = self.app.gesture.clone();
        let photo = photo_ref(self.app, self.id);
        let owner = interaction_owner(self.app.crop_owner?);
        let angle = self.angle;
        match gesture {
            Some(Gesture::CropHandle { handle, start, angle: start_angle }) => {
                let n = self.to_crop_space(q, angle);
                let orig = self.ui.input(|i| i.pointer.press_origin()).map(|q0| self.to_crop_space(q0, angle)).unwrap_or(n);
                let keep_ratio = self.ui.input(|i| i.modifiers.shift);
                let start_geom = ApiGeometry { rect: [start.x0, start.y0, start.x1, start.y1], angle: start_angle };
                let _ = run_intent(self.app, &Intent::Drag { photo, owner, handle, from: orig, to: n, start: start_geom, keep_ratio });
                None
            }
            Some(Gesture::CropPan { start_rect, .. }) => {
                let n = self.to_crop_space(q, angle);
                let orig = self.ui.input(|i| i.pointer.press_origin()).map(|q0| self.to_crop_space(q0, angle)).unwrap_or(n);
                let inv = ApiPoint::new(2.0 * orig.x - n.x, 2.0 * orig.y - n.y);
                let start_geom = ApiGeometry { rect: [start_rect.x0, start_rect.y0, start_rect.x1, start_rect.y1], angle };
                let _ = run_intent(self.app, &Intent::Drag { photo, owner, handle: 8, from: orig, to: inv, start: start_geom, keep_ratio: false });
                record_pan(self.app, self.id);
                None
            }
            Some(Gesture::CropNewBox { a0, applied }) => {
                let n = self.to_crop_space(q, angle);
                let keep_ratio = self.ui.input(|i| i.modifiers.shift);
                self.box_updated = run_intent(self.app, &Intent::NewBox { photo, owner, from: api_point(a0), to: n, keep_ratio }).is_ok();
                if self.box_updated && !applied {
                    self.app.gesture = Some(Gesture::CropNewBox { a0, applied: true });
                }
                None
            }
            Some(Gesture::CropRotate { start_angle, last, turn, pivot, start_rect }) => {
                let a = (q - pivot).angle();
                let turn = turn + shortest_arc(a - last);
                self.app.gesture = Some(Gesture::CropRotate { start_angle, last: a, turn, pivot, start_rect });
                let delta = display_angle(turn.to_degrees() as f64, self.frame.flip_h, self.frame.flip_v);
                let ang = (if self.lr { start_angle + delta } else { start_angle - delta }).clamp(-45.0, 45.0);
                let shown = (ang * 100.0).round() / 100.0;
                let from = ApiGeometry { rect: [start_rect.x0, start_rect.y0, start_rect.x1, start_rect.y1], angle: start_angle };
                if let Err(e) = run_intent(self.app, &Intent::Straighten { photo, owner, angle: shown, from }) {
                    self.app.ui.status = e;
                }
                Some(shown)
            }
            _ => None,
        }
    }

    fn drag_pos(&self) -> Option<Pos2> {
        if !self.resp.dragged() {
            return None;
        }
        self.resp.interact_pointer_pos()
    }

    fn stop(&mut self) {
        if self.resp.drag_stopped() && is_crop_gesture(&self.app.gesture) {
            record_pan(self.app, self.id);
            let gesture = self.app.gesture.take();
            let owner = self.app.crop_owner.take().map(interaction_owner);
            finish_crop_gesture(self.app, owner, &gesture);
        }
    }

    fn interact(&mut self) {
        let rotating = self.rotating();
        let straightening = !rotating && self.ui.input(|i| i.modifiers.command);
        if let Some(q) = self.pointer().filter(|_| !straightening) {
            self.set_cursor(q);
        }
        let readout_at = self.pointer().filter(|_| rotating);
        let mut shown_angle = self.angle;
        if self.double_click_applies() {
            let intent = Intent::Confirm { photo: photo_ref(self.app, self.id) };
            if let Err(error) = run_intent(self.app, &intent) {
                self.app.toast_error(self.ui.ctx(), error);
            }
            return;
        }
        if let Some(q) = self.press_origin()
            && !self.begin(q)
        {
            return;
        }
        if self.lost() {
            return;
        }
        if let Some(q) = self.drag_pos()
            && let Some(angle) = self.drag(q)
        {
            shown_angle = angle;
        }
        if self.lost() {
            return;
        }
        self.stop();
        let sized = match self.app.gesture {
            Some(Gesture::CropHandle { handle: 0..=7, .. }) => true,
            Some(Gesture::CropNewBox { .. }) => self.box_updated,
            _ => false,
        };
        if sized
            && let Some(at) = self.resp.interact_pointer_pos().or_else(|| self.ui.input(|i| i.pointer.latest_pos()))
            && let Some(text) = crop_size_text(self.app, self.id)
        {
            ui_crop::paint_size_readout(self.ui, at, &text, self.resp.rect);
        }
        if let Some(at) = readout_at {
            ui_crop::paint_angle_readout(self.ui, at, &crop_angle_label(shown_angle), self.resp.rect);
        }
    }
}

/// A crop drag cut short leaves its gesture behind: with no button held it is over.
fn end_stale_crop_gesture(app: &mut LightcraftApp, ui: &egui::Ui, resp: &egui::Response) {
    if app.drawing_offscreen {
        return;
    }
    if is_crop_gesture(&app.gesture) && !resp.drag_stopped() && !ui.input(|i| i.pointer.any_down()) {
        let gesture = app.gesture.take();
        let owner = app.crop_owner.take().map(interaction_owner);
        if owner.is_some() {
            finish_crop_gesture(app, owner, &gesture);
        }
    }
}

/// A crop gesture still held when the loupe is gone ends once per UI pass.
pub(crate) fn end_crop_gesture_off_loupe(app: &mut LightcraftApp) {
    if app.drawing_offscreen || !is_crop_gesture(&app.gesture) || app.ui.fullscreen || app.ui.view == crate::state::ViewMode::Detail {
        return;
    }
    let gesture = app.gesture.take();
    let owner = app.crop_owner.take();
    let ours = owner.is_some() && owner == app.runtime().active_photo_id().and_then(|id| crop_owner(app, id));
    if ours {
        finish_crop_gesture(app, owner.map(interaction_owner), &gesture);
    }
}

/// Ends the interaction a crop gesture began. A new box that never landed is rolled back.
fn finish_crop_gesture(app: &mut LightcraftApp, owner: Option<InteractionOwner>, gesture: &Option<Gesture>) {
    let Some(owner) = owner else { return };
    let photo = owner.photo;
    if matches!(gesture, Some(Gesture::CropNewBox { applied: false, .. })) {
        if let Err(e) = run_intent(app, &Intent::Cancel { photo, owner }) {
            app.ui.status = e;
        }
    } else {
        let _ = run_intent(app, &Intent::End { photo, owner });
    }
}

/// Records the pan's offset together with the rect it describes.
fn record_pan(app: &mut LightcraftApp, id: PhotoId) {
    let Some(rect) = app.runtime().session().develop_of(id).map(|d| d.crop.geometry.rect) else { return };
    if let Some(Gesture::CropPan { start_rect, pan0 }) = &app.gesture {
        let (c0, c1) = (start_rect.center(), rect.center());
        app.ui.crop_pan_norm = [pan0[0] + (c0.x - c1.x), pan0[1] + (c0.y - c1.y)];
    }
    app.ui.crop_pan_rect = Some(rect);
}

fn is_crop_gesture(gesture: &Option<Gesture>) -> bool {
    matches!(gesture, Some(Gesture::CropRotate { .. } | Gesture::CropHandle { .. } | Gesture::CropPan { .. } | Gesture::CropNewBox { .. }))
}

fn crop_owner(app: &LightcraftApp, id: PhotoId) -> Option<CropOwner> {
    Some(((app.runtime().library_generation(), id.0), app.runtime().interaction_serial()?))
}

pub(super) fn drop_foreign_crop_gesture(app: &mut LightcraftApp, id: PhotoId) -> bool {
    let ours = app.crop_owner.is_some() && app.crop_owner == crop_owner(app, id);
    if !is_crop_gesture(&app.gesture) || ours {
        return false;
    }
    app.gesture = None;
    app.crop_owner = None;
    true
}

/// Keyboard stand-ins for the crop handles: an arrow press drags the focused one by a step,
/// Return applies the crop.
fn crop_keys(
    app: &mut LightcraftApp,
    ui: &mut egui::Ui,
    projection: &dyn lightcraft_workspace_ui::detail::CropProjection,
    snapshot: &CropSnapshot,
    geo: &ScreenGeometry,
    photo: PhotoRef,
) -> bool {
    if measuring(ui) {
        return false;
    }
    let pan = ui_crop::pan_offset(snapshot, projection);
    let lr = ui_crop::lightroom(snapshot);
    let r = snapshot.geometry.rect;
    if geo.quad().is_none() {
        return false;
    }
    let pct = |v: f64| if v.is_finite() { (v * 100.0).round() as i64 } else { 0 };
    let value = format!("left {}%, top {}%, right {}%, bottom {}%", pct(r[0]), pct(r[1]), pct(r[2]), pct(r[3]));
    for (i, name) in lightcraft_workspace_api::detail::crop::HANDLE_NAMES.iter().enumerate() {
        let Some(at) = geo.handles.get(i).copied().map(|p| pos2(p.x, p.y)).or_else(|| (i == 8).then(|| pos2(geo.centre.x, geo.centre.y))) else {
            continue;
        };
        let keys = crate::canvas_keys::handle(ui, &format!("crop:{i}"), crate::i18n::tr(name), value.clone(), at);
        if keys.activated {
            if let Err(error) = run_intent(app, &Intent::Confirm { photo }) {
                app.toast_error(ui.ctx(), error);
            }
            return true;
        }
        let Some((dx, dy)) = keys.delta else { continue };
        let angle = snapshot.geometry.angle;
        let rect = projection.rect();
        let to_q = at + vec2(dx as f32 * rect.width(), dy as f32 * rect.height());
        let (from, to) = (ui_crop::crop_to_space(projection, at, angle, lr, pan), ui_crop::crop_to_space(projection, to_q, angle, lr, pan));
        let started = run_intent(app, &Intent::Begin { photo, label: "Crop" });
        if let Err(e) = started {
            app.ui.status = e;
            let _ = app.runtime_mut().session_mut().cancel_interaction();
            return false;
        }
        if let Err(e) = app.begin_crop() {
            app.ui.status = e;
            let _ = app.runtime_mut().session_mut().cancel_interaction();
            return false;
        }
        let Some(serial) = app.runtime().interaction_serial() else {
            app.end_drag();
            return false;
        };
        let owner = InteractionOwner { photo, serial };
        let start = snapshot.geometry;
        let handle = i as u8;
        let _ = run_intent(app, &Intent::Drag { photo, owner, handle, from, to, start, keep_ratio: false });
        let _ = run_intent(app, &Intent::End { photo, owner });
    }
    false
}

/// The crop angle as the rotation readout shows it.
pub(crate) fn crop_angle_label(angle: f64) -> String {
    runtime::angle_label(angle)
}

/// Where the angle readout of `size` goes for a pointer `at`, kept inside `bounds`.
#[cfg(test)]
pub(crate) fn readout_rect(at: Pos2, size: egui::Vec2, bounds: Rect) -> Rect {
    ui_crop::readout_rect(at, size, bounds)
}

/// Screen-space centre of the crop overlay.
#[cfg(test)]
pub(super) fn crop_overlay_centre(pts: &[Pos2]) -> Pos2 {
    let pts: Vec<ScreenPoint> = pts.iter().map(|p| ScreenPoint::new(p.x, p.y)).collect();
    let c = lightcraft_workspace_api::detail::crop::crop_overlay_centre(&pts);
    pos2(c.x, c.y)
}

/// How far to turn the rotation pointer so its arc bulges away from the crop outline.
#[cfg(test)]
pub(super) fn rotate_cursor_turn(pts: &[Pos2], q: Pos2, inside: bool) -> f32 {
    let pts: Vec<ScreenPoint> = pts.iter().map(|p| ScreenPoint::new(p.x, p.y)).collect();
    lightcraft_workspace_api::detail::crop::rotate_cursor_turn(&pts, ScreenPoint::new(q.x, q.y), inside)
}

/// The size photo `id` comes out at with its crop, at full resolution.
pub(crate) fn crop_size_text(app: &LightcraftApp, id: PhotoId) -> Option<String> {
    let geometry = app.crop_tool_preview().filter(|_| app.runtime().active_photo_id() == Some(id)).map(api_geometry);
    runtime::size_text(app.runtime().session(), id, geometry)
}

/// Guided Upright: draw guides and handle selection, drawing and endpoint drags.
fn guided_overlay(
    app: &mut LightcraftApp,
    ui: &mut egui::Ui,
    resp: &egui::Response,
    map: &CanvasMap,
    frame: &Frame,
    d: &DevelopSettings,
    id: PhotoId,
) {
    let photo = photo_ref(app, id);
    let Some(snapshot) = runtime::read(app.runtime().session(), photo, crop_state(app, id, None)) else { return };
    let projection = CropMapProjection::new(map, frame);
    let clip = map.rect.expand(8.0);
    let screen = ui_crop::draw_guided(ui, &snapshot, &projection, clip, snapshot.selected_guide, GuidedPreview::None);
    let q = resp.interact_pointer_pos().or_else(|| ui.input(|i| i.pointer.latest_pos()));
    let preview = |gesture: &Option<Gesture>, q: Option<Pos2>| match (gesture, q) {
        (Some(Gesture::Guide { a }), Some(q)) => GuidedPreview::Draw { start: api_point(*a), pointer: q },
        (Some(Gesture::GuideEndpoint { i, end, .. }), Some(q)) => {
            GuidedPreview::Endpoint { index: *i, end: if *end == 0 { 0 } else { 1 }, pointer: q }
        }
        _ => GuidedPreview::None,
    };
    if measuring(ui) {
        ui_crop::draw_guided_preview(ui, &snapshot, &projection, clip, preview(&app.gesture, q));
        return;
    }
    let nav = app.widgets.iter().rev().find(|(w, _)| w == "canvas:navigator").map(|(_, r)| *r);
    if ui.input(|i| i.pointer.primary_pressed())
        && let Some(q) = ui
            .input(|i| {
                i.pointer.press_origin().or_else(|| {
                    i.events.iter().rev().find_map(|e| match e {
                        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, .. } => Some(*pos),
                        _ => None,
                    })
                })
            })
            .or(resp.interact_pointer_pos())
        && resp.contains_pointer()
        && ui.ctx().layer_id_at(q) == Some(resp.layer_id)
        && resp.rect.contains(q)
        && !nav.is_some_and(|n| n.expand(5.0).contains(q))
    {
        match ui_crop::guide_hit(&screen.guides, q) {
            Some(GuideHit::Endpoint { index, end }) => app.gesture = Some(Gesture::GuideEndpoint { i: index, end: usize::from(end), from: q }),
            Some(GuideHit::Line { index }) => {
                app.ui.selected_guide = if snapshot.selected_guide == Some(index) { None } else { Some((id.0, index)) };
            }
            None => {
                app.ui.selected_guide = None;
                app.gesture = Some(Gesture::Guide { a: map.norm(q) });
            }
        }
    }
    let q = resp.interact_pointer_pos().or_else(|| ui.input(|i| i.pointer.latest_pos()));
    ui_crop::draw_guided_preview(ui, &snapshot, &projection, clip, preview(&app.gesture, q));
    if ui.input(|i| i.pointer.any_released()) {
        match app.gesture.take() {
            Some(Gesture::GuideEndpoint { i, end, from }) => {
                app.ui.selected_guide = Some((id.0, i));
                if let (Some(q), Some(guide)) = (q, d.geometry.guides.get(i)) {
                    let fixed_t = if end == 0 { guide.1 } else { guide.0 };
                    let new_t = frame.transformed_to_corrected(map.norm(q));
                    let (a, b) = if end == 0 { (new_t, fixed_t) } else { (fixed_t, new_t) };
                    let (na, nb) = (frame.corrected_to_transformed(a), frame.corrected_to_transformed(b));
                    let moved = from.distance(q) > 2.0;
                    if moved && na.dist(nb) > 0.02 {
                        let guide = Guide::new(api_point(a), api_point(b));
                        let _ = run_intent(app, &Intent::MoveGuide { photo, index: i, end: if end == 0 { 0 } else { 1 }, guide });
                    }
                }
            }
            Some(Gesture::Guide { a }) => {
                if let Some(q) = q
                    && map.norm(q).dist(a) > 0.02
                {
                    let b = map.norm(q);
                    let (ca, cb) = (frame.transformed_to_corrected(a), frame.transformed_to_corrected(b));
                    let guide = Guide::new(api_point(ca), api_point(cb));
                    let _ = run_intent(app, &Intent::SetGuides { photo, guides: vec![guide], add: true });
                }
            }
            other => app.gesture = other,
        }
    }
}

// ------------------------------------------------------------------------ straighten

fn straighten_overlay(app: &mut LightcraftApp, ui: &mut egui::Ui, resp: &egui::Response, held: bool, base: f64, frame: &Frame, photo: PhotoRef) {
    if !measuring(ui) {
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
    }
    if measuring(ui) {
        if let Some(Gesture::StraightenLine { a }) = app.gesture.clone()
            && let Some(b) = resp.interact_pointer_pos().or_else(|| resp.hover_pos())
        {
            ui_crop::draw_straighten_line(ui, loupe_clip(app, ui), a, b);
        }
        return;
    }
    if !held && resp.double_clicked() {
        auto_straighten(app, ui.ctx(), photo);
        app.ui.tool.clear();
        app.gesture = None;
        return;
    }
    if resp.drag_started()
        && let Some(q) = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos())
    {
        app.gesture = Some(Gesture::StraightenLine { a: q });
    }
    let Some(Gesture::StraightenLine { a }) = app.gesture.clone() else { return };
    let Some(b) = resp.interact_pointer_pos().or(resp.hover_pos()) else { return };
    ui_crop::draw_straighten_line(ui, loupe_clip(app, ui), a, b);
    if resp.drag_stopped() {
        app.gesture = None;
        let v = b - a;
        if v.length() > 8.0 {
            let deg = v.y.atan2(v.x).to_degrees() as f64;
            let angle = straighten_angle(base, deg, frame.flip_h, frame.flip_v);
            let _ = run_intent(app, &Intent::StraightenLine { photo, angle });
        }
        if !held {
            app.ui.tool.clear();
        }
    }
}

fn auto_straighten(app: &mut LightcraftApp, ctx: &egui::Context, photo: PhotoRef) {
    match run_intent(app, &Intent::AutoStraighten { photo }) {
        Ok(r) if r.get("changed").and_then(serde_json::Value::as_bool) == Some(false) => {
            app.toast(ctx, crate::i18n::tr("No horizon or vertical lines to level by"));
        }
        Ok(_) => {}
        Err(e) => app.toast(ctx, e),
    }
}

// ------------------------------------------------------------------------ geometry adapters

#[cfg(test)]
fn screen_points(pts: &[Pos2]) -> Vec<ScreenPoint> {
    pts.iter().map(|p| ScreenPoint::new(p.x, p.y)).collect()
}

#[cfg(test)]
fn api_rect(r: Rect) -> lightcraft_workspace_api::geometry::Rect {
    lightcraft_workspace_api::geometry::Rect::new(r.min.x, r.min.y, r.max.x, r.max.y)
}

/// Lightroom-style dimming: the turned photo minus the axis-aligned box.
#[cfg(test)]
pub(super) fn dim_outside_box(photo: [Pos2; 4], bx: Rect, color: Color32) -> egui::epaint::Mesh {
    let photo = photo.map(|p| ScreenPoint::new(p.x, p.y));
    let mesh = lightcraft_workspace_api::detail::crop::dim_outside_box(photo, api_rect(bx));
    ui_crop::colored_mesh(&mesh, color)
}

/// Draw the photo's texture turned by `angle` about its centre.
pub(super) fn draw_rotated_image(p: &egui::Painter, tex: egui::TextureId, r: Rect, angle: f64) {
    ui_crop::draw_rotated_image(p, tex, r, angle);
}

/// A crop box's corners in the order they appear on screen when flipped.
#[cfg(test)]
pub(super) fn flipped_corners(pts: &[Pos2], flip_h: bool, flip_v: bool) -> [Pos2; 4] {
    let api = lightcraft_workspace_api::detail::crop::flipped_corners(&screen_points(pts), flip_h, flip_v);
    api.map(|p| pos2(p.x, p.y))
}

/// The dimming outside the crop box: the photo minus the crop quad.
#[cfg(test)]
pub(super) fn outside_crop_mesh(img: Rect, quad: &[Pos2; 4], color: Color32) -> egui::epaint::Mesh {
    let quad = quad.map(|p| ScreenPoint::new(p.x, p.y));
    let mesh = lightcraft_workspace_api::detail::crop::outside_crop_mesh(api_rect(img), &quad);
    ui_crop::colored_mesh(&mesh, color)
}

#[cfg(test)]
mod tests {
    use super::{shortest_arc, straighten_angle};

    /// A horizon 10° off the photo's own level reads as a horizon however far the display is
    /// turned (the old fold on screen took 50° for a vertical and asked for 80°); with the display
    /// straight nothing changes.
    #[test]
    fn straightening_folds_the_line_on_the_unturned_photo() {
        let turned = straighten_angle(40.0, 50.0, false, false);
        assert!((turned - -10.0).abs() < 1e-9, "{turned}");
        // as the line, seen on the photo, is: a 10° tilt leaves an angle of its own size, either way
        assert!(turned.abs() < 45.0);
        // straight display: a line near vertical is plumb, near level is a horizon
        assert!((straighten_angle(0.0, 80.0, false, false) - 10.0).abs() < 1e-9);
        assert!((straighten_angle(0.0, 6.0, false, false) - -6.0).abs() < 1e-9);
        // mirrored once, the turn on screen reverses with the line, so the same horizon asks for
        // the same correction
        let flipped = straighten_angle(40.0, -50.0, true, false);
        assert!((flipped - turned).abs() < 1e-9, "{flipped} vs {turned}");
    }

    /// A stored angle far out of range still folds to a level angle, and the fold ends.
    #[test]
    fn straightening_folds_a_huge_angle() {
        let a = straighten_angle(1e20, 10.0, false, false);
        assert!(a.is_finite() && (-45.0..=45.0).contains(&a), "{a}");
        assert!(straighten_angle(f64::NAN, 10.0, false, false).is_finite());
    }

    use std::f32::consts::PI;

    /// The pointer crossing the back of the dial is a small step of the right sign.
    #[test]
    fn crossing_the_back_of_the_dial_is_a_small_step() {
        let from = PI - 0.05;
        let to = -PI + 0.05;
        let d = shortest_arc(to - from);
        assert!(d > 0.0 && d < 0.2, "{d}");
        let d = shortest_arc(from - to);
        assert!(d < 0.0 && d > -0.2, "{d}");
        assert!(shortest_arc(0.1).abs() < 0.2);
    }
}
