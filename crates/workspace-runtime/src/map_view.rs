//! Map projection and scoped business requests. No window, painting or input state.
use crate::{photos::Index, places::Points};
use lightcraft_engine::{
    Session,
    catalog::{
        PhotoId,
        rules::{EARTH_RADIUS_M, distance_m, valid_gps},
    },
    locations::SavedLocation,
    map::{
        Bounds, Viewport, fit_bounds,
        mercator::{MAX_ZOOM, clamp_lat, wrap_lon},
    },
};
use lightcraft_geom::{LatLon, Point};
use lightcraft_workspace_api::{PhotoRef, map as v};
use serde_json::{Value, json};
use std::sync::Arc;

pub type Command = (&'static str, Value);
pub const NO_SEARCH_MATCH: &str = "No place or coordinates match this.";

fn zoom_bounds(max_zoom: f64) -> (f64, f64) {
    let max = if max_zoom.is_finite() { max_zoom.max(0.0) } else { 0.0 };
    (v::min_zoom(max), max)
}

pub fn viewport(view: v::View) -> Viewport {
    let center = LatLon::new(view.center[0], view.center[1]).unwrap_or(LatLon { lat: 45.57, lon: -73.2 });
    Viewport::new(center, view.zoom, view.size[0], view.size[1])
}
pub fn view(vp: Viewport) -> v::View {
    v::View { center: [vp.center.lat, vp.center.lon], zoom: vp.zoom, size: [vp.width, vp.height] }
}
pub fn navigate(current: v::View, movement: v::Navigation) -> v::View {
    let vp = viewport(current);
    view(match movement {
        v::Navigation::Pan(d) => vp.panned(d.x, d.y),
        v::Navigation::Zoom { anchor, zoom } => vp.zoomed_around(Point::new(anchor.x, anchor.y), zoom),
        v::Navigation::Offset { delta, zoom } => {
            let w = lightcraft_engine::map::mercator::to_world(vp.center, zoom);
            let center = lightcraft_engine::map::mercator::from_world(Point::new(w.x + delta.x, w.y + delta.y), zoom);
            Viewport::new(center, vp.zoom, vp.width, vp.height)
        }
    })
}
pub fn coordinate(current: v::View, at: v::Point) -> [f64; 2] {
    let p = viewport(current).to_lat_lon(Point::new(at.x, at.y));
    [p.lat, p.lon]
}
pub fn area(current: v::View) -> lightcraft_engine::catalog::rules::GpsArea {
    let vp = viewport(current);
    let (w, h) = (vp.width, vp.height);
    let n = vp.to_lat_lon(Point::new(w / 2., 0.)).lat;
    let s = vp.to_lat_lon(Point::new(w / 2., h)).lat;
    let (west, east) = if lightcraft_engine::map::mercator::world_size(vp.zoom) <= w {
        (-180., 180.)
    } else {
        (vp.to_lat_lon(Point::new(0., h / 2.)).lon, vp.to_lat_lon(Point::new(w, h / 2.)).lon)
    };
    lightcraft_engine::catalog::rules::GpsArea { south: s.min(n), north: n.max(s), west, east }
}

fn finite(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(Value::as_f64).filter(|x| x.is_finite())
}

/// Parse the `map.search` result: typed coordinates first, otherwise formatted place names.
pub fn parse_search(result: &Value) -> Result<Vec<v::SearchHit>, String> {
    if let Some(c) = result.get("coordinates")
        && let (Some(lat), Some(lon)) = (finite(c, "lat"), finite(c, "lon"))
    {
        return Ok(vec![v::SearchHit { label: format!("{lat:.5}, {lon:.5}"), lat, lon, place: false }]);
    }
    let found: Vec<v::SearchHit> = result
        .get("places")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let label = ["name", "state", "country"]
                .iter()
                .filter_map(|k| p.get(*k).and_then(Value::as_str).filter(|s| !s.is_empty()))
                .collect::<Vec<_>>()
                .join(", ");
            Some(v::SearchHit { label, lat: finite(p, "lat")?, lon: finite(p, "lon")?, place: true })
        })
        .collect();
    if found.is_empty() { Err(NO_SEARCH_MATCH.into()) } else { Ok(found) }
}

