//! Map projection and scoped business requests. No window, painting or input state.
use crate::{photos::Index, places::Points};
use lightcraft_engine::{
    Session,
    catalog::{
        PhotoId,
        rules::{EARTH_RADIUS_M, distance_m},
    },
    locations::SavedLocation,
    map::{Bounds, Viewport, fit_bounds},
};
use lightcraft_geom::{LatLon, Point};
use lightcraft_workspace_api::{PhotoRef, map as v};
use serde_json::{Value, json};
use std::sync::Arc;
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
        let n = match self.count {
            Some((s, v, n)) if s == stamp && v == current => n,
            _ => {
                let a = area(current);
                let n = points.points.iter().filter(|p| a.contains(p.pos.lat, p.pos.lon)).count();
                self.count = Some((stamp, current, n));
                n
            }
        };
        [n, points.points.len(), points.without, points.points.len() + points.without]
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
    let v = fit_bounds(&b, current.size[0], free, 48., max.min(16.));
    let target = top + free / 2.;
    let full = Viewport::new(v.center, v.zoom, current.size[0], current.size[1]);
    let center = full.to_lat_lon(Point::new(current.size[0] / 2., current.size[1] - target));
    Some(view(Viewport::new(center, v.zoom.max(1f64.min(max)), current.size[0], current.size[1])))
}
pub fn new_location(s: &Session, name: String, center: [f64; 2], folder: Option<u64>) -> Value {
    let placed = s.selection.ids.iter().any(|id| s.catalog.photo(*id).is_some_and(|p| lightcraft_engine::map::from_gps(p.meta.gps).is_some()));
    let mut p = if placed { json!({"name":name,"fromSelection":true}) } else { json!({"name":name,"lat":center[0],"lon":center[1],"radius":1000.}) };
    if let Some(f) = folder.filter(|f| s.map.locations.folder(*f).is_some()) {
        p["folder"] = json!(f);
    }
    p
}
pub fn command(s: &Session, r: &v::Request) -> Result<(&'static str, Value), String> {
    if r.library != s.library_generation() {
        return Err("The map belongs to another library".into());
    }
    let projection = match &r.operation {
        v::Operation::Place { view, .. } | v::Operation::MoveLocation { view, .. } => Some(*view),
        _ => None,
    };
    if projection.is_some_and(|v| {
        v.center.iter().chain(v.size.iter()).chain(std::iter::once(&v.zoom)).any(|n| !n.is_finite())
            || v.size.iter().any(|n| *n <= 0.)
            || !(-90. ..=90.).contains(&v.center[0])
    }) {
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
