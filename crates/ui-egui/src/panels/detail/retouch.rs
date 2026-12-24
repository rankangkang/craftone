//! Host adapter for Remove-tool spots and Red Eye overlays.

use egui::{Id, Pos2, Ui};
use lightcraft_develop::DevelopSettings;
#[cfg(test)]
use lightcraft_develop::SpotMode as EngineSpotMode;
use lightcraft_geom::Point as EnginePoint;
use lightcraft_workspace_api::detail::{Point, retouch::Intent};
#[cfg(test)]
use lightcraft_workspace_api::detail::{
    ScreenPoint,
    retouch::{OUTLINE_GAP, grab_distance},
};
use lightcraft_workspace_runtime::detail::retouch as runtime;
use lightcraft_workspace_ui::detail::{
    CanvasKeys, KeyInput,
    retouch::{self as view, Applied, EyeGesture, Gesture as UiGesture, Host, SpotView},
};

use super::geometry::{CanvasMap, MapProjection};
use super::host::{self, GestureKind, GestureMeta};
use super::{Gesture, LightcraftApp};
use crate::panels::workspace_text::HostText;

#[cfg(test)]
pub(super) use lightcraft_workspace_api::detail::retouch::feather_band;
pub(crate) use lightcraft_workspace_api::detail::retouch::spot_brush;
#[cfg(test)]
pub(super) use lightcraft_workspace_ui::detail::retouch::brush_circles;
#[cfg(test)]
pub(super) const SPOT_BODIES: &str = lightcraft_workspace_api::detail::retouch::SPOT_BODIES;
#[cfg(test)]
pub(super) type SpotBodies = lightcraft_workspace_api::detail::retouch::SpotBodies;
#[cfg(test)]
pub(super) fn spot_band(band: (f32, f32)) -> (f32, f32) {
    lightcraft_workspace_api::detail::retouch::spot_band(band)
}

fn api_point(p: EnginePoint) -> Point {
    Point::new(p.x, p.y)
}

fn engine_point(p: Point) -> EnginePoint {
    EnginePoint::new(p.x, p.y)
}

/// How far from its stroke a spot is drawn and can be grabbed, on a photo whose long edge is `long` on screen.
#[cfg(test)]
pub(super) fn grab_radius(s: &lightcraft_develop::Spot, long: f64) -> f32 {
    feather_band(s.mode == EngineSpotMode::Fill, (s.size * long) as f32, s.feather as f32).1 + OUTLINE_GAP
}

/// The target or source among `bodies` under `q` (its pin or anywhere along its stroke) as `(spot, is
/// source, distance)`: the selected spot's first, then the nearest.
#[cfg(test)]
pub(super) fn spot_under(bodies: &[(usize, bool, Vec<Pos2>, f32)], active: Option<usize>, q: Pos2) -> Option<(usize, bool, f32)> {
    let q = ScreenPoint::new(q.x, q.y);
    bodies
        .iter()
        .filter_map(|(spot, source, pts, r)| {
            let pts: Vec<ScreenPoint> = pts.iter().map(|p| ScreenPoint::new(p.x, p.y)).collect();
            Some((*spot, *source, grab_distance(&pts, q, r.max(8.0))?))
        })
        .min_by(|a, b| (Some(a.0) != active, a.2).partial_cmp(&(Some(b.0) != active, b.2)).unwrap_or(std::cmp::Ordering::Equal))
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

struct RetouchHost<'a> {
    app: &'a mut LightcraftApp,
    ctx: egui::Context,
}

impl Host for RetouchHost<'_> {
    fn apply(&mut self, intent: &Intent) -> Result<Applied, String> {
        let commands = runtime::commands(self.app.runtime().session(), intent)?;
        let result = host::run_commands(self.app, commands)?;
        Ok(match intent {
            Intent::BeginSpotEdit { .. } | Intent::BeginEyeEdit { .. } => {
                Applied::Interaction(host::interaction_owner(self.app, intent.photo(), &result))
            }
            Intent::SelectEye { index, .. } => {
                self.app.ui.eye = *index;
                Applied::Done
            }
            Intent::AddEye { .. } => {
                let index = runtime::added_index(&result);
                self.app.ui.eye = index;
                Applied::Index(index)
            }
            Intent::DeleteEye { index, .. } => {
                if self.app.ui.eye > *index {
                    self.app.ui.eye -= 1;
                } else if self.app.ui.eye == *index {
                    self.app.ui.eye = 0;
                }
                Applied::Done
            }
            _ => Applied::Done,
        })
    }

    fn toast_error(&mut self, message: &str) {
        self.app.toast_error(&self.ctx, message);
    }
}