/// Execute `map.search` and return its display hits; a blank query returns no hits.
pub fn search(s: &mut Session, query: &str) -> Result<Vec<v::SearchHit>, String> {
    if query.trim().is_empty() {
        return Ok(Vec::new());
    }
    let result = s.execute("map.search", &json!({"query": query, "limit": v::search::LIMIT})).map_err(|e| e.to_string())?;
    parse_search(&result)
}

/// Centre `view` on a search hit, with latitude clamped to the map and longitude normalized.
pub fn go_to(view: &mut v::View, hit: &v::SearchHit, max_zoom: f64) {
    view.center[0] = clamp_lat(hit.lat);
    view.center[1] = wrap_lon(hit.lon);
    let (min, max) = zoom_bounds(max_zoom);
    view.zoom = hit.zoom(max).clamp(min, max);
}

/// Search and centre on the first result; a blank query returns `None`.
pub fn find(s: &mut Session, query: &str, view: &mut v::View, max_zoom: f64) -> Result<Option<v::SearchHit>, String> {
    if query.trim().is_empty() {
        return Ok(None);
    }
    let Some(hit) = search(s, query)?.into_iter().next() else {
        return Err(NO_SEARCH_MATCH.into());
    };
    go_to(view, &hit, max_zoom);
    Ok(Some(hit))
}

pub fn parse_set_view(p: &Value) -> Result<v::SetView, String> {
    let num = |k: &str| -> Result<Option<f64>, String> {
        match p.get(k) {
            None | Some(Value::Null) => Ok(None),
            Some(v) => v.as_f64().filter(|v| v.is_finite()).map(Some).ok_or_else(|| format!("map.setView: `{k}` must be a number")),
        }
    };
    let (lat, lon, zoom) = (num("lat")?, num("lon")?, num("zoom")?);
    if lat.is_some_and(|l| !(-90.0..=90.0).contains(&l)) {
        return Err("map.setView: `lat` must be −90…90".into());
    }
    if zoom.is_some_and(|z| !(0.0..=f64::from(MAX_ZOOM)).contains(&z)) {
        return Err(format!("map.setView: `zoom` must be 0…{MAX_ZOOM}"));
    }
    Ok(v::SetView { lat, lon, zoom })
}

pub fn set_view(view: &mut v::View, request: v::SetView, max_zoom: f64) -> Result<(), String> {
    if request.lat.is_some_and(|l| !l.is_finite() || !(-90.0..=90.0).contains(&l)) {
        return Err("map.setView: `lat` must be −90…90".into());
    }
    if request.lon.is_some_and(|l| !l.is_finite()) {
        return Err("map.setView: `lon` must be a number".into());
    }
    if request.zoom.is_some_and(|z| !z.is_finite() || !(0.0..=f64::from(MAX_ZOOM)).contains(&z)) {
        return Err(format!("map.setView: `zoom` must be 0…{MAX_ZOOM}"));
    }
    if let Some(lat) = request.lat {
        view.center[0] = clamp_lat(lat);
    }
    if let Some(lon) = request.lon {
        view.center[1] = wrap_lon(lon);
    }
    if let Some(zoom) = request.zoom {
        let (min, max) = zoom_bounds(max_zoom);
        view.zoom = zoom.clamp(min, max);
    }
    Ok(())
}

/// A whole-step zoom (`map.zoomIn`/`map.zoomOut`), clamped to the source's range.
pub fn zoom_step(current: f64, step: i32, max_zoom: f64) -> Result<f64, String> {
    if !matches!(step, -1 | 1) {
        return Err("Map zoom steps are -1 or 1".into());
    }
    let (min, max) = zoom_bounds(max_zoom);
    let current = if current.is_finite() { current.round() } else { min };
    Ok((current + f64::from(step)).clamp(min, max))
}

/// The view that shows the box `(a, b)` (canvas points) in the part left free between the filter
/// bar (`top`) and the toolbar.
pub fn zoom_to_box(current: v::View, a: v::Point, b: v::Point, top: f64, toolbar: f64, max_zoom: f64) -> v::View {
    let vp = viewport(current);
    let (bw, bh) = ((a.x - b.x).abs(), (a.y - b.y).abs());
    if bw < 8.0 || bh < 8.0 {
        return current;
    }
    let free = (vp.height - top - toolbar).max(1.0);
    let mid = vp.to_lat_lon(Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0));
    let (min, max) = zoom_bounds(max_zoom);
    let zoom = (vp.zoom + (vp.width / bw).min(free / bh).log2()).clamp(min, max);
    let at_mid = Viewport::new(mid, zoom, vp.width, vp.height);
    let center = at_mid.to_lat_lon(Point::new(vp.width / 2.0, vp.height - (top + free / 2.0)));
    view(Viewport::new(center, zoom, vp.width, vp.height))
}

