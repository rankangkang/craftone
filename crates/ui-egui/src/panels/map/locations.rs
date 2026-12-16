//! Saved locations on the Map view (LRC-MAP-LOCATIONS): every location in view is a circle with its
//! name; the active one (picked in the list) has a centre and a radius handle that move it (unless
//! Lock Markers is on), saved when let go (`map.location.update`). The list in the navigator panel
//! shows each location with the photos in view inside it, a checkbox selecting them, a private
//! mark, and a right-click menu (Go To, Select Photos, Rename…, Private, Delete… with a
//! confirmation). `+` makes one at the map's centre, or around the selected photos with a position.
//! Distances are along the Earth's surface (`lightcraft_catalog::rules::GpsCircle`), so circles
//! across the antimeridian and around a pole work. Ported in spirit from PR #906 (Jason Baldwin).

use egui::{Align2, FontId, Painter, Pos2, Rect, Stroke, pos2, vec2};
use lightcraft_catalog::rules::{EARTH_RADIUS_M, distance_m};
use lightcraft_engine::locations::SavedLocation;
use lightcraft_engine::map::Viewport;
use lightcraft_geom::{LatLon, Point};
use serde_json::{Value, json};

use crate::LightcraftApp;
use crate::state::MapUi;
use crate::theme::Tokens;

/// How far from a handle a press still takes it (points).
const HANDLE_HIT: f32 = 9.0;
/// A handle of the active location being dragged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Handle {
    Centre,
    Radius,
}

/// The active location's handle being dragged: which location and handle, and where it is now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LocationDrag {
    pub id: u64,
    pub handle: Handle,
    pub at: Pos2,
}

/// A location as drawn this frame (`map.state` → `locations`).
#[derive(Clone, Debug)]
pub struct DrawnLocation {
    pub id: u64,
    pub at: Pos2,
    pub radius_px: f32,
    pub active: bool,
}

/// Screen points per metre at latitude `lat` for view `vp` (0 when it can't be told).
fn px_per_metre(vp: &Viewport, lat: f64) -> f64 {
    let world = lightcraft_engine::map::mercator::world_size(vp.zoom);
    let metres_round = 2.0 * std::f64::consts::PI * EARTH_RADIUS_M * lat.to_radians().cos().abs();
    if metres_round > 1.0 { world / metres_round } else { 0.0 }
}

/// Where `l` is drawn on a canvas at `origin`: centre and radius in points (the radius capped so a
/// huge circle stays drawable).
fn placed(l: &SavedLocation, vp: &Viewport, origin: Pos2) -> Option<(Pos2, f32)> {
    let c = LatLon::new(l.lat, l.lon)?;
    let p = vp.to_screen(c);
    let r = (l.radius * px_per_metre(vp, l.lat)).min(1e6) as f32;
    let at = pos2(origin.x + p.x as f32, origin.y + p.y as f32);
    (at.x.is_finite() && at.y.is_finite() && r.is_finite()).then_some((at, r))
}

/// The location `id` with a handle drag applied (what is drawn while dragging, and saved on release).
fn dragged(l: &SavedLocation, d: &LocationDrag, vp: &Viewport, origin: Pos2) -> SavedLocation {
    let mut l = l.clone();
    let p = vp.to_lat_lon(Point::new(f64::from(d.at.x - origin.x), f64::from(d.at.y - origin.y)));
    match d.handle {
        Handle::Centre => {
            l.lat = p.lat;
            l.lon = p.lon;
        }
        Handle::Radius => {
            let r = distance_m(l.lat, l.lon, p.lat, p.lon);
            if r.is_finite() {
                l.radius = r.clamp(lightcraft_catalog::rules::MIN_RADIUS_M, lightcraft_catalog::rules::MAX_RADIUS_M);
            }
        }
    }
    l
}

/// A press at `at` on the active location's handle (unless markers are locked): the drag it starts.
pub fn grab(app: &LightcraftApp, m: &MapUi, vp: &Viewport, origin: Pos2, at: Pos2) -> Option<LocationDrag> {
    if m.locked {
        return None;
    }
    let id = m.active_location?;
    let l = app.session.map.locations.get(id)?;
    let (c, r) = placed(l, vp, origin)?;
    let radius_handle = pos2(c.x + r, c.y);
    if at.distance(radius_handle) <= HANDLE_HIT {
        Some(LocationDrag { id, handle: Handle::Radius, at: radius_handle })
    } else if at.distance(c) <= HANDLE_HIT {
        Some(LocationDrag { id, handle: Handle::Centre, at: c })
    } else {
        None
    }
}

/// Save a handle drag that ended over the map (`map.location.update`).
pub fn drop_drag(app: &mut LightcraftApp, ctx: &egui::Context, d: &LocationDrag, vp: &Viewport, origin: Pos2) {
    let Some(l) = app.session.map.locations.get(d.id).cloned() else { return };
    let moved = dragged(&l, d, vp, origin);
    let p = match d.handle {
        Handle::Centre => json!({"id": d.id, "lat": moved.lat, "lon": moved.lon}),
        Handle::Radius => json!({"id": d.id, "radius": moved.radius}),
    };
    if let Err(e) = app.run("map.location.update", p) {
        app.toast(ctx, e);
    }
}

/// Draw every saved location in view (the active one with its handles), and record them.
pub fn draw(app: &mut LightcraftApp, painter: &Painter, canvas: Rect, vp: &Viewport, m: &MapUi) {
    let origin = canvas.min;
    let t = Tokens::get(painter.ctx());
    for l in app.session.map.locations.list() {
        let moving = m.location_drag.filter(|d| d.id == l.id).map(|d| dragged(l, &d, vp, origin));
        let Some((c, r)) = placed(moving.as_ref().unwrap_or(l), vp, origin) else { continue };
        if !canvas.expand(r).contains(c) && !canvas.intersects(Rect::from_center_size(c, vec2(2.0 * r, 2.0 * r))) {
            continue;
        }
        let active = m.active_location == Some(l.id);
        let colour = if l.private { t.map_location_private } else { t.map_location };
        painter.circle_filled(c, r.max(3.0), colour.gamma_multiply(if active { 0.16 } else { 0.08 }));
        painter.circle_stroke(c, r.max(3.0), Stroke::new(if active { 2.0 } else { 1.5 }, colour.gamma_multiply(0.85)));
        painter.text(pos2(c.x, c.y - r.max(3.0) - 4.0), Align2::CENTER_BOTTOM, &l.name, FontId::proportional(11.5), t.map_location_label);
        if active && !m.locked {
            for h in [c, pos2(c.x + r, c.y)] {
                painter.circle(h, 5.0, t.map_edge_hover, Stroke::new(1.5, colour));
            }
        }
        app.map_drawn.locations.push(DrawnLocation { id: l.id, at: c, radius_px: r, active });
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
    let any_placed = app
        .session
        .selection
        .ids
        .iter()
        .any(|id| app.session.catalog.photo(*id).is_some_and(|p| lightcraft_engine::map::from_gps(p.meta.gps).is_some()));
    let p = if any_placed {
        json!({"name": name, "fromSelection": true})
    } else {
        json!({"name": name, "lat": center.lat, "lon": center.lon, "radius": 1000.0})
    };
    match app.run("map.location.add", p) {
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