/// The Remove tool on the photo: spot outlines, pins, dragging, painting and keyboard stand-ins.
pub(super) fn remove_overlay(app: &mut LightcraftApp, ui: &mut egui::Ui, resp: &egui::Response, map: &CanvasMap, d: &DevelopSettings) {
    let Some(photo) = host::active_photo(app) else { return };
    let is_measuring = lightcraft_workspace_ui::form::measuring(ui);
    let Some(snapshot) = runtime::read_spots_for(app.runtime().session(), photo, d) else { return };
    let projection = MapProjection { map };
    let tool = app.ui.tool.clone();
    let view = SpotView {
        snapshot: &snapshot,
        tool: &tool,
        tool_overlay: host::overlay_mode(app.ui.tool_overlay),
        pins_live: super::masks::pins_live(app, resp, map),
        brush_size: f64::from(app.ui.remove_size),
        brush_feather: f64::from(app.ui.remove_feather),
        brush_opacity: f64::from(app.ui.remove_opacity),
        canvas: app.canvas_rect.unwrap_or(map.rect),
    };
    let previous = app.gesture.clone();
    let stored = host::gesture_meta(ui.ctx(), GestureKind::SpotMove).or_else(|| host::gesture_meta(ui.ctx(), GestureKind::SpotPaint));
    let mut gesture = match &previous {
        Some(Gesture::SpotMove { spot, source }) => {
            Some(UiGesture::Move { photo: stored.map_or(photo, |m| m.photo), index: *spot, source: *source, owner: stored.and_then(|m| m.owner) })
        }
        Some(Gesture::Spot { points }) => {
            Some(UiGesture::Paint { photo: stored.map_or(photo, |m| m.photo), points: points.iter().copied().map(api_point).collect() })
        }
        _ => None,
    };
    let mut host = RetouchHost { app, ctx: ui.ctx().clone() };
    let mut keys = HostKeys;
    view::remove_overlay(ui, resp, &projection, &view, &mut gesture, &mut view::RemoveContext { host: &mut host, keys: &mut keys, text: &HostText });
    let app = host.app;
    if is_measuring {
        return;
    }
    match gesture {
        Some(UiGesture::Move { photo: p, index, source, owner }) => {
            app.gesture = Some(Gesture::SpotMove { spot: index, source });
            host::remember_gesture(ui.ctx(), Some(GestureMeta { kind: GestureKind::SpotMove, photo: p, owner }));
        }
        Some(UiGesture::Paint { photo: p, points }) => {
            app.gesture = Some(Gesture::Spot { points: points.into_iter().map(engine_point).collect() });
            host::remember_gesture(ui.ctx(), Some(GestureMeta { kind: GestureKind::SpotPaint, photo: p, owner: None }));
        }
        None => {
            if matches!(previous, Some(Gesture::SpotMove { .. } | Gesture::Spot { .. })) {
                app.gesture = None;
                host::remember_gesture(ui.ctx(), None);
            }
        }
    }
}

/// Red Eye tool: drag an ellipse over an eye (a new correction), click one to select it.
pub(super) fn eye_overlay(app: &mut LightcraftApp, ui: &mut egui::Ui, resp: &egui::Response, map: &CanvasMap, d: &DevelopSettings) {
    let Some(photo) = host::active_photo(app) else { return };
    let is_measuring = lightcraft_workspace_ui::form::measuring(ui);
    let Some(snapshot) = runtime::read_eyes_for(app.runtime().session(), photo, d, app.ui.eye, app.ui.eye_pet) else { return };
    let projection = MapProjection { map };
    let previous = app.gesture.clone();
    let meta = host::gesture_meta(ui.ctx(), GestureKind::Eye);
    let mut gesture = match &previous {
        Some(Gesture::Eye { a }) => Some(EyeGesture::Draw { photo: meta.map_or(photo, |m| m.photo), a: api_point(*a) }),
        Some(Gesture::EyeMove { index }) => {
            Some(EyeGesture::Move { photo: meta.map_or(photo, |m| m.photo), index: *index, owner: meta.and_then(|m| m.owner) })
        }
        _ => None,
    };
    let mut host = RetouchHost { app, ctx: ui.ctx().clone() };
    view::eye_overlay(ui, resp, &projection, &snapshot, &mut gesture, &mut host, &HostText);
    let app = host.app;
    if is_measuring {
        return;
    }
    match gesture {
        Some(EyeGesture::Draw { photo: p, a }) => {
            app.gesture = Some(Gesture::Eye { a: engine_point(a) });
            host::remember_gesture(ui.ctx(), Some(GestureMeta { kind: GestureKind::Eye, photo: p, owner: None }));
        }
        Some(EyeGesture::Move { photo: p, index, owner }) => {
            app.gesture = Some(Gesture::EyeMove { index });
            host::remember_gesture(ui.ctx(), Some(GestureMeta { kind: GestureKind::Eye, photo: p, owner }));
        }
        None => {
            if matches!(previous, Some(Gesture::Eye { .. } | Gesture::EyeMove { .. })) {
                app.gesture = None;
                host::remember_gesture(ui.ctx(), None);
            }
        }
    }
}

#[cfg(test)]
mod host_compat_tests {
    use super::*;

    #[test]
    fn host_compat_spot_exports_keep_grab_geometry_and_selection() {
        let spot = lightcraft_develop::Spot::default();
        assert!(grab_radius(&spot, 1000.0) > 20.0);
        assert_eq!(spot_band(feather_band(false, 100.0, 50.0)).1, 103.0);
        assert_eq!(SPOT_BODIES, "remove-spot-bodies");
        assert!(SpotBodies::default().bodies.is_empty());
        let hit = spot_under(&[(0, false, vec![Pos2::new(20.0, 20.0)], 10.0)], None, Pos2::new(22.0, 22.0));
        assert_eq!(hit.map(|(index, source, _)| (index, source)), Some((0, false)));
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| brush_circles(ui.painter(), Pos2::new(20.0, 20.0), (6.0, 10.0)));
        assert!(!output.shapes.is_empty(), "the brush rings painted");
        output.textures_delta.clear();
    }
}