pub fn geo_area(area: lightcraft_engine::catalog::rules::GpsArea) -> v::GeoArea {
    v::GeoArea { south: area.south, north: area.north, west: area.west, east: area.east }
}

pub fn filter_counts(points: &Points, current: v::View) -> v::FilterCounts {
    let a = area(current);
    let visible = points.points.iter().filter(|p| a.contains(p.pos.lat, p.pos.lon)).count();
    v::FilterCounts { visible, tagged: points.points.len(), untagged: points.without, all: points.points.len() + points.without }
}

pub fn filter_state(
    points: &Points,
    current: Option<v::View>,
    filter: v::Filter,
    applied: Option<lightcraft_engine::catalog::rules::GpsArea>,
) -> v::LocationFilterState {
    let started = web_time::Instant::now();
    let counts = current.map_or_else(
        || v::FilterCounts { visible: 0, tagged: points.points.len(), untagged: points.without, all: points.points.len() + points.without },
        |view| filter_counts(points, view),
    );
    let area = applied.filter(|_| filter == v::Filter::Visible).map(geo_area);
    v::LocationFilterState {
        filter,
        counts,
        center: current.map_or([0.0, 0.0], |view| view.center),
        area,
        settled: applied.is_some(),
        count_ms: started.elapsed().as_secs_f64() * 1e3,
    }
}

fn area_json(area: v::GeoArea) -> Value {
    json!({"south": area.south, "north": area.north, "west": area.west, "east": area.east})
}

