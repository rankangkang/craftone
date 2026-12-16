//! Saved locations on the Map view (LRC-MAP-LOCATIONS): every location in view is a circle with its
//! name; the active one (picked in the list) has a centre and a radius handle that move it (unless
//! Lock Markers is on), saved when let go (`map.location.update`). The list in the navigator panel
//! shows each location with the photos in view inside it, a checkbox selecting them, a private
//! mark, and a right-click menu (Go To, Select Photos, Rename…, Private, Delete… with a
//! confirmation). `+` makes one at the map's centre, or around the selected photos with a position.
//! Distances are along the Earth's surface (`lightcraft_catalog::rules::GpsCircle`), so circles
//! across the antimeridian and around a pole work. Ported in spirit from PR #906 (Jason Baldwin).

use crate::{LightcraftApp, state::MapUi};
use egui::{Painter, Pos2, Rect};
use lightcraft_engine::map::Viewport;
use lightcraft_geom::LatLon;
pub use lightcraft_workspace_ui::map_view::LocationDrag;
use serde_json::{Value, json};

/// A location as drawn this frame (`map.state` → `locations`).
#[derive(Clone, Debug)]
pub struct DrawnLocation {
    pub id: u64,
    pub at: Pos2,
    pub radius_px: f32,
    pub active: bool,
}

/// Adapt the engine's projected circles into the independent canvas surface.
pub fn draw(app: &mut LightcraftApp, ui: &egui::Ui, painter: &Painter, canvas: Rect, vp: &Viewport, m: &MapUi) {
    use lightcraft_workspace_api::map as v;
    let movement = m.location_drag.map(|d| v::LocationMove {
        id: d.id,
        handle: d.handle,
        at: v::Point { x: f64::from(d.at.x - canvas.left()), y: f64::from(d.at.y - canvas.top()) },
    });
    let model =
        lightcraft_workspace_runtime::map_view::circles(&app.session, lightcraft_workspace_runtime::map_view::view(*vp), m.active_location, movement);
    let output = lightcraft_workspace_ui::map_view::circles(
        ui,
        painter,
        canvas,
        &model,
        lightcraft_workspace_ui::map_view::CircleOptions { locked: m.locked, view: lightcraft_workspace_runtime::map_view::view(*vp) },
        &super::map_labels(ui.ctx()),
    );
    app.map_drawn.locations.extend(output.drawn.into_iter().map(|(id, at, radius_px, active)| DrawnLocation { id, at, radius_px, active }));
    if let Some(id) = output.focused {
        crate::canvas_keys::mark_focused(ui.ctx(), id);
    }
    if let Some(r) = output.operation
        && let Err(e) = lightcraft_workspace_runtime::map_view::command(&app.session, &r).and_then(|(id, p)| app.run(id, p))
    {
        app.toast(ui.ctx(), e);
    }
}

/// Zoom that shows a circle of `radius` metres in a map of ~800 points.
pub fn zoom_for(radius: f64) -> f64 {
    let r = if radius.is_finite() { radius.max(1.0) } else { 1000.0 };
    (40_075_016.0 / (r * 2.0 * 3.0)).log2().clamp(2.0, 17.0)
}

/// The navigator panel's list: each location with the photos in view inside it, a checkbox
/// selecting them, a private mark, a right-click menu; `+` makes a new one.
pub fn list(app: &mut LightcraftApp, ui: &mut egui::Ui, m: &mut MapUi, center: &mut LatLon, zoom: &mut f64) {
    use lightcraft_workspace_api::map as v;
    use lightcraft_workspace_runtime::locations as runtime;
    if app.caches.map_locations.changed_library(&app.session) {
        m.renaming = None;
        m.confirm_delete = None;
        m.active_location = None;
    }
    let counts = app.map_points.saved(&app.session, &mut app.caches.photos, app.selection_seen.1);
    let model = app.caches.map_locations.view(&app.session, counts);
    let mut state = v::LocationState { active: m.active_location, renaming: m.renaming.take(), confirm_delete: m.confirm_delete };
    let labels = super::map_labels(ui.ctx());
    let ctx = ui.ctx().clone();
    let action = lightcraft_workspace_ui::locations::list(ui, &mut state, &model, &labels, crate::text_field::options(&ctx));
    m.active_location = state.active;
    m.renaming = state.renaming;
    m.confirm_delete = state.confirm_delete;
    if let Some(r) = action {
        let result = runtime::operation(&mut app.session, &r).and_then(|out| {
            match out {
                runtime::Outcome::New => {
                    new_location(app, ui.ctx(), m, *center);
                }
                runtime::Outcome::View { lat, lon, radius } => {
                    if let Some(c) = LatLon::new(lat, lon) {
                        *center = c;
                        *zoom = zoom_for(radius);
                        m.fitted = true;
                    }
                    m.active_location = Some(r.id);
                }
                runtime::Outcome::Command(id, p) => {
                    app.run(id, p)?;
                    if matches!(r.action, v::LocationAction::Rename(_)) {
                        m.renaming = None;
                    }
                    if matches!(r.action, v::LocationAction::Remove) {
                        m.confirm_delete = None;
                        if m.active_location == Some(r.id) {
                            m.active_location = None;
                        }
                    }
                }
            };
            Ok(())
        });
        if let Err(e) = result {
            app.toast(ui.ctx(), e);
        }
    }
}

/// `+`: a location around the selected photos that have a position, else at the map's centre.
fn new_location(app: &mut LightcraftApp, ctx: &egui::Context, m: &mut MapUi, center: LatLon) {
    let n = app.session.map.locations.len() + 1;
    let name = crate::i18n::tr_format!("Location {n}", n = n);
    let request = lightcraft_workspace_api::map::Request {
        library: app.session.library_generation(),
        operation: lightcraft_workspace_api::map::Operation::NewLocation { name: name.clone(), center: [center.lat, center.lon] },
    };
    let result = lightcraft_workspace_runtime::map_view::command(&app.session, &request).and_then(|(id, p)| app.run(id, p));
    match result {
        Ok(v) => {
            m.active_location = v["id"].as_u64();
            m.renaming = m.active_location.map(|id| (id, name));
        }
        Err(e) => app.toast(ctx, e),
    }
}

/// What a list row, its menu or the confirmation asked for.
/// (`view`: the map's centre and zoom, which Go To moves)
/// `map.state` → `locations`: each location drawn last frame `{id, x, y, radiusPx, active}`.
pub fn state(app: &LightcraftApp) -> Value {
    json!(
        app.map_drawn
            .locations
            .iter()
            .map(|l| json!({"id": l.id, "x": l.at.x, "y": l.at.y, "radiusPx": l.radius_px, "active": l.active}))
            .collect::<Vec<_>>()
    )
}
