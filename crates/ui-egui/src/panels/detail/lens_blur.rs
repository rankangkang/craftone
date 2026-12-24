//! Host adapter for Lens Blur's focus-shape and refinement-brush overlays.

use lightcraft_develop::{DevelopSettings, FocusArea};
use lightcraft_geom::Point as EnginePoint;
use lightcraft_workspace_api::detail::{
    Point,
    brush::BrushGesture,
    lens_blur::{BrushMode, BrushSettings, FocusEllipse, Handle, Intent, ShapeGesture},
};
use lightcraft_workspace_runtime::detail::lens_blur as runtime;
use lightcraft_workspace_ui::detail::{
    BrushPainter, BrushPreview,
    lens_blur::{self as view, Applied, Host},
};

use super::geometry::{CanvasMap, MapProjection};
use super::host::{self, GestureKind, GestureMeta};
use super::{Gesture, LightcraftApp};

struct BlurHost<'a> {
    app: &'a mut LightcraftApp,
    ctx: egui::Context,
}

impl Host for BlurHost<'_> {
    fn apply(&mut self, intent: &Intent) -> Result<Applied, String> {
        let commands = runtime::commands(self.app.runtime().session(), intent)?;
        let result = host::run_commands(self.app, commands)?;
        Ok(match intent {
            Intent::BeginShape { .. } => Applied::Interaction(host::interaction_owner(self.app, intent.photo(), &result)),
            _ => Applied::Done,
        })
    }

    fn toast(&mut self, message: &str) {
        self.app.toast(&self.ctx, message);
    }
}

struct LivePainter<'a> {
    live: &'a mut Option<crate::brush_live::LiveStroke>,
    per_radius: bool,
    by_stroke: bool,
}

impl BrushPainter for LivePainter<'_> {
    fn paint(&mut self, ui: &egui::Ui, painter: &egui::Painter, preview: BrushPreview<'_>) {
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

fn from_engine(area: FocusArea) -> FocusEllipse {
    FocusEllipse { center: Point::new(area.center.x, area.center.y), rx: area.rx, ry: area.ry }
}

fn to_engine(area: FocusEllipse) -> FocusArea {
    FocusArea { center: EnginePoint::new(area.center.x, area.center.y), rx: area.rx, ry: area.ry }
}

/// Lens Blur's fixed focus shape on the photo (Edit Shape): moving it, stretching its width or
/// height, and one undo step per drag.
pub(super) fn lens_blur_shape_overlay(app: &mut LightcraftApp, ui: &mut egui::Ui, resp: &egui::Response, map: &CanvasMap, d: &DevelopSettings) {
    let Some(photo) = host::active_photo(app) else { return };
    let is_measuring = lightcraft_workspace_ui::form::measuring(ui);
    let snapshot = runtime::read_shape_from(app.runtime().session(), photo, d);
    let clip = app.canvas_rect.unwrap_or(map.rect);
    let projection = MapProjection { map };
    let previous = app.gesture.clone();
    let meta = host::gesture_meta(ui.ctx(), GestureKind::LensBlurArea);
    let mut gesture = match &previous {
        Some(Gesture::LensBlurArea { handle, original }) => Handle::from_id(*handle).map(|handle| ShapeGesture {
            photo: meta.map_or(photo, |m| m.photo),
            handle,
            original: from_engine(*original),
            owner: meta.and_then(|m| m.owner),
        }),
        _ => None,
    };
    let mut host = BlurHost { app, ctx: ui.ctx().clone() };
    view::shape_overlay(ui, resp, &projection, &snapshot, clip, &mut gesture, &mut host);
    let app = host.app;
    if is_measuring {
        return;
    }
    match gesture {
        Some(g) => {
            app.gesture = Some(Gesture::LensBlurArea { handle: g.handle.id(), original: to_engine(g.original) });
            host::remember_gesture(ui.ctx(), Some(GestureMeta { kind: GestureKind::LensBlurArea, photo: g.photo, owner: g.owner }));
        }
        None => {
            if matches!(previous, Some(Gesture::LensBlurArea { .. })) {
                app.gesture = None;
            }
            if meta.is_some() {
                host::remember_gesture(ui.ctx(), None);
            }
        }
    }
}

/// Lens Blur Brush Refinement on the photo: the brush circle (size and feather), the stroke being
/// painted (green: Focus, red: Blur), committed as `lensBlur.brushStroke` when the drag ends.
pub(super) fn lens_blur_brush_overlay(app: &mut LightcraftApp, ui: &mut egui::Ui, resp: &egui::Response, map: &CanvasMap, d: &DevelopSettings) {
    let Some(photo) = host::active_photo(app) else { return };
    let is_measuring = lightcraft_workspace_ui::form::measuring(ui);
    let focus = app.ui.tool == "lensBlurFocus";
    let settings = BrushSettings {
        mode: if focus { BrushMode::Focus } else { BrushMode::Blur },
        size: f64::from(app.ui.brush_size),
        feather: f64::from(app.ui.brush_feather),
        flow: f64::from(app.ui.brush_flow),
        amount: f64::from(app.ui.lens_blur_brush_amount),
        auto_mask: app.ui.brush_auto_mask,
        pressure: app.ui.brush_pressure,
    };
    let snapshot = runtime::read_brush_from(app.runtime().session(), photo, d, settings);
    let clip = app.canvas_rect.unwrap_or(map.rect);
    let projection = MapProjection { map };
    let previous = app.gesture.clone();
    let meta = host::gesture_meta(ui.ctx(), GestureKind::Brush);
    let mut gesture = match &previous {
        Some(Gesture::Brush { points, pressure, live }) => Some(BrushGesture {
            photo: meta.map_or(photo, |m| m.photo),
            points: points.iter().map(|p| Point::new(p.x, p.y)).collect(),
            pressure: pressure.clone(),
            live: *live,
        }),
        _ => None,
    };
    let per_radius = lightcraft_pipeline::masks::flow_per_radius(d);
    let by_stroke = lightcraft_pipeline::masks::stroke_feather(d) && !app.ui.brush_auto_mask;
    let mut live = if is_measuring { None } else { app.brush_live.take() };
    let mut host = BlurHost { app, ctx: ui.ctx().clone() };
    let mut painter = LivePainter { live: &mut live, per_radius, by_stroke };
    view::brush_overlay(
        ui,
        resp,
        &projection,
        view::BrushOverlay { snapshot: &snapshot, clip, gesture: &mut gesture, painter: &mut painter, host: &mut host },
    );
    let app = host.app;
    if is_measuring {
        return;
    }
    app.brush_live = live;
    match gesture {
        Some(g) => {
            app.gesture =
                Some(Gesture::Brush { points: g.points.iter().map(|p| EnginePoint::new(p.x, p.y)).collect(), pressure: g.pressure, live: g.live });
            host::remember_gesture(ui.ctx(), Some(GestureMeta { kind: GestureKind::Brush, photo: g.photo, owner: None }));
        }
        None => {
            if matches!(previous, Some(Gesture::Brush { .. })) {
                app.gesture = None;
            }
            if meta.is_some() {
                host::remember_gesture(ui.ctx(), None);
            }
        }
    }
}