pub fn filter_json(state: &v::LocationFilterState, shown: Option<usize>) -> Value {
    let mut out = json!({
        "mode": state.filter.id(),
        "visible": state.counts.visible,
        "tagged": state.counts.tagged,
        "untagged": state.counts.untagged,
        "all": state.counts.all,
        "area": state.area.map(area_json),
        "countMs": state.count_ms,
    });
    if let Some(shown) = shown {
        out["shown"] = json!(shown);
    }
    out
}
#[derive(Default)]
pub struct Cache {
    projected: Option<(u64, Arc<[lightcraft_engine::map::Cluster]>, Arc<[v::Pin]>)>,
    count: Option<(u64, v::View, usize)>,
}
impl Cache {
    pub fn pins(&mut self, s: &Session, points: &mut Points, index: &mut Index, epoch: u64, current: v::View, show: bool) -> v::Pins {
        let started = web_time::Instant::now();
        let clusters = points.project(&viewport(current), show);
        let lib = s.library_generation();
        if self.projected.as_ref().is_none_or(|(l, old, _)| *l != lib || !Arc::ptr_eq(old, &clusters)) {
            let rows = clusters
                .iter()
                .map(|c| v::Pin {
                    ids: Arc::from(c.ids.as_slice()),
                    center: v::Point { x: c.center.x, y: c.center.y },
                    position: [c.pos.lat, c.pos.lon],
                })
                .collect();
            self.projected = Some((lib, clusters.clone(), rows));
        }
        let rows = self.projected.as_ref().map(|(_, _, rows)| rows.clone()).unwrap_or_default();
        let selected = points.selected(s, index, epoch, &clusters);
        v::Pins {
            library: lib,
            rows,
            selected,
            with_gps: points.points.len(),
            without_gps: points.without,
            cluster_ms: started.elapsed().as_secs_f64() * 1e3,
        }
    }
    pub fn counts(&mut self, points: &Points, current: v::View) -> [usize; 4] {
        let stamp = points.generation();
        let visible = match self.count {
            Some((generation, view, visible)) if generation == stamp && view == current => visible,
            _ => {
                let visible = filter_counts(points, current).visible;
                self.count = Some((stamp, current, visible));
                visible
            }
        };
        [visible, points.points.len(), points.without, points.points.len() + points.without]
    }
}
pub fn card(s: &Session, photo: PhotoRef, current: v::View) -> Option<v::Card> {
    if photo.library != s.library_generation() {
        return None;
    }
    let ph = s.catalog.photo(PhotoId(photo.id))?;
    let c = lightcraft_engine::map::from_gps(ph.meta.gps)?;
    let at = viewport(current).to_screen(c);
    Some(v::Card { photo, position: v::Point { x: at.x, y: at.y }, name: ph.file_name.clone(), captured: ph.captured.clone() })
}
fn px_per_metre(vp: &Viewport, lat: f64) -> f64 {
    let world = lightcraft_engine::map::mercator::world_size(vp.zoom);
    let metres = 2. * std::f64::consts::PI * EARTH_RADIUS_M * lat.to_radians().cos().abs();
    if metres > 1. { world / metres } else { 0. }
}
fn moved(l: &SavedLocation, d: v::LocationMove, vp: &Viewport) -> SavedLocation {
    let mut l = l.clone();
    let p = vp.to_lat_lon(Point::new(d.at.x, d.at.y));
    match d.handle {
        v::Handle::Centre => {
            l.lat = p.lat;
            l.lon = p.lon
        }
        v::Handle::Radius => {
            let r = distance_m(l.lat, l.lon, p.lat, p.lon);
            if r.is_finite() {
                l.radius = r.clamp(lightcraft_engine::catalog::rules::MIN_RADIUS_M, lightcraft_engine::catalog::rules::MAX_RADIUS_M)
            }
        }
    };
    l
}
pub fn circles(s: &Session, current: v::View, active: Option<u64>, movement: Option<v::LocationMove>) -> v::Circles {
    let vp = viewport(current);
    let rows = s
        .map
        .locations
        .list()
        .iter()
        .filter_map(|l| {
            let moving = movement.filter(|d| d.id == l.id).map(|d| moved(l, d, &vp));
            let l = moving.as_ref().unwrap_or(l);
            let at = vp.to_screen(LatLon::new(l.lat, l.lon)?);
            let radius = (l.radius * px_per_metre(&vp, l.lat)).min(1e6) as f32;
            (at.x.is_finite() && at.y.is_finite() && radius.is_finite()).then(|| v::Circle {
                id: l.id,
                name: l.name.clone(),
                private: l.private,
                center: v::Point { x: at.x, y: at.y },
                radius,
                position: [l.lat, l.lon],
                radius_m: l.radius,
                active: active == Some(l.id),
            })
        })
        .collect();
    v::Circles { library: s.library_generation(), revision: s.map.locations.revision(), rows }
}
pub fn private_gate(s: &Session, center: [f64; 2], shown: &[(u64, u64, u64)]) -> Option<((u64, u64, u64), String)> {
    s.map
        .locations
        .list()
        .iter()
        .filter(|l| l.private && l.contains(Some((center[0], center[1]))))
        .map(|l| ((l.id, l.lat.to_bits(), l.lon.to_bits()), l.name.clone()))
        .find(|(key, _)| !shown.contains(key))
}
pub fn fit(points: &Points, current: v::View, top: f64, bottom: f64, max: f64) -> Option<v::View> {
    let b = Bounds::of(points.points.iter().map(|p| (p.pos.lat, p.pos.lon)))?;
    let free = (current.size[1] - top - bottom).max(1.);
    let (_, max) = zoom_bounds(max);
    let max = max.min(v::FIT_MAX_ZOOM);
    let v = fit_bounds(&b, current.size[0], free, 48., max);
    let target = top + free / 2.;
    let full = Viewport::new(v.center, v.zoom, current.size[0], current.size[1]);
    let center = full.to_lat_lon(Point::new(current.size[0] / 2., current.size[1] - target));
    Some(view(Viewport::new(center, v.zoom.max(v::min_zoom(max)), current.size[0], current.size[1])))
}
pub fn new_location(s: &Session, name: String, center: [f64; 2], folder: Option<u64>) -> Value {
    let placed = s.selection.ids.iter().any(|id| s.catalog.photo(*id).is_some_and(|p| lightcraft_engine::map::from_gps(p.meta.gps).is_some()));
    let mut p = if placed { json!({"name":name,"fromSelection":true}) } else { json!({"name":name,"lat":center[0],"lon":center[1],"radius":1000.}) };
    if let Some(f) = folder.filter(|f| s.map.locations.folder(*f).is_some()) {
        p["folder"] = json!(f);
    }
    p
}
fn valid_view(v: &v::View) -> bool {
    v.center.iter().chain(v.size.iter()).chain(std::iter::once(&v.zoom)).all(|n| n.is_finite())
        && v.size.iter().all(|n| *n > 0.0)
        && (-90.0..=90.0).contains(&v.center[0])
}

fn rect_json(rect: lightcraft_workspace_api::geometry::Rect) -> Value {
    json!({"x": rect.min_x, "y": rect.min_y, "width": rect.width(), "height": rect.height()})
}

/// Assemble the `map.state` JSON document from a presentation snapshot and the current session.
pub fn state(s: &Session, m: &v::MapSnapshot) -> Value {
    let source = s.map.effective_source();
    let pins: Vec<Value> = m
        .pins
        .iter()
        .take(500)
        .map(|p| {
            json!({
                "ids": p.ids.as_ref(),
                "count": p.ids.len(),
                "selected": p.selected,
                "x": p.at.x,
                "y": p.at.y,
                "lat": p.position[0],
                "lon": p.position[1],
            })
        })
        .collect();
    json!({
        "lat": m.view.center[0],
        "lon": m.view.center[1],
        "zoom": m.view.zoom,
        "maxZoom": source.max_zoom(),
        "source": source.id(),
        "offline": source.is_offline(),
        "attribution": s.map.attribution(),
        "shown": m.shown,
        "canvas": m.canvas.map(rect_json),
        "filmstrip": m.filmstrip,
        "pins": pins,
        "clusterCount": m.pins.len(),
        "clusterMs": m.cluster_ms,
        "withGps": m.with_gps,
        "withoutGps": m.without_gps,
        "lockMarkers": m.lock_markers,
        "showPins": m.show_pins,
        "showLocations": m.show_locations,
        "movingPin": m.moving_pin.map(|p| json!({"id": p.id, "x": p.at.x, "y": p.at.y})),
        "hovered": m.hovered.as_ref().map(|ids| ids.as_ref()),
        "drop": m.drop.map(|d| json!({"count": d.count, "x": d.at.x, "y": d.at.y, "lat": d.position[0], "lon": d.position[1]})),
        "locationFilter": filter_json(&m.location_filter, None),
        "activeLocation": m.active_location,
        "locationDrag": m.location_drag.map(|d| json!({
            "id": d.id,
            "handle": match d.handle { v::Handle::Centre => "centre", v::Handle::Radius => "radius" },
            "x": d.at.x,
            "y": d.at.y,
        })),
        "search": {
            "query": m.search.query,
            "hits": m.search.hits.iter().map(|h| json!({"label": h.label, "lat": h.lat, "lon": h.lon})).collect::<Vec<_>>(),
            "error": m.search.error,
            "pin": m.search.pin.as_ref().map(|h| json!({
                "label": h.label,
                "lat": h.lat,
                "lon": h.lon,
                "x": m.search_pin_at.map(|p| p.x),
                "y": m.search_pin_at.map(|p| p.y),
            })),
        },
        "hoverPhoto": m.hover_photo,
        "hoverCard": m.hover_card.as_ref().map(|c| json!({"ids": c.ids, "index": c.index})),
        "stripHover": m.strip_hover.map(|(id, at)| json!({"id": id, "x": at.x, "y": at.y})),
    })
}

fn check(s: &Session, library: u64) -> Result<(), String> {
    if library != s.library_generation() { Err("The map belongs to another library".into()) } else { Ok(()) }
}

/// Map a typed canvas/search/filter/pin intent to registered commands, checking its library generation.
pub fn intent(s: &Session, intent: &v::Intent) -> Result<Vec<Command>, String> {
    check(s, intent.library)?;
    let one = |command: Command| Ok(vec![command]);
    match &intent.action {
        v::IntentAction::Select { ids, add } => {
            let first = ids.first().ok_or("No map photos were selected")?;
            one(("library.select", json!({"ids": ids.as_ref(), "active": first, "mode": if *add { "add" } else { "replace" }})))
        }
        v::IntentAction::OpenDetail { photo } => {
            Ok(vec![("library.select", json!({"ids": [photo], "active": photo, "mode": "replace"})), ("view.detail", json!({}))])
        }
        v::IntentAction::Place { ids, view, at } => {
            if ids.is_empty() {
                return Err("No map photos were selected".into());
            }
            if !valid_view(view) {
                return Err("Invalid map view".into());
            }
            if !at.x.is_finite() || !at.y.is_finite() {
                return Err("Invalid map position".into());
            }
            let [lat, lon] = coordinate(*view, *at);
            one(("photo.setGps", json!({"ids": ids.as_ref(), "lat": lat, "lon": lon})))
        }
        v::IntentAction::RemoveGps { ids } => {
            if ids.is_empty() {
                return Err("No photos were selected".into());
            }
            one(("photo.removeGps", json!({"ids": ids.as_ref()})))
        }
        v::IntentAction::AddGps { ids, lat, lon } => {
            if ids.as_ref().is_some_and(|ids| ids.is_empty()) {
                return Err("No map photos were selected".into());
            }
            if !lat.is_finite() || !lon.is_finite() || !(-90.0..=90.0).contains(lat) {
                return Err("Invalid map position".into());
            }
            let mut params = json!({"lat": lat, "lon": lon});
            if let Some(ids) = ids {
                params["ids"] = json!(ids.as_ref());
            }
            one(("photo.setGps", params))
        }
        v::IntentAction::PasteCoordinates { ids } => {
            let params = match ids {
                Some(ids) if ids.is_empty() => return Err("No map photos were selected".into()),
                Some(ids) => json!({"ids": ids.as_ref()}),
                None => json!({}),
            };
            one(("map.pasteCoordinates", params))
        }
        v::IntentAction::CopyCoordinates { photo } => one(("map.copyCoordinates", json!({"id": photo}))),
        v::IntentAction::CreateAlbum { ids } => one(("dialog.newAlbum", json!({"includeSelected": true, "ids": ids.as_ref()}))),
        v::IntentAction::FitPhotos => one(("map.fit", json!({}))),
        v::IntentAction::SetView(request) => {
            let mut view = v::View { center: [0.0, 0.0], zoom: 1.0, size: [1.0, 1.0] };
            set_view(&mut view, *request, f64::from(MAX_ZOOM))?;
            let mut params = serde_json::Map::new();
            if let Some(lat) = request.lat {
                params.insert("lat".into(), json!(lat));
            }
            if let Some(lon) = request.lon {
                params.insert("lon".into(), json!(lon));
            }
            if let Some(zoom) = request.zoom {
                params.insert("zoom".into(), json!(zoom));
            }
            one(("map.setView", Value::Object(params)))
        }
        v::IntentAction::ZoomStep(step) => match step {
            1 => one(("map.zoomIn", json!({}))),
            -1 => one(("map.zoomOut", json!({}))),
            _ => Err("Map zoom steps are -1 or 1".into()),
        },
        v::IntentAction::LocationFilter(mode) => one(("map.locationFilter", json!({"mode": mode.id()}))),
        v::IntentAction::LockMarkers(on) => one(("map.lockMarkers", on.map_or_else(|| json!({}), |on| json!({"on": on})))),
        v::IntentAction::ShowPins(on) => one(("map.showPins", on.map_or_else(|| json!({}), |on| json!({"on": on})))),
        v::IntentAction::Find(query) => one(("map.find", json!({"query": query}))),
        v::IntentAction::OpenSettings => one(("app.settings", json!({"tab": "map"}))),
        v::IntentAction::DownloadPlaceNames => one(("metadata.downloadPlaceNames", json!({}))),
        v::IntentAction::GoTo { hit, max_zoom } => {
            if !hit.lat.is_finite() || !hit.lon.is_finite() || !(-90.0..=90.0).contains(&hit.lat) || !max_zoom.is_finite() || *max_zoom < 0.0 {
                return Err("Invalid map position".into());
            }
            let (min, max) = zoom_bounds(*max_zoom);
            let zoom = hit.zoom(max).clamp(min, max);
            one(("map.setView", json!({"lat": clamp_lat(hit.lat), "lon": wrap_lon(hit.lon), "zoom": zoom})))
        }
    }
}

fn has_gps(s: &Session, id: PhotoId) -> bool {
    s.catalog.photo(id).is_some_and(|p| valid_gps(p.meta.gps).is_some())
}

/// With Lock Markers on, the selected photos that have no position yet; `None` when markers aren't locked.
pub fn gps_targets(s: &Session, locked: bool) -> Option<Vec<u64>> {
    locked.then(|| s.selected().iter().filter(|id| !has_gps(s, **id)).map(|id| id.0).collect())
}

fn placed_count(s: &Session) -> usize {
    s.selected().iter().filter(|id| has_gps(s, **id)).count()
}

pub const EVERY_SELECTED_PLACED: &str = "Every selected photo already has a position, and Lock Markers leaves those alone";

#[derive(Clone, Debug, PartialEq)]
pub struct PinMenuEffect {
    pub commands: Vec<Command>,
    pub left_alone: usize,
}

/// Map a pin/map context-menu choice to registered commands, applying Lock Markers to the selection.
pub fn pin_menu(s: &Session, library: u64, action: &v::PinMenuAction, locked: bool) -> Result<PinMenuEffect, String> {
    check(s, library)?;
    let effect = |command: Command, left_alone| PinMenuEffect { commands: vec![command], left_alone };
    match action {
        v::PinMenuAction::AddGps { lat, lon } => {
            if !lat.is_finite() || !lon.is_finite() || !(-90.0..=90.0).contains(lat) {
                return Err("Invalid map position".into());
            }
            if locked {
                let placeable = gps_targets(s, true).unwrap_or_default();
                if placeable.is_empty() {
                    return Err(EVERY_SELECTED_PLACED.into());
                }
                let left = placed_count(s);
                Ok(effect(("photo.setGps", json!({"ids": placeable, "lat": lat, "lon": lon})), left))
            } else {
                Ok(effect(("photo.setGps", json!({"lat": lat, "lon": lon})), 0))
            }
        }
        v::PinMenuAction::PasteCoordinates => {
            if locked {
                let placeable = gps_targets(s, true).unwrap_or_default();
                if placeable.is_empty() {
                    return Err(EVERY_SELECTED_PLACED.into());
                }
                let left = placed_count(s);
                Ok(effect(("map.pasteCoordinates", json!({"ids": placeable})), left))
            } else {
                Ok(effect(("map.pasteCoordinates", json!({})), 0))
            }
        }
        v::PinMenuAction::CopyCoordinates { photo } => Ok(effect(("map.copyCoordinates", json!({"id": photo})), 0)),
        v::PinMenuAction::CreateAlbum { ids } => Ok(effect(("dialog.newAlbum", json!({"includeSelected": true, "ids": ids.as_ref()})), 0)),
        v::PinMenuAction::RemoveGps { ids } => {
            if ids.is_empty() {
                return Err("No photos were selected".into());
            }
            Ok(effect(("photo.removeGps", json!({"ids": ids.as_ref()})), 0))
        }
    }
}

pub fn command(s: &Session, r: &v::Request) -> Result<(&'static str, Value), String> {
    if r.library != s.library_generation() {
        return Err("The map belongs to another library".into());
    }
    let projection = match &r.operation {
        v::Operation::Place { view, .. } | v::Operation::MoveLocation { view, .. } => Some(*view),
        _ => None,
    };
    if projection.is_some_and(|v| !valid_view(&v)) {
        return Err("Invalid map view".into());
    }
    match &r.operation {
        v::Operation::Select { ids: photos, add } => {
            let first = photos.first().ok_or("No map photos were selected")?;
            Ok(("library.select", json!({"ids":photos.as_ref(),"active":first,"mode":if *add{"add"}else{"replace"}})))
        }
        v::Operation::Place { ids: photos, view, at } => {
            if !at.x.is_finite() || !at.y.is_finite() {
                return Err("Invalid map position".into());
            }
            let [lat, lon] = coordinate(*view, *at);
            Ok(("photo.setGps", json!({"ids":photos.as_ref(),"lat":lat,"lon":lon})))
        }
        v::Operation::MoveLocation { revision, movement, view } => {
            if *revision != s.map.locations.revision() {
                return Err("The saved location changed".into());
            }
            let l = s.map.locations.get(movement.id).ok_or("The saved location is no longer available")?;
            if !movement.at.x.is_finite() || !movement.at.y.is_finite() {
                return Err("Invalid map position".into());
            }
            let m = moved(l, *movement, &viewport(*view));
            Ok((
                "map.location.update",
                match movement.handle {
                    v::Handle::Centre => json!({"id":m.id,"lat":m.lat,"lon":m.lon}),
                    v::Handle::Radius => json!({"id":m.id,"radius":m.radius}),
                },
            ))
        }
        v::Operation::NewLocation { name, center, folder } => Ok(("map.location.add", new_location(s, name.clone(), *center, *folder))),
    }
}
