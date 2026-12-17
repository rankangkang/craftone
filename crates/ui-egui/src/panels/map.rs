//! Map module view: interactive slippy map canvas, photo pins and clusters, geotagging, loupe
//! popover and saved locations. Tiles come from the engine's tile service (OpenStreetMap by
//! default, under its tile usage policy) and are drawn by [`tiles`].
//!
//! - **Pins**: the photos of the current list (source, filter and sort, as the grid) with a valid
//!   position, projected once per change of the list ([`Points`]), grouped every frame into
//!   world-anchored cells of about 60 px ([`lightcraft_engine::map::cluster`]): panning never
//!   regroups them and zooming in only splits them. A click selects a pin's photos (⌘ adds), a
//!   double-click opens a single photo in Detail or zooms in on a cluster, hovering shows the first
//!   photo's thumbnail; "N photos without GPS" counts the rest.
//! - **Location filter** (the bar over the map, as Lightroom Classic's): Visible on Map, Tagged,
//!   Untagged or None, each with its count (`map.locationFilter`). It narrows the photos in view
//!   through [`lightcraft_engine::Session::narrow`] (the Has GPS / GPS Area rules `library.filter`
//!   and smart albums take), so the filmstrip, selection and keys follow it while the library's own
//!   filter stays as it is; leaving the Map view drops it ([`sync_location_filter`]). Visible on
//!   Map follows the view once it rests for [`AREA_SETTLE_S`] (commands apply at once). Pins come
//!   from the photos before it (none for Untagged). Ported from PR #819 (Jason Baldwin).
//! - **Moving**: drag to pan, wheel to zoom around the pointer, double-click to zoom in; Fit to
//!   Photos (also the first time the map is shown). Commands: `view.map`, `map.fit`, `map.setView`,
//!   `map.zoomIn`, `map.zoomOut`, `map.state`.
//! - **Geotagging**: photos dragged from the filmstrip and dropped on the map get the drop point's
//!   position; a drag that starts on a single photo's pin moves it (a cluster's drag pans, as in
//!   Lightroom Classic) unless Lock Markers is on (`map.lockMarkers`, ⌘K / Ctrl+K, saved in
//!   `ui.json`); a pin's right-click menu removes its photos' position. Each is one undo step
//!   (`photo.setGps`, `photo.removeGps`). Pin moves, the pin menu and the lock are ported from PR
//!   #810, the clustering from PR #797 (Jason Baldwin).

pub mod locations;
pub mod search;
pub mod tiles;
pub mod tracks;

use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use lightcraft_catalog::PhotoId;
use lightcraft_catalog::rules::GpsArea;
use lightcraft_engine::map::{LocationFilter, Viewport};
use lightcraft_geom::{LatLon, Point};
use lightcraft_workspace_api::map as v;
use lightcraft_workspace_runtime::map_view as runtime;
use lightcraft_workspace_ui::map_view as view;
use serde_json::{Value, json};

use crate::LightcraftApp;
use crate::icons::Icon;
use crate::state::ViewMode;
use crate::theme::Tokens;

pub use lightcraft_workspace_ui::map::TOOLBAR_ITEMS;
pub(crate) use lightcraft_workspace_ui::map_view::{FILTER_BAR_H, TOOLBAR_H, legend_box};

/// The deepest zoom Fit to Photos goes (a single photo isn't shown at street level).
pub(super) const FIT_MAX_ZOOM: f64 = 16.0;

/// The lowest zoom the map shows.
const MIN_ZOOM: f64 = 1.0;

/// The lowest zoom for a source whose deepest is `max_zoom`: [`MIN_ZOOM`], or less for a custom
/// source with no tiles past zoom 0 (`clamp` panics when its minimum is above its maximum).
fn min_zoom(max_zoom: f64) -> f64 {
    MIN_ZOOM.min(max_zoom)
}

/// How long the view must rest before Visible on Map narrows the filmstrip to it (seconds).
pub const AREA_SETTLE_S: f64 = 0.25;

/// The photos of the current list (before the location filter) that have a valid position,
/// projected once per change of the list (its generation from
/// [`lightcraft_engine::Session::visible_base_shared`]).
pub use lightcraft_workspace_runtime::places::Points;
fn refresh_points(app: &mut LightcraftApp) {
    app.map_points.refresh(&mut app.session);
}

/// The area the map shows now (`None` before it was first drawn): the whole world's width when the
/// view is wider than the world; west > east when it crosses ±180°.
fn view_area(m: &crate::state::MapUi) -> Option<GpsArea> {
    current_view(m).map(runtime::area)
}

/// Narrow the photos in view by the location filter while the Map view is shown, and drop it once
/// it isn't: the library's own filter is never touched, so leaving the view brings back exactly
/// what the grid showed. Called every frame and after the map's commands.
/// A hover card left open (held, or kept) doesn't outlast the view either.
pub fn sync_location_filter(app: &mut LightcraftApp) {
    if app.ui.view != ViewMode::Map {
        app.ui.map.hover_card = None;
    }
    let filter = if app.ui.view == ViewMode::Map { app.ui.map.filter } else { LocationFilter::None };
    lightcraft_workspace_runtime::places::narrow(&mut app.session, filter, app.ui.map.applied_area);
}

/// The filter bar's counts: `{mode, visible, tagged, untagged, all, area, countMs}` (`area`: what
/// Visible on Map narrows to, null for the other modes; `visible`: photos with a position inside
/// the view now).
fn location_state(app: &LightcraftApp) -> Value {
    let m = &app.ui.map;
    let started = web_time::Instant::now();
    let visible = view_area(m).map_or(0, |a| app.map_points.points.iter().filter(|p| a.contains(p.pos.lat, p.pos.lon)).count());
    let count_ms = started.elapsed().as_secs_f64() * 1e3;
    let (tagged, untagged) = (app.map_points.points.len(), app.map_points.without);
    let area = m.applied_area.filter(|_| m.filter == LocationFilter::VisibleOnMap);
    json!({
        "mode": m.filter.id(),
        "visible": visible,
        "tagged": tagged,
        "untagged": untagged,
        "all": tagged + untagged,
        "area": area.map(GpsArea::to_value),
        "countMs": count_ms,
    })
}

/// Choose the location filter `mode` on `m`: Visible on Map starts from the view as it is now.
fn choose_location(m: &mut crate::state::MapUi, mode: LocationFilter) {
    m.filter = mode;
    m.applied_area = if mode == LocationFilter::VisibleOnMap { view_area(m) } else { None };
    m.seen_area = None;
}

/// The pins on the map: none with the Untagged filter (the filmstrip holds the photos without a
/// position) or with Hide Pins. Drawing and the drag that moves a pin both use this, so a pin that
/// isn't drawn can't be clicked, hovered or dragged.
fn show_points(m: &crate::state::MapUi) -> bool {
    m.filter != LocationFilter::Untagged && m.show_pins
}

/// The location filter's choices as the menus list them: (mode, label).
pub struct LocationFilterChoice;

impl LocationFilterChoice {
    pub const ALL: [(LocationFilter, &'static str); 4] = [
        (LocationFilter::VisibleOnMap, "Visible On Map"),
        (LocationFilter::Tagged, "Tagged"),
        (LocationFilter::Untagged, "Untagged"),
        (LocationFilter::None, "None"),
    ];
}

/// The hover card shown over a pin: its photos, the one shown, where its pin is, and the area that
/// keeps it open (the card and the gap down to the pin), so the pointer can reach its buttons.
#[derive(Clone, Debug, PartialEq)]
pub struct HoverCard {
    pub ids: Vec<u64>,
    pub index: usize,
    pub at: Pos2,
    pub keep: Rect,
    /// Opened by `map.hoverCard`: stays open without the pointer, until closed or another pin is hovered
    /// (hidden, not closed, while photos are carried or a pin is moved).
    pub held: bool,
}

/// A single photo's pin being dragged to a new place.
pub use lightcraft_workspace_ui::map_view::PinDrag;

/// What the Map view drew in its last frame (`map.state`; tests and agents read it).
#[derive(Clone, Debug, Default)]
pub struct MapDrawn {
    /// The map canvas (screen points), `None` when the Map view wasn't drawn.
    pub canvas: Option<Rect>,
    /// Whether the filmstrip was drawn under the map.
    pub filmstrip: bool,
    /// Each pin or cluster: its photos, how many of them are selected, and where it is.
    pub pins: Vec<DrawnPin>,
    clusters: std::sync::Arc<[v::Pin]>,
    /// Photos carried over the map: how many, the pointer, and where they would land.
    pub drop: Option<(usize, Pos2, LatLon)>,
    /// A pin being moved: its photo and where it is drawn.
    pub moving: Option<(u64, Pos2)>,
    /// The photos of the pin under the pointer (its thumbnail is shown).
    pub hovered: Option<usize>,
    /// The photo the hover card shows (a cluster's card steps through its photos).
    pub hover_photo: Option<u64>,
    /// The photo hovered in the filmstrip whose pin is highlighted, and where that pin is.
    pub strip_hover: Option<(u64, Pos2)>,
    /// Where the search pin was drawn (in view).
    pub search_pin: Option<Pos2>,
    /// Photos with and without a position in the current list.
    pub with_gps: usize,
    pub without_gps: usize,
    /// Time the clustering took this frame (ms).
    pub cluster_ms: f64,
    /// The saved locations drawn (circles in view).
    pub locations: Vec<locations::DrawnLocation>,
}

/// A pin or cluster as drawn: its photos, how many of them are selected, its screen point and
/// position.
#[derive(Clone, Debug)]
pub struct DrawnPin {
    cluster: usize,
    pub ids: Vec<u64>,
    pub selected: usize,
    pub at: Pos2,
    pub pos: LatLon,
}

/// `map.state`: the view, the pins drawn last frame (each with `selected`, how many of its photos
/// are selected), a drop or a pin move in progress, and the counts.
pub fn state(app: &LightcraftApp) -> Value {
    let d = &app.map_drawn;
    let source = app.session.map.effective_source();
    let pins: Vec<Value> = d
        .pins
        .iter()
        .take(500)
        .filter_map(|p| {
            d.clusters.get(p.cluster).map(
                |c| json!({"ids": c.ids.as_ref(), "count": c.ids.len(), "selected": p.selected, "x": p.at.x, "y": p.at.y, "lat": p.pos.lat, "lon": p.pos.lon}),
            )
        })
        .collect();
    let mut out = json!({
        "lat": app.ui.map.center_lat,
        "lon": app.ui.map.center_lon,
        "zoom": app.ui.map.zoom,
        "maxZoom": source.max_zoom(),
        "source": source.id(),
        "offline": source.is_offline(),
        "attribution": app.session.map.attribution(),
        "shown": app.ui.view == ViewMode::Map && d.canvas.is_some(),
        "canvas": d.canvas.map(|r| json!({"x": r.left(), "y": r.top(), "width": r.width(), "height": r.height()})),
        "filmstrip": d.filmstrip,
        "pins": pins,
        "clusterCount": d.pins.len(),
        "clusterMs": d.cluster_ms,
        "withGps": d.with_gps,
        "withoutGps": d.without_gps,
        "lockMarkers": app.ui.map.locked,
        "showPins": app.ui.map.show_pins,
        "showLocations": app.ui.map.navigator_open,
        "movingPin": d.moving.map(|(id, at)| json!({"id": id, "x": at.x, "y": at.y})),
        "hovered": d.hovered.and_then(|i|d.clusters.get(i)).map(|c|c.ids.as_ref()),
        "drop": d.drop.map(|(n, at, to)| json!({"count": n, "x": at.x, "y": at.y, "lat": to.lat, "lon": to.lon})),
        "locationFilter": location_state(app),
        "locations": locations::state(app),
        "activeLocation": app.ui.map.active_location,
        "locationDrag": app.ui.map.location_drag.map(|d| json!({"id": d.id, "handle": format!("{:?}", d.handle).to_lowercase(), "x": d.at.x, "y": d.at.y})),
        // the Info panel's map, when it was drawn in the last frame
        "miniMap": app.mini_map.as_ref().map(|m| json!({
            "photo": m.photo,
            "lat": m.center.lat,
            "lon": m.center.lon,
            "zoom": m.zoom,
            "rect": {"x": m.rect.left(), "y": m.rect.top(), "width": m.rect.width(), "height": m.rect.height()},
            "pin": {"x": m.pin.x, "y": m.pin.y},
            "tiles": {"drawn": m.tiles.tiles, "fromParent": m.tiles.from_parent, "missing": m.tiles.missing, "offline": m.tiles.offline},
        })),
    });
    out["stripHover"] = json!(d.strip_hover.map(|(id, at)| json!({"id": id, "x": at.x, "y": at.y})));
    out["search"] = json!({
        "query": app.ui.map.search,
        "hits": app.ui.map.search_hits.iter().map(|h| json!({"label": h.label, "lat": h.lat, "lon": h.lon})).collect::<Vec<_>>(),
        "error": app.ui.map.search_error,
        "pin": app.ui.map.search_pin.as_ref().map(|h| json!({
            "label": h.label, "lat": h.lat, "lon": h.lon,
            "x": d.search_pin.map(|p| p.x), "y": d.search_pin.map(|p| p.y),
        })),
    });
    out["hoverPhoto"] = json!(d.hover_photo);
    out["hoverCard"] = json!(app.ui.map.hover_card.as_ref().map(|c| json!({"ids": c.ids, "index": c.index})));
    tracks::state(app, &mut out);
    out
}

/// The map's UI commands (`map.fit`, `map.setView`, `map.zoomIn`, `map.zoomOut`,
/// `map.lockMarkers`); `None` when `id` is none of them.
pub fn command(app: &mut LightcraftApp, id: &str, p: &Value) -> Option<Result<Value, String>> {
    let max_zoom = f64::from(app.session.map.effective_source().max_zoom());
    let r = match id {
        "map.fit" => {
            fit(app);
            apply_view_area(app);
            Ok(state(app))
        }
        "map.setView" => set_view(app, p, max_zoom).map(|()| {
            apply_view_area(app);
            state(app)
        }),
        // {query}: the first place (or the coordinates) found, centred and pinned; blank clears the pin
        "map.find" => {
            let Some(query) = p.get("query").and_then(Value::as_str).map(str::to_string) else {
                return Some(Err("map.find: `query` is the text to look for (\"\" removes the search pin)".into()));
            };
            match search::hits(app, &query) {
                Err(e) => Err(e),
                Ok(hits) if query.trim().is_empty() => {
                    app.ui.map.search_pin = None;
                    app.ui.map.search_hits = hits;
                    app.ui.map.search.clear();
                    app.ui.map.search_error = None;
                    Ok(state(app))
                }
                Ok(hits) => match hits.into_iter().next() {
                    None => Err(format!("map.find: nothing found for \"{query}\"")),
                    Some(hit) => {
                        app.ui.map.search = query;
                        search::go_to(&mut app.ui.map, hit, max_zoom);
                        // drawn from the next frame: no screen point yet
                        app.map_drawn.search_pin = None;
                        apply_view_area(app);
                        Ok(state(app))
                    }
                },
            }
        }
        "map.zoomIn" | "map.zoomOut" => {
            let step = if id == "map.zoomIn" { 1.0 } else { -1.0 };
            let m = &mut app.ui.map;
            m.zoom = (m.zoom.round() + step).clamp(min_zoom(max_zoom), max_zoom);
            m.fitted = true;
            apply_view_area(app);
            Ok(state(app))
        }
        // the n-th style of the Map Style list (⌘1… in the Map view); past the list's end: refused
        style if style.starts_with("map.style") => {
            let n: usize = style.trim_start_matches("map.style").parse().unwrap_or(0);
            match n.checked_sub(1).and_then(|i| app.session.map.offered().into_iter().nth(i)) {
                Some(source) => {
                    let id = source.id().to_string();
                    app.run("map.tileSource", json!({"id": id}))
                }
                None => Err(format!("{style}: the Map Style list has no style {n}")),
            }
        }
        "map.trackLog" | "map.loadTrackLog" | "map.trackLog.fit" | "map.trackLog.setOffset" | "map.trackLog.autoTag" => {
            return tracks::command(app, id, p);
        }
        // {mode?: visible|tagged|untagged|none}: without it, reports
        "map.locationFilter" => {
            match p.get("mode") {
                None | Some(Value::Null) => {}
                Some(v) => match v.as_str().and_then(LocationFilter::parse) {
                    Some(mode) => choose_location(&mut app.ui.map, mode),
                    None => return Some(Err("map.locationFilter: mode is visible, tagged, untagged or none".into())),
                },
            }
            refresh_points(app);
            sync_location_filter(app);
            let mut s = location_state(app);
            s["shown"] = json!(app.session.visible().len());
            Ok(s)
        }
        // a saved location: centre the map on it (and make it the active one) / select its photos in
        // view / a new one at the map's centre or around the selected photos
        "map.location.show" | "map.location.select" => {
            let Some(loc) = p.get("id").and_then(Value::as_u64).filter(|l| app.session.map.locations.get(*l).is_some()) else {
                return Some(Err(format!("{id}: `id` is a saved location's id (map.locations)")));
            };
            if id == "map.location.show" {
                return Some(show_location(app, loc).map(|()| state(app)));
            }
            let ids = match app.session.execute("map.location.photos", &json!({"id": loc, "inView": true})) {
                Ok(r) => r["ids"].clone(),
                Err(e) => return Some(Err(e.to_string())),
            };
            app.run("library.select", json!({"ids": ids}))
        }
        "map.location.new" => {
            let name = p.get("name").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| {
                let n = app.session.map.locations.len() + 1;
                crate::i18n::tr_format!("Location {n}", n = n)
            });
            let placed = app
                .session
                .selection
                .ids
                .iter()
                .any(|id| app.session.catalog.photo(*id).is_some_and(|ph| lightcraft_engine::map::from_gps(ph.meta.gps).is_some()));
            let m = &app.ui.map;
            let mut q = if placed {
                json!({"name": name, "fromSelection": true})
            } else {
                json!({"name": name, "lat": m.center_lat, "lon": m.center_lon, "radius": 1000.0})
            };
            // into the folder picked in the list, as the list's + does
            let folder = m.active_folder.filter(|f| app.session.map.locations.folder(*f).is_some());
            if let Some(f) = folder {
                q["folder"] = json!(f);
            }
            let made = app.run("map.location.add", q);
            if let Ok(v) = &made {
                app.ui.map.active_location = v["id"].as_u64();
                let folder = v["folder"].as_u64();
                if let Err(e) = locations::reveal(app, folder) {
                    return Some(Err(e));
                }
            }
            made
        }
        // {on?}: without it, toggles (H in the Map view, the toolbar's Hide Pins)
        "map.showPins" => {
            let on = match p.get("on") {
                None | Some(Value::Null) => !app.ui.map.show_pins,
                Some(v) => match v.as_bool() {
                    Some(b) => b,
                    None => return Some(Err("map.showPins: `on` is true or false".into())),
                },
            };
            app.ui.map.show_pins = on;
            Ok(json!({"on": on}))
        }
        // {on?}: the navigator panel, which holds the saved locations list (O in the Map view)
        "map.showLocations" => {
            let on = match p.get("on") {
                None | Some(Value::Null) => !app.ui.map.navigator_open,
                Some(v) => match v.as_bool() {
                    Some(b) => b,
                    None => return Some(Err("map.showLocations: `on` is true or false".into())),
                },
            };
            app.ui.map.navigator_open = on;
            Ok(json!({"on": on}))
        }
        // {on?}: the Albums section under the saved locations (opens and closes it without `on`)
        // {photo?, step?, close?}: open the hover card on the pin holding `photo` (it stays open
        // without the pointer), step through the open card's photos, or close it
        "map.hoverCard" => {
            // every parameter is checked before anything changes (null is the same as absent)
            let close = match p.get("close") {
                None | Some(Value::Null) => false,
                Some(v) => match v.as_bool() {
                    Some(b) => b,
                    None => return Some(Err("map.hoverCard: `close` is true or false".into())),
                },
            };
            let photo = match p.get("photo") {
                None | Some(Value::Null) => None,
                Some(v) => match v.as_u64() {
                    Some(photo) => Some(photo),
                    None => return Some(Err("map.hoverCard: `photo` is a photo id".into())),
                },
            };
            let step = match p.get("step") {
                None | Some(Value::Null) => None,
                Some(v) => match v.as_i64() {
                    Some(step) => Some(step),
                    None => return Some(Err("map.hoverCard: `step` is a whole number".into())),
                },
            };
            if close {
                app.ui.map.hover_card = None;
                return Some(Ok(state(app)));
            }
            let pin = match photo {
                Some(photo) => match app.map_drawn.pins.iter().find(|pin| pin.ids.contains(&photo)) {
                    Some(pin) => Some((photo, pin.ids.clone(), pin.at)),
                    None => return Some(Err(format!("map.hoverCard: photo {photo} has no pin on the map"))),
                },
                None => None,
            };
            if step.is_some() && pin.is_none() && !app.ui.map.hover_card.as_ref().is_some_and(|c| !c.ids.is_empty()) {
                return Some(Err("map.hoverCard: no hover card is open (give `photo`)".into()));
            }
            if let Some((photo, ids, at)) = pin {
                let index = ids.iter().position(|id| *id == photo).unwrap_or(0);
                app.ui.map.hover_card = Some(HoverCard { ids, index, at, keep: Rect::NOTHING, held: true });
            }
            if let Some(step) = step {
                let Some(card) = app.ui.map.hover_card.as_mut().filter(|c| !c.ids.is_empty()) else {
                    return Some(Err("map.hoverCard: no hover card is open (give `photo`)".into()));
                };
                // the step reduced first, so any whole number wraps without overflowing
                let n = card.ids.len();
                let ahead = usize::try_from(step.rem_euclid(i64::try_from(n).unwrap_or(1))).unwrap_or(0);
                card.index = (card.index % n + ahead) % n;
            }
            Ok(state(app))
        }
        "map.showAlbums" => {
            let on = match p.get("on") {
                None | Some(Value::Null) => !app.ui.map.albums_open,
                Some(v) => match v.as_bool() {
                    Some(b) => b,
                    None => return Some(Err("map.showAlbums: `on` is true or false".into())),
                },
            };
            app.ui.map.albums_open = on;
            Ok(json!({"on": on}))
        }
        // {item, on?}: show / hide a toolbar item (toggles without `on`)
        "map.toolbar" => {
            let Some(item) = p.get("item").and_then(Value::as_str).filter(|i| TOOLBAR_ITEMS.iter().any(|(k, _)| k == i)) else {
                let keys: Vec<&str> = TOOLBAR_ITEMS.iter().map(|(k, _)| *k).collect();
                return Some(Err(format!("map.toolbar: `item` is one of {}", keys.join(", "))));
            };
            let on = match p.get("on") {
                None | Some(Value::Null) => app.ui.map.toolbar_hidden.iter().any(|h| h == item),
                Some(v) => match v.as_bool() {
                    Some(b) => b,
                    None => return Some(Err("map.toolbar: `on` is true or false".into())),
                },
            };
            set_toolbar_item(&mut app.ui.map, item, on);
            Ok(json!({"item": item, "on": on, "hidden": app.ui.map.toolbar_hidden}))
        }
        // Settings ▸ Map (tile source, cache, the ArcGIS key)
        "map.settings" => app.run("app.settings", json!({"tab": "map"})),
        // {on?}: without it, toggles (Cmd/Ctrl+K in the Map view, the toolbar's Lock Markers)
        "map.lockMarkers" | "map.toggleLock" | "map.lock" => {
            let on = match p.get("on") {
                None | Some(Value::Null) => !app.ui.map.locked,
                Some(v) => match v.as_bool() {
                    Some(b) => b,
                    None => return Some(Err(format!("{id}: `on` is true or false"))),
                },
            };
            app.ui.map.locked = on;
            Ok(json!({"on": on, "locked": on}))
        }
        _ => return None,
    };
    Some(r)
}

/// Centre the map on saved location `id`, zoomed to show it, and make it the active one.
fn show_location(app: &mut LightcraftApp, id: u64) -> Result<(), String> {
    let l = app.session.map.locations.get(id).cloned().ok_or_else(|| format!("no saved location {id}"))?;
    let m = &mut app.ui.map;
    m.center_lat = l.lat.clamp(-lightcraft_engine::map::MAX_LATITUDE, lightcraft_engine::map::MAX_LATITUDE);
    m.center_lon = l.lon;
    m.zoom = locations::zoom_for(l.radius);
    m.fitted = true;
    m.active_location = Some(id);
    apply_view_area(app);
    Ok(())
}

/// Visible on Map follows a view a command set at once (no wait for it to rest).
pub(super) fn apply_view_area(app: &mut LightcraftApp) {
    if app.ui.map.filter == LocationFilter::VisibleOnMap
        && let Some(a) = view_area(&app.ui.map)
    {
        app.ui.map.applied_area = Some(a);
        app.ui.map.seen_area = None;
        sync_location_filter(app);
    }
}

/// `map.setView {lat?, lon?, zoom?}`: what is given must be a finite number (lat −90…90, shown
/// within the map's ±85.05°; lon wrapped; zoom 0…24, shown within the map style's own range, so
/// `zoom: 22` on OpenStreetMap shows zoom 19), else nothing changes.
fn set_view(app: &mut LightcraftApp, p: &Value, max_zoom: f64) -> Result<(), String> {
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
    if zoom.is_some_and(|z| !(0.0..=f64::from(lightcraft_engine::map::mercator::MAX_ZOOM)).contains(&z)) {
        return Err(format!("map.setView: `zoom` must be 0…{}", lightcraft_engine::map::mercator::MAX_ZOOM));
    }
    let m = &mut app.ui.map;
    if let Some(l) = lat {
        m.center_lat = l.clamp(-lightcraft_engine::map::MAX_LATITUDE, lightcraft_engine::map::MAX_LATITUDE);
    }
    if let Some(l) = lon {
        m.center_lon = lightcraft_engine::map::mercator::wrap_lon(l);
    }
    if let Some(z) = zoom {
        m.zoom = z.clamp(min_zoom(max_zoom), max_zoom);
    }
    m.fitted = true;
    Ok(())
}

/// Fit to Photos: the view that shows every pin of the current list (the canvas last drawn, or a
/// typical one before the map was shown). No photo with a position: the view stays.
fn fit(app: &mut LightcraftApp) {
    refresh_points(app);
    let m = &mut app.ui.map;
    m.fitted = true;
    let current = current_view(m).unwrap_or(v::View { center: [m.center_lat, m.center_lon], zoom: m.zoom, size: [1000., 700.] });
    if let Some(next) = runtime::fit(
        &app.map_points,
        current,
        if m.show_filter_bar { f64::from(lightcraft_workspace_ui::map::heights(current.size[0] as f32)[0]) } else { 0. },
        f64::from(lightcraft_workspace_ui::map::heights(current.size[0] as f32)[1]),
        f64::from(app.session.map.effective_source().max_zoom()),
    ) {
        m.center_lat = next.center[0];
        m.center_lon = next.center[1];
        m.zoom = next.zoom
    }
}

/// Draw the Map view: the map, and the shared filmstrip under it when it is on (View ▸
/// Filmstrip, `/`), as in Detail. Photos dragged from the filmstrip onto the map get
/// the drop point's position (`photo.setGps`, one undo step).
pub fn show(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let t = Tokens::get(ui.ctx());
    let full = ui.available_rect_before_wrap();
    app.map_drawn = MapDrawn::default();
    let Some(layout) = view::layout(full, app.ui.filmstrip, app.ui.fullscreen, t.film_h, app.ui.map.navigator_open) else { return };
    let rect = layout.rect;
    // a hover the Detail view's strip left, or one from a strip that isn't drawn here, doesn't pulse a pin
    app.film_hover = None;
    if let Some(film) = layout.film {
        crate::panels::detail::filmstrip(app, ui, film);
    }
    app.map_drawn.filmstrip = layout.film.is_some();
    let max_zoom = f64::from(app.session.map.effective_source().max_zoom());
    let shows_navigator = layout.navigator;
    let canvas_rect = layout.canvas;
    app.ui.map.last_canvas = Some(canvas_rect);
    refresh_points(app);
    // the first time the map is shown (this session) it fits the photos
    if !app.ui.map.fitted {
        fit(app);
    }

    let menu_for = std::mem::take(&mut app.ui.map.menu_for);
    let mut map_ui = app.ui.map.clone();
    map_ui.menu_for = menu_for;
    let mut center = LatLon::new(map_ui.center_lat, map_ui.center_lon).unwrap_or(LatLon { lat: 45.57, lon: -73.2 });
    let mut zoom = if map_ui.zoom.is_finite() { map_ui.zoom.clamp(min_zoom(max_zoom), max_zoom) } else { min_zoom(max_zoom) };
    let carrying = app.ui.dragging_photos.is_some();
    let blocked = (!carrying && map_ui.pin_drag.is_none()).then(|| open_card_rect(&map_ui)).flatten();

    // 1. Background Map Canvas & Interaction
    let canvas = view::canvas(ui, canvas_rect, map_ui.show_filter_bar);
    let canvas_response = &canvas.response;
    let painter = ui.painter_at(canvas_rect);
    let (w, h) = (f64::from(canvas_rect.width()), f64::from(canvas_rect.height()));
    let screen = |p: Point| pos2(canvas_rect.min.x + p.x as f32, canvas_rect.min.y + p.y as f32);
    let vp = navigate(app, ui, &canvas, Viewport::new(center, zoom, w, h), max_zoom, &mut map_ui);
    center = vp.center;
    zoom = vp.zoom;

    map_ui.zoom = zoom;
    follow_view_area(app, ui, &mut map_ui, center, zoom);

    let private_gate = draw_tiles(app, &painter, canvas_rect, (center, zoom), &map_ui);
    app.map_drawn.canvas = Some(canvas_rect);

    // Photos carried from the filmstrip: a pin with their count follows the pointer over the map;
    // a release there sets their position (overwriting one they had).
    let drop = drop_photos(app, ui, &canvas, runtime::view(vp));
    refresh_points(app);

    // 2. Cluster the pins of the view (world-anchored cells: panning never regroups them)
    let pins = app.caches.map_view.pins(
        &app.session,
        &mut app.map_points,
        &mut app.caches.photos,
        app.selection_seen.1,
        runtime::view(vp),
        show_points(&map_ui),
    );
    let clusters = pins.rows.clone();
    app.map_drawn.clusters = clusters.clone();
    app.map_drawn.cluster_ms = pins.cluster_ms;
    app.map_drawn.with_gps = pins.with_gps;
    app.map_drawn.without_gps = pins.without_gps;
    let input = view::pins(
        ui,
        &painter,
        &pins,
        &canvas,
        view::PinOptions {
            busy: carrying || map_ui.pin_drag.is_some(),
            moving: map_ui.pin_drag.map(|d| d.id),
            locked: map_ui.locked,
            zoom: map_ui.zoom,
            blocked,
        },
        &map_labels(ui.ctx()),
    );
    let view::PinInput { clicked, double_clicked_photo, zoom_target, hovered, focused, card_step, drawn, .. } = input;
    for (i, at) in drawn {
        let pos = clusters[i].position;
        app.map_drawn.pins.push(DrawnPin {
            cluster: i,
            ids: clusters[i].ids.to_vec(),
            selected: pins.selected[i],
            at,
            pos: LatLon { lat: pos[0], lon: pos[1] },
        })
    }
    if let Some((i, _)) = focused
        && let Some(first) = clusters[i].ids.first()
    {
        crate::canvas_keys::mark_focused(ui.ctx(), places::pin_focus_id(*first));
    }
    if let Some((target, next_z)) = zoom_target {
        center = LatLon { lat: target[0], lon: target[1] };
        zoom = next_z.min(max_zoom);
    }
    if let Some((ids, m)) = clicked {
        select_pin(app, ui, pins.library, ids, m, &mut map_ui);
    }
    if let Some(id) = double_clicked_photo {
        let request = v::Request { library: pins.library, operation: v::Operation::Select { ids: std::sync::Arc::from([id]), add: false } };
        if runtime::command(&app.session, &request).and_then(|(id, p)| app.run(id, p)).is_ok() {
            app.ui.view = ViewMode::Detail;
        }
    }
    pin_menu(app, ui, canvas_response, &pins, canvas_rect, runtime::view(vp), &mut map_ui);
    if let Some(d) = map_ui.pin_drag {
        app.map_drawn.moving = Some((d.id, d.at));
        places::render_single_pin(&painter, &pin_ink(&t), d.at, app.session.selection.contains(PhotoId(d.id)), true);
    }

    // 4. Render Active Pin Loupe Popover Card
    let mut loupe_shown = None;
    if let Some(active_id) = map_ui.active_pin_photo {
        let card = runtime::card(&app.session, lightcraft_workspace_api::PhotoRef { library: pins.library, id: active_id.0 }, runtime::view(vp));
        if let Some(card) = card {
            let pin_pos = pos2(canvas_rect.left() + card.position.x as f32, canvas_rect.top() + card.position.y as f32);
            let group_card = focused.is_some_and(|(i, _)| clusters[i].ids.len() > 1 && clusters[i].ids.contains(&active_id.0));
            let pointer = ui.input(|i| i.pointer.hover_pos());
            let kept_card =
                map_ui.hover_card.as_ref().is_some_and(|c| c.ids.contains(&active_id.0) && (c.held || pointer.is_some_and(|p| c.keep.contains(p))));
            if canvas_rect.contains(pin_pos) && hovered.is_none() && map_ui.pin_drag.is_none() && !group_card && !kept_card {
                render_loupe_popover(app, ui, pin_pos, active_id, &mut map_ui);
                loupe_shown = Some(active_id.0);
            }
        }
    }

    // 4.5. The saved locations in view (the active one with its handles) and the track log, under
    // the pins
    locations::draw(app, ui, &painter, canvas_rect, &vp, &map_ui);
    tracks::draw(app, &painter, &t, canvas_rect, &vp);
    if let Some(r) = map_ui.zoom_rect {
        painter.rect_filled(r, 0.0, t.map_edge_hover.gamma_multiply(0.11));
        painter.rect_stroke(r, 0.0, Stroke::new(1.5, t.map_edge_hover), StrokeKind::Inside);
    }

    let hidden = carrying || map_ui.pin_drag.is_some();
    let hovered_ids = hovered.and_then(|i| clusters.get(i).map(|c| c.ids.to_vec()));
    let hovered_at = hovered.and_then(|i| app.map_drawn.pins.iter().find(|p| p.cluster == i).map(|p| p.at));
    let focused_ids = focused.and_then(|(i, at)| clusters.get(i).map(|c| (c.ids.to_vec(), at)));
    show_hover_card(
        app,
        ui,
        (&t, canvas_rect),
        &mut map_ui,
        HoverInput { hovered: hovered_ids, hovered_at, focused: focused_ids, loupe_shown, card_step, hidden },
    );
    app.map_drawn.hovered = hovered;
    app.map_drawn.strip_hover = strip_pulse(app, &map_ui, canvas_rect);
    if let Some((_, at)) = app.map_drawn.strip_hover {
        strip_hover_ring(ui, &painter, at, t.map_edge_hover);
    }
    if let Some(h) = &map_ui.search_pin {
        let at = screen(vp.to_screen(LatLon { lat: h.lat, lon: h.lon }));
        if canvas_rect.contains(at) {
            search::draw_pin(&painter, &t, at);
            search::describe_pin(ui, at, h);
            app.map_drawn.search_pin = Some(at);
        }
    }

    if let Some((n, at, _)) = drop {
        drop_indicator(&painter, &t, at, n);
    }
    app.map_drawn.drop = drop;

    map_notes(app, ui, canvas_rect, &map_ui);
    if let Some(gate) = private_gate {
        private_view_note(ui, canvas_rect, gate, &mut map_ui);
    }

    // 5. Top Location Filter Bar & Breadcrumb
    if map_ui.show_filter_bar {
        render_top_filter_bar(app, ui, canvas_rect, &mut map_ui, center);
    }
    // the search field, under the filter bar; the place picked is shown from the next frame
    let bar = if map_ui.show_filter_bar { FILTER_BAR_H } else { 0.0 };
    if let Some(hit) = search::field(app, ui, canvas_rect, &mut map_ui, bar) {
        search::go_to(&mut map_ui, hit, max_zoom);
        app.map_drawn.search_pin = None;
        center = LatLon { lat: map_ui.center_lat, lon: map_ui.center_lon };
        zoom = map_ui.zoom;
        ui.ctx().request_repaint();
    }

    // 6. Bottom Map Toolbar (Style dropdown, Fit, Zoom slider, Lock button, Scale & Attribution)
    let fit_now = render_bottom_toolbar(app, ui, canvas_rect, &mut map_ui, &mut zoom);

    // 7. Map Legend Overlay
    if map_ui.legend_open {
        render_legend_overlay(ui, canvas_rect, &mut map_ui);
    }

    // 8. Left Navigator Mini-Map and Saved Locations Panel
    if shows_navigator {
        render_left_navigator(app, ui, (rect, canvas_rect), (0., 0.), &mut center, &mut zoom, &mut map_ui);
    }

    // Update persistent state
    map_ui.center_lat = center.lat;
    map_ui.center_lon = center.lon;
    map_ui.zoom = zoom;
    // the track menu's Recent Tracklogs may have been cleared this frame
    map_ui.recent_tracks = app.ui.map.recent_tracks.clone();
    app.ui.map = map_ui;
    end_frame(app, fit_now);
}

/// What the pins and the keyboard told the hover card this frame.
struct HoverInput {
    /// The pin under the pointer (its photos), and where that copy of it is drawn.
    hovered: Option<Vec<u64>>,
    hovered_at: Option<Pos2>,
    /// The pin with the keyboard focus, and where that copy is drawn.
    focused: Option<(Vec<u64>, Pos2)>,
    /// The photo whose loupe is drawn (a focused pin's card isn't then: the loupe shows it).
    loupe_shown: Option<u64>,
    /// Shift+← / Shift+→ on the focused group: -1, 0 or 1.
    card_step: i64,
    /// Photos are carried over the map, or a pin is moved.
    hidden: bool,
}

/// The hover card of the frame: the hovered pin's thumbnail, else the focused one's (not while something is
/// carried); it stays while the pointer is on it, so a cluster's photos can be stepped through. Drawn over the
/// pins, and stored in `map_ui`.
fn show_hover_card(
    app: &mut LightcraftApp,
    ui: &mut egui::Ui,
    (t, canvas_rect): (&Tokens, Rect),
    map_ui: &mut crate::state::MapUi,
    input: HoverInput,
) {
    let HoverInput { hovered, hovered_at, focused, loupe_shown, card_step, hidden } = input;
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let focused_ids = focused.as_ref().map(|(ids, _)| ids.clone());
    // (the focused one's not when its loupe is drawn: the card already shows it)
    let focused = focused.filter(|(ids, _)| loupe_shown.is_none_or(|a| !ids.contains(&a)));
    // the pointer's pin, then a card held or kept under the pointer, then the keyboard focus's copy
    // (where it is: the world repeats at low zoom)
    let (pointer_card, focus_card) = match &hovered {
        // (the copy under the pointer, not the first drawn)
        Some(ids) => (hovered_at.map(|at| (ids.clone(), at)), None),
        None => (None, focused),
    };
    // kept only while its pin is still drawn (pins hidden, or the photos' GPS removed: it closes), where it is now
    let kept = map_ui
        .hover_card
        .as_ref()
        .filter(|c| c.held || pointer.is_some_and(|p| c.keep.contains(p)))
        // the copy nearest where the card was (the world repeats at low zoom, and a focused copy may be the one shown)
        .and_then(|c| {
            app.map_drawn
                .pins
                .iter()
                .filter(|p| p.ids == c.ids)
                .map(|p| (c.ids.clone(), p.at))
                .reduce(|a, b| if (b.1 - c.at).length_sq() < (a.1 - c.at).length_sq() { b } else { a })
        });
    // carried photos or a moved pin hide the card (`hidden`; a held one comes back when they are let go)
    let had_card = map_ui.hover_card.is_some();
    let held_card = map_ui.hover_card.clone().filter(|c| c.held && hidden);
    // the part of the map the filter bar and the toolbar leave free: the card goes above its pin there, or below
    let free = card_free(canvas_rect, map_ui.show_filter_bar);
    map_ui.hover_card = match pointer_card.or(kept).or(focus_card).filter(|_| !hidden) {
        Some((ids, at)) => {
            let same = map_ui.hover_card.as_ref().filter(|c| c.ids == ids);
            let (index, held) = same.map_or((0, false), |c| (c.index, c.held));
            // Shift+arrows step the focused group's own card (wrapping), not another pin's
            let own = focused_ids.as_ref() == Some(&ids);
            let n = i64::try_from(ids.len()).unwrap_or(1).max(1);
            let index = usize::try_from((i64::try_from(index).unwrap_or(0) + if own { card_step } else { 0 }).rem_euclid(n)).unwrap_or(0);
            let drawn = index;
            let (index, keep) = hover_thumbnail(app, ui, t, (at, free), &ids, index);
            // a screen reader hears which of the focused group's photos the card shows (the one drawn:
            // a card button's click shows the next one from the next frame)
            if own && ids.len() > 1 {
                let shown = crate::i18n::tr_format!("{n} of {count}", n = drawn + 1, count = ids.len());
                ui.ctx().accesskit_node_builder(places::pin_focus_id(ids[0]), |node| node.set_value(shown));
            }
            Some(HoverCard { ids, index, at, keep, held })
        }
        None => held_card,
    };
    // the card closed: the loupe it was hiding comes back at once (no event may follow to draw it)
    if had_card && map_ui.hover_card.is_none() {
        ui.ctx().request_repaint();
    }
}

/// After the frame's map state is stored: the toolbar's Fit, a track fit asked for while the map
/// was hidden, and the location filter.
fn end_frame(app: &mut LightcraftApp, fit_now: bool) {
    if fit_now {
        fit(app);
        apply_view_area(app);
    }
    if std::mem::take(&mut app.map_tracks.fit_pending) {
        tracks::fit(app);
    }
    sync_location_filter(app);
}

/// The pointer on the map canvas: a drag that starts on a single photo's pin moves it (unless
/// markers are locked) and lands it where it is let go (outside `zone`: nothing changes); any
/// other drag (the empty map, a cluster) pans; the wheel zooms around the pointer and a
/// double-click on the empty map zooms in. Returns the view after them.
fn navigate(app: &mut LightcraftApp, ui: &egui::Ui, canvas: &view::Canvas, vp: Viewport, max: f64, m: &mut crate::state::MapUi) -> Viewport {
    let current = runtime::view(vp);
    // a pin no longer drawn (Hide Pins, or the Untagged filter) isn't moved: its drag is dropped
    if m.pin_drag.is_some() && !show_points(m) {
        m.pin_drag = None;
    }
    let pins = app.caches.map_view.pins(&app.session, &mut app.map_points, &mut app.caches.photos, app.selection_seen.1, current, show_points(m));
    let circles = runtime::circles(&app.session, current, m.active_location, None);
    let blocked = (!app.ui.dragging_photos.is_some() && m.pin_drag.is_none()).then(|| open_card_rect(m)).flatten();
    // Alt-drag draws a box the map zooms to (never over a saved location's handle, or with photos carried)
    let carrying = app.ui.dragging_photos.is_some();
    if canvas.response.drag_started() {
        if ui.input(|i| i.modifiers.alt) && m.location_drag.is_none() && !carrying {
            m.zoom_box = ui.input(|i| i.pointer.press_origin());
            m.pin_drag = None;
            m.location_drag = None;
        } else {
            m.zoom_box = None;
        }
    }
    m.zoom_rect = None;
    if let Some(a) = m.zoom_box {
        if let Some(p) = ui.input(|i| i.pointer.latest_pos()) {
            let r = Rect::from_two_pos(a, p).intersect(canvas.rect);
            m.zoom_rect = Some(r);
            if canvas.response.drag_stopped() {
                let heights = lightcraft_workspace_ui::map::heights(canvas.rect.width());
                let top = if m.show_filter_bar { f64::from(heights[0]) } else { 0.0 };
                let local = |q: Pos2| Point::new(f64::from(q.x - canvas.rect.left()), f64::from(q.y - canvas.rect.top()));
                let next = zoomed_to_box(vp, (local(r.min), local(r.max)), top, f64::from(heights[1]), max);
                if !canvas.response.dragged() {
                    m.zoom_box = None;
                }
                return next;
            }
        }
        if !canvas.response.dragged() {
            m.zoom_box = None;
        }
        return vp;
    }
    let mut state = view::Gestures { pin: m.pin_drag, location: m.location_drag };
    let input = view::navigate(
        ui,
        canvas,
        view::NavigationModel {
            pins: &pins,
            circles: &circles,
            view: current,
            max_zoom: max,
            locked: m.locked,
            carrying: app.ui.dragging_photos.is_some(),
            blocked,
            wheel_over: crate::panels::wheel_hovered(ui.ctx(), &canvas.response),
        },
        &mut state,
    );
    m.pin_drag = state.pin;
    m.location_drag = state.location;
    let current = input.movement.into_iter().fold(current, runtime::navigate);
    if let Some(r) = input.operation {
        if let Err(e) = runtime::command(&app.session, &r).and_then(|(id, p)| app.run(id, p)) {
            app.toast(ui.ctx(), e)
        }
        refresh_points(app);
    }
    runtime::viewport(current)
}

/// The view that shows the box `(a, b)` (canvas points) in the part of the map left free between
/// the filter bar (`top`) and the toolbar.
fn zoomed_to_box(vp: Viewport, (a, b): (Point, Point), top: f64, toolbar: f64, max_zoom: f64) -> Viewport {
    let (bw, bh) = ((a.x - b.x).abs(), (a.y - b.y).abs());
    if bw < 8.0 || bh < 8.0 {
        return vp;
    }
    let free = (vp.height - top - toolbar).max(1.0);
    let mid = vp.to_lat_lon(Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0));
    let zoom = (vp.zoom + (vp.width / bw).min(free / bh).log2()).clamp(min_zoom(max_zoom), max_zoom);
    // the box's middle shows in the free part's middle
    let at_mid = Viewport::new(mid, zoom, vp.width, vp.height);
    let center = at_mid.to_lat_lon(Point::new(vp.width / 2.0, vp.height - (top + free / 2.0)));
    Viewport::new(center, zoom, vp.width, vp.height)
}

/// Height of the Info panel's map of a photo's place.
pub const MINI_HEIGHT: f32 = 160.0;
/// Zoom of the Info panel's map (or the source's max when lower).
pub const MINI_ZOOM: f64 = 14.0;

/// What the Info panel's map drew this frame (`map.state` → `miniMap`).
#[derive(Clone, Debug)]
pub struct MiniShown {
    pub photo: u64,
    pub center: LatLon,
    pub zoom: f64,
    pub rect: Rect,
    pub pin: Pos2,
    pub tiles: tiles::Drawn,
}

/// The Info panel's map of `photo`'s place `pos`: `width` × [`MINI_HEIGHT`], zoom 14 (or the
/// source's max), the photo's pin and the tile credit, from the same tile service and textures as
/// the Map view. It asks for only the tiles it shows (no ring), and only while it is on screen:
/// scrolled out of view, or with the Info panel closed, nothing is fetched for it. It doesn't pan;
/// a click opens the Map view centred there. Offline it stays grey with the pin and "Map tiles are
/// off". Ported in spirit from PR #804 (Jason Baldwin).
pub fn mini_map(app: &mut LightcraftApp, ui: &mut egui::Ui, photo: PhotoId, pos: LatLon, width: f32) {
    let Some((rect, resp)) = view::mini(ui, width) else { return };
    let zoom = MINI_ZOOM.min(f64::from(app.session.map.effective_source().max_zoom()));
    let vp = Viewport::new(pos, zoom, f64::from(rect.width()), f64::from(MINI_HEIGHT));
    let drawn = tiles::draw(&mut app.session, &ui.painter_at(rect), rect, vp.center, zoom, 0);
    let point = vp.to_screen(pos);
    let pin = view::mini_overlay(ui, rect, v::Point { x: point.x, y: point.y }, app.session.map.attribution());
    app.mini_map = Some(MiniShown { photo: photo.0, center: vp.center, zoom, rect, pin, tiles: drawn });
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.on_hover_text(crate::i18n::tr("Show in the Map view")).clicked() {
        let shown = app.run("view.map", json!({}));
        let centred = app.run("map.setView", json!({"lat": pos.lat, "lon": pos.lon, "zoom": zoom}));
        if let Err(e) = shown.and(centred) {
            app.toast(ui.ctx(), e);
        }
    }
}

/// `pin` kept 8 points inside `rect` (the centre of a map narrower than that, or of a non-finite
/// point). From PR #804's review fix: `f32::clamp` panics when min > max.
#[cfg(test)]
pub(crate) fn keep_on_map(pin: Pos2, rect: Rect) -> Pos2 {
    view::keep_on_map(pin, rect)
}

/// Visible on Map follows the view once it rests (a pan or zoom doesn't refilter the filmstrip
/// every frame); before any area was applied, the view's applies at once.
fn follow_view_area(app: &LightcraftApp, ui: &egui::Ui, map_ui: &mut crate::state::MapUi, center: LatLon, zoom: f64) {
    if map_ui.filter != LocationFilter::VisibleOnMap {
        return;
    }
    let probe = crate::state::MapUi { center_lat: center.lat, center_lon: center.lon, zoom, ..map_ui.clone() };
    let Some(area) = view_area(&probe) else { return };
    let now = app.tick_now();
    let since = match map_ui.seen_area {
        Some((a, at)) if a == area => at,
        _ => {
            map_ui.seen_area = Some((area, now));
            now
        }
    };
    if map_ui.applied_area != Some(area) {
        let wait = AREA_SETTLE_S - (now - since);
        if map_ui.applied_area.is_none() || wait <= 0.0 {
            map_ui.applied_area = Some(area);
            ui.ctx().request_repaint();
        } else {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(wait.clamp(0.001, AREA_SETTLE_S)));
        }
    }
}

/// The notes over the map: what Untagged shows (and what to do with it), and "N photos without GPS"
/// at the bottom left.
/// The private saved location the Map view is centred inside, when it wasn't asked to show it (Show Map): its
/// approval key (its id and centre, so another place under a reused id asks again) and its name. While there is
/// one the view fetches no tiles, so a place the person marked private isn't sent to a tile server unasked, as
/// for the Info panel's map. Panning the view out of the location, or approving it, ends it.
/// While the saved locations are incomplete ([`incomplete_note`]) the same holds anywhere, inside a
/// private location too: one Show Map answers both ([`tile_gate`]; that approval is `incomplete_shown`).
fn private_view_gate(app: &LightcraftApp, center: LatLon, m: &crate::state::MapUi) -> Option<TileGate<(u64, u64, u64)>> {
    let private = runtime::private_gate(&app.session, [center.lat, center.lon], &m.private_view_shown)
        .map(|(key, name)| (key, crate::i18n::tr_format!("In private location “{name}”", name = name)));
    tile_gate(app, m, private)
}

/// What holds a map's tiles back: the private location's approval key (if one does), whether the
/// incomplete list does too, and what to say. One Show Map approves both.
pub(crate) type TileGate<K> = (Option<K>, bool, String);

/// The private location a map is in (its key and note) and, while the saved locations are incomplete,
/// that note too, so one Show Map answers both; `None`: nothing to ask.
pub(crate) fn tile_gate<K>(app: &LightcraftApp, m: &crate::state::MapUi, private: Option<(K, String)>) -> Option<TileGate<K>> {
    let incomplete = incomplete_note(app, m);
    let (key, note) = private.unzip();
    let text: Vec<String> = note.into_iter().chain(incomplete.clone()).collect();
    (!text.is_empty()).then(|| (key, incomplete.is_some(), text.join("\n")))
}

/// While the saved locations are incomplete (entries of locations.json were left out, or it couldn't be
/// read), one left out may be private, so no map fetches tiles until Show Map. What the maps say instead.
pub(crate) fn incomplete_note(app: &LightcraftApp, m: &crate::state::MapUi) -> Option<String> {
    if !app.session.map.locations.is_incomplete() || m.incomplete_shown {
        return None;
    }
    let note = if app.session.locations_writable().is_err() {
        crate::i18n::tr("Saved locations couldn't be read, so a private location may be here. Make locations.json readable, then reopen the library.")
    } else {
        crate::i18n::tr(
            "Some saved locations couldn't be read, so a private location may be here. Check the saved locations, then choose Keep This List.",
        )
    };
    Some(note.to_string())
}

/// Tiles (the service is asked for the view plus one ring), unless the view is centred inside a private
/// saved location nobody asked to see, or the saved locations are incomplete.
fn draw_tiles(
    app: &mut LightcraftApp,
    painter: &egui::Painter,
    canvas_rect: Rect,
    (center, zoom): (LatLon, f64),
    m: &crate::state::MapUi,
) -> Option<TileGate<(u64, u64, u64)>> {
    let gate = private_view_gate(app, center, m);
    if gate.is_some() {
        painter.rect_filled(canvas_rect, 0.0, tiles::MAP_GREY);
    } else {
        tiles::draw(&mut app.session, painter, canvas_rect, center, zoom, 1);
    }
    gate
}

/// What the Map view says in place of its tiles while [`private_view_gate`] holds them back, with Show Map.
fn private_view_note(ui: &mut egui::Ui, canvas_rect: Rect, (key, incomplete, text): TileGate<(u64, u64, u64)>, m: &mut crate::state::MapUi) {
    let t = Tokens::get(ui.ctx());
    let galley = ui.painter().layout(text, FontId::proportional(12.0), t.text, (canvas_rect.width() - 80.0).max(120.0));
    let button_h = 24.0;
    let size = vec2(galley.size().x.max(120.0) + 24.0, galley.size().y + button_h + 30.0);
    let card = Rect::from_center_size(canvas_rect.center(), size);
    ui.painter().rect_filled(card, 6.0, t.chrome);
    ui.painter().rect_stroke(card, 6.0, Stroke::new(1.0, t.divider), StrokeKind::Inside);
    let label_at = pos2(card.center().x - galley.size().x / 2.0, card.top() + 12.0);
    let label_bottom = label_at.y + galley.size().y;
    ui.painter().galley(label_at, galley, t.text);
    crate::widgets::register(ui, "map:privateNote", card);
    let below = Rect::from_min_max(pos2(card.left(), label_bottom + 6.0), card.max);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(below));
    if child.vertical_centered(|ui| crate::widgets::text_button(ui, "showPrivateMapView", crate::i18n::tr("Show Map"), false).clicked()).inner {
        if let Some(key) = key {
            m.private_view_shown.push(key);
        }
        m.incomplete_shown |= incomplete;
    }
}

fn map_notes(app: &LightcraftApp, ui: &egui::Ui, canvas: Rect, m: &crate::state::MapUi) {
    view::notes(ui, canvas, filter(m.filter), m.show_filter_bar, app.map_points.without, &map_labels(ui.ctx()))
}

use lightcraft_workspace_ui::places;
#[cfg(test)]
pub(crate) use places::pin_focus_id;
fn pin_ink(t: &Tokens) -> places::Ink {
    view::ink(t)
}
fn open_card_rect(m: &crate::state::MapUi) -> Option<Rect> {
    let canvas = m.last_canvas?;
    let card = m.hover_card.as_ref().filter(|c| !c.ids.is_empty())?;
    Some(card_rect(card.at, card_free(canvas, m.show_filter_bar)))
}

/// The part of the map the filter bar and the toolbar leave free (where a hover card is placed).
fn card_free(canvas_rect: Rect, filter_bar: bool) -> Rect {
    Rect::from_min_max(
        pos2(canvas_rect.left(), canvas_rect.top() + if filter_bar { FILTER_BAR_H } else { 0.0 }),
        pos2(canvas_rect.right(), canvas_rect.bottom() - TOOLBAR_H),
    )
}

/// Where the hover card of a pin drawn at `at` goes: above it, or below it when the room above is short
/// (the filter bar is over the top of the map), as long as the room below is there (`free`).
fn card_rect(at: Pos2, free: Rect) -> Rect {
    let size = vec2(124.0, 96.0);
    let above = Rect::from_center_size(pos2(at.x, at.y - 34.0 - 60.0), size);
    let below = Rect::from_min_size(pos2(at.x - size.x / 2.0, at.y + 22.0), size);
    if above.top() >= free.top() || below.bottom() > free.bottom() { above } else { below }
}

/// Whether `p` is on the open hover card (as last frame drew it, unless `hidden`): the pointer is the card's
/// then, not the map's or a pin's under it.
fn on_open_card(map_ui: &crate::state::MapUi, hidden: bool, p: Pos2) -> bool {
    let Some(canvas) = map_ui.last_canvas.filter(|_| !hidden && map_ui.pin_drag.is_none()) else { return false };
    map_ui.hover_card.as_ref().is_some_and(|c| !c.ids.is_empty() && card_rect(c.at, card_free(canvas, map_ui.show_filter_bar)).contains(p))
}

/// The hovered pin's photo number `index` as a thumbnail card next to it; a cluster's card says which
/// of its photos it shows and has buttons to the previous and next one.
fn hover_thumbnail(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens, (at, free): (Pos2, Rect), ids: &[u64], index: usize) -> (usize, Rect) {
    let card = card_rect(at, free);
    let keep = card.union(Rect::from_center_size(at, vec2(24.0, 24.0)));
    let mut index = index.min(ids.len().saturating_sub(1));
    let Some(&shown) = ids.get(index) else { return (index, keep) };
    crate::panels::grid::request_thumb(app, PhotoId(shown), 256, 6);
    app.map_drawn.hover_photo = Some(shown);
    let on_card = ui.interact(card, egui::Id::unique("map-hover-card"), Sense::CLICK | Sense::DRAG);
    let name = if ids.len() > 1 {
        crate::i18n::tr_format!("{n} of {count} photos at this pin", n = index + 1, count = ids.len())
    } else {
        crate::i18n::tr("Photo at this pin").to_string()
    };
    on_card.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Group, true, &name));
    let says = ui.interact(card, egui::Id::unique("map-hover-card-says"), Sense::hover());
    says.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &name));
    crate::widgets::announce_live(&says);
    let p = ui.painter();
    p.rect_filled(card, 6.0, t.chrome);
    p.rect_stroke(card, 6.0, Stroke::new(1.0, t.divider), StrokeKind::Inside);
    let area = card.shrink(6.0);
    match app.renderer.thumb(PhotoId(shown)) {
        Some(tex) => {
            let [tw, th] = tex.size;
            let s = (area.width() / tw.max(1) as f32).min(area.height() / th.max(1) as f32);
            let r = Rect::from_center_size(area.center(), vec2(tw as f32 * s, th as f32 * s));
            p.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => {
            p.rect_filled(area, 2.0, t.skeleton);
        }
    }
    crate::widgets::register(ui, "map:hoverThumb", card);
    if ids.len() > 1 {
        let text = crate::i18n::tr_format!("{n} of {count}", n = index + 1, count = ids.len());
        let b = Rect::from_min_size(pos2(card.right() - 58.0, card.top() + 4.0), vec2(54.0, 16.0));
        p.rect_filled(b, 8.0, t.map_selected_bubble);
        p.text(b.center(), Align2::CENTER_CENTER, text, FontId::proportional(10.0), t.text);
        for (icon, key, step, x) in
            [(Icon::ChevronLeft, "prev", ids.len() - 1, card.left() + 4.0), (Icon::ChevronRight, "next", 1, card.right() - 24.0)]
        {
            let r = Rect::from_min_size(pos2(x, card.bottom() - 24.0), vec2(20.0, 20.0));
            let button_name = crate::i18n::tr(if key == "prev" { "Previous photo" } else { "Next photo" });
            let b = ui.interact(r, egui::Id::unique(("map-hover-step", key)), Sense::CLICK);
            b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, button_name));
            crate::widgets::register_response(format!("icon:map:hoverThumb:{key}"), r, &b);
            if b.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                ui.painter().rect_filled(r, 4.0, t.hover.gamma_multiply(0.7));
            }
            crate::icons::paint(ui.painter(), r.shrink(3.0), icon, if b.hovered() { t.text } else { t.icon });
            if b.clicked() {
                index = (index + step) % ids.len();
                ui.ctx().request_repaint();
            }
        }
    }
    (index, keep)
}

/// With Lock Markers on, the selected photos that have no position yet; `None` when markers aren't locked.
pub(crate) fn gps_targets(app: &LightcraftApp, locked: bool) -> Option<Vec<u64>> {
    locked.then(|| {
        app.session
            .selected()
            .iter()
            .filter(|id| app.session.catalog.photo(**id).is_some_and(|p| lightcraft_catalog::rules::valid_gps(p.meta.gps).is_none()))
            .map(|id| id.0)
            .collect()
    })
}

fn pin_at(pins: &v::Pins, at: v::Point) -> Option<&v::Pin> {
    pins.rows
        .iter()
        .filter_map(|pin| {
            let d = (pin.center.x - at.x).hypot(pin.center.y - at.y);
            (d <= 16.0).then_some((d, pin))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, pin)| pin)
}

/// The map's right-click menu. On a pin: Copy Coordinates, Create Album… and Remove GPS Coordinates.
/// On the empty map: Add GPS Coordinates to Selected Photos and Paste Coordinates to Selected Photos.
fn pin_menu(
    app: &mut LightcraftApp,
    ui: &egui::Ui,
    resp: &egui::Response,
    pins: &v::Pins,
    canvas: Rect,
    current: v::View,
    map_ui: &mut crate::state::MapUi,
) {
    let carrying = app.ui.dragging_photos.is_some();
    if resp.secondary_clicked() && !resp.interact_pointer_pos().is_some_and(|p| on_open_card(map_ui, carrying, p)) {
        let at = resp.interact_pointer_pos().map(|p| v::Point { x: f64::from(p.x - canvas.left()), y: f64::from(p.y - canvas.top()) });
        map_ui.menu_for = at.and_then(|p| pin_at(pins, p)).map(|pin| pin.ids.to_vec()).unwrap_or_default();
        map_ui.menu_at = at.map(|p| {
            let [lat, lon] = runtime::coordinate(current, p);
            (lat, lon)
        });
    }
    let Some((lat, lon)) = map_ui.menu_at else { return };
    let ids = map_ui.menu_for.clone();
    let selected = !app.session.selected().is_empty();
    let copied = map_ui.copied_gps;
    let mut chosen: Option<&'static str> = None;
    let open = resp.context_menu(|ui| {
        let mut entry = |ui: &mut egui::Ui, key: &'static str, label: &str, enabled: bool| {
            let b = ui.add_enabled(enabled, egui::Button::new(crate::i18n::tr(label)));
            crate::widgets::register(ui, format!("map:pinMenu:{key}"), b.rect);
            if b.clicked() {
                chosen = Some(key);
                ui.close();
            }
        };
        if ids.is_empty() {
            entry(ui, "addGps", "Add GPS Coordinates to Selected Photos", selected);
            entry(ui, "pasteCoordinates", "Paste Coordinates to Selected Photos", selected && copied.is_some());
        } else {
            entry(ui, "copyCoordinates", "Copy Coordinates", ids.len() == 1);
            entry(ui, "createAlbum", "Create Album…", true);
            ui.separator();
            let label = if ids.len() == 1 { "Remove GPS Coordinates" } else { "Remove GPS Coordinates of These Photos" };
            entry(ui, "removeGps", label, true);
        }
    });
    let targets = gps_targets(app, map_ui.locked);
    let left_alone = if map_ui.locked {
        let placed = |id: &&lightcraft_catalog::PhotoId| {
            app.session.catalog.photo(**id).is_some_and(|p| lightcraft_catalog::rules::valid_gps(p.meta.gps).is_some())
        };
        app.session.selected().iter().filter(placed).count()
    } else {
        0
    };
    let r = match chosen {
        Some("addGps") => match &targets {
            None => app.run("photo.setGps", json!({"lat": lat, "lon": lon})),
            Some(placeable) if placeable.is_empty() => {
                Err(crate::i18n::tr("Every selected photo already has a position, and Lock Markers leaves those alone").to_string())
            }
            Some(placeable) => app.run("photo.setGps", json!({"ids": placeable, "lat": lat, "lon": lon})),
        },
        Some("pasteCoordinates") => match &targets {
            None => app.run("map.pasteCoordinates", json!({})),
            Some(placeable) if placeable.is_empty() => {
                Err(crate::i18n::tr("Every selected photo already has a position, and Lock Markers leaves those alone").to_string())
            }
            Some(placeable) => app.run("map.pasteCoordinates", json!({"ids": placeable})),
        },
        Some("copyCoordinates") => app.run("map.copyCoordinates", json!({"id": ids.first()})).inspect(|v| {
            map_ui.copied_gps = v["lat"].as_f64().zip(v["lon"].as_f64());
        }),
        Some("createAlbum") => app.run("dialog.newAlbum", json!({"includeSelected": true, "ids": ids})),
        Some("removeGps") => app.run("photo.removeGps", json!({"ids": ids})),
        _ => Ok(Value::Null),
    };
    if let Err(e) = r {
        app.toast(ui.ctx(), e);
    } else if left_alone > 0 && matches!(chosen, Some("addGps" | "pasteCoordinates")) {
        let told = if left_alone == 1 {
            crate::i18n::tr("1 selected photo already has a position and was left alone").to_string()
        } else {
            crate::i18n::tr_format!("{n} selected photos already have a position and were left alone", n = left_alone)
        };
        app.toast(ui.ctx(), told);
    }
    if chosen.is_some() || open.is_none() {
        map_ui.menu_for.clear();
        map_ui.menu_at = None;
    }
}

/// The pulsing ring over the pin of the photo hovered in the filmstrip; under Reduce motion a fixed
/// ring, drawn once.
fn strip_hover_ring(ui: &egui::Ui, painter: &Painter, at: Pos2, colour: Color32) {
    let still = crate::motion::reduced(ui.ctx());
    let pulse = if still { 0.0 } else { (ui.input(|i| i.time) * 6.0).sin() as f32 };
    painter.circle_stroke(pos2(at.x, at.y - 12.0), 13.0 + 3.0 * pulse, Stroke::new(2.0, colour));
    if !still {
        ui.ctx().request_repaint();
    }
}

/// The photo hovered in the filmstrip, and the pin (or cluster) copy whose pulse shows most: the world
/// repeats at low zoom, and a toolbar or the legend can cover an on-canvas copy. Takes the hover.
fn strip_pulse(app: &mut LightcraftApp, map_ui: &crate::state::MapUi, canvas: Rect) -> Option<(u64, Pos2)> {
    let mut covered = vec![Rect::from_min_max(pos2(canvas.left(), canvas.bottom() - TOOLBAR_H), canvas.max)];
    if map_ui.show_filter_bar {
        covered.push(filter_bar_box(canvas));
    }
    if map_ui.legend_open {
        covered.push(legend_box(canvas));
    }
    if let Some(r) = search::area(canvas, map_ui, if map_ui.show_filter_bar { FILTER_BAR_H } else { 0.0 }) {
        covered.push(r);
    }
    let id = app.film_hover.take()?;
    app.map_drawn
        .pins
        .iter()
        .filter(|p| p.ids.contains(&id))
        .map(|p| (id, p.at))
        .reduce(|a, b| if pulse_shown(b.1, canvas, &covered) > pulse_shown(a.1, canvas, &covered) { b } else { a })
}

/// The top filter bar's box.
fn filter_bar_box(canvas: Rect) -> Rect {
    Rect::from_min_size(pos2(canvas.left() + 16.0, canvas.top() + 14.0), vec2(canvas.width() - 32.0, 36.0))
}

/// How much of a pin's pulse (a box above its point) a user can see: the sample points of the box that
/// are on the canvas and under no overlay.
pub(crate) fn pulse_shown(at: Pos2, canvas: Rect, covered: &[Rect]) -> f32 {
    const N: usize = 8;
    let pulse = Rect::from_center_size(pos2(at.x, at.y - 12.0), vec2(32.0, 32.0));
    let step = pulse.width() / N as f32;
    let mut shown = 0;
    for i in 0..N {
        for j in 0..N {
            let p = pos2(pulse.left() + (i as f32 + 0.5) * step, pulse.top() + (j as f32 + 0.5) * step);
            if canvas.contains(p) && !covered.iter().any(|c| c.contains(p)) {
                shown += 1;
            }
        }
    }
    shown as f32
}

/// A click on a pin selects its photos (a cluster: all of them, the first active), so the
/// filmstrip shows them selected and scrolls to the active one; Cmd/Ctrl adds them instead.
fn select_pin(
    app: &mut LightcraftApp,
    ui: &egui::Ui,
    library: u64,
    ids: std::sync::Arc<[u64]>,
    m: egui::Modifiers,
    map_ui: &mut crate::state::MapUi,
) {
    let Some(&first) = ids.first() else { return };
    map_ui.active_pin_photo = Some(PhotoId(first));
    let r = v::Request { library, operation: v::Operation::Select { ids, add: m.command } };
    if let Err(e) = runtime::command(&app.session, &r).and_then(|(id, p)| app.run(id, p)) {
        app.toast(ui.ctx(), e)
    }
}

/// Photos carried from the filmstrip over the map (`zone`: not over its filter bar or toolbar):
/// returns how many, the pointer and where they would land (`place`: the latitude stays inside
/// Web Mercator's ±85.05°, the longitude wraps), and on the release frame sets their position
/// there (`photo.setGps`, one undo step, overwriting a position they had).
fn drop_photos(app: &mut LightcraftApp, ui: &egui::Ui, canvas: &view::Canvas, current: v::View) -> Option<(usize, Pos2, LatLon)> {
    let ids = app.ui.dragging_photos.as_ref()?;
    if ui.input(|i| i.pointer.latest_pos()).is_some_and(|p| {
        search::area(canvas.rect, &app.ui.map, if app.ui.map.show_filter_bar { FILTER_BAR_H } else { 0.0 }).is_some_and(|r| r.contains(p))
    }) {
        return None;
    }
    // Only the current drag's small target list crosses the view boundary.
    let raw = ids.as_slice();
    let (request, n, at, point) = view::drop_photos(ui, canvas, current, app.session.library_generation(), raw)?;
    if let Some(r) = request {
        app.ui.dragging_photos = None;
        if let Err(e) = runtime::command(&app.session, &r).and_then(|(id, p)| app.run(id, p)) {
            app.toast(ui.ctx(), e)
        }
        return None;
    }
    let labels = map_labels(ui.ctx());
    let hint = if n == 1 {
        labels.text("Set the location of this photo").to_owned()
    } else {
        labels.format("Set the location of {n} photos", &[("n", n.to_string())])
    };
    crate::panels::grid::drag_hint(ui.ctx(), hint);
    let [lat, lon] = runtime::coordinate(current, point);
    Some((n, at, LatLon { lat, lon }))
}

/// Where carried photos would land: a pin at the point with the photo count, and a ring.
fn drop_indicator(p: &Painter, t: &Tokens, at: Pos2, n: usize) {
    view::drop_indicator(p, t, at, n)
}

fn map_labels(ctx: &egui::Context) -> std::sync::Arc<lightcraft_workspace_ui::labels::Labels> {
    use lightcraft_workspace_ui::labels::Labels;
    use std::sync::Arc;
    type Cached = (crate::i18n::Locale, Arc<Labels>);
    let language = crate::i18n::language();
    let id = egui::Id::unique("workspace-map-labels");
    if let Some((_, labels)) = ctx.data(|d| d.get_temp::<Cached>(id)).filter(|(old, _)| *old == language) {
        return labels;
    }
    let words = lightcraft_workspace_ui::map::KEYS
        .iter()
        .chain(lightcraft_workspace_ui::tracks::KEYS)
        .chain(lightcraft_workspace_ui::locations::KEYS)
        .chain(view::KEYS)
        .copied()
        .map(|k| (k, crate::i18n::tr(k).to_string()));
    let labels = Arc::new(Labels::new(words.chain(tracks::formats()).chain([
        ("Delete “{name}”?", crate::i18n::tr_format!("Delete “{name}”?", name = "{name}")),
        ("Delete “{name}”? What it holds moves up.", crate::i18n::tr_format!("Delete “{name}”? What it holds moves up.", name = "{name}")),
        ("Collapse {name}", crate::i18n::tr_format!("Collapse {name}", name = "{name}")),
        ("Expand {name}", crate::i18n::tr_format!("Expand {name}", name = "{name}")),
        ("Select the photos in “{name}”", crate::i18n::tr_format!("Select the photos in “{name}”", name = "{name}")),
        ("Rename folder “{name}”", crate::i18n::tr_format!("Rename folder “{name}”", name = "{name}")),
        ("Rename location “{name}”", crate::i18n::tr_format!("Rename location “{name}”", name = "{name}")),
        ("{name} (folder)", crate::i18n::tr_format!("{name} (folder)", name = "{name}")),
        ("Place at “{name}”", crate::i18n::tr_format!("Place at “{name}”", name = "{name}")),
        ("{name}, in {path}", crate::i18n::tr_format!("{name}, in {path}", name = "{name}", path = "{path}")),
        ("Moved “{name}” into “{folder}”", crate::i18n::tr_format!("Moved “{name}” into “{folder}”", name = "{name}", folder = "{folder}")),
        ("Moved “{name}” to the top level", crate::i18n::tr_format!("Moved “{name}” to the top level", name = "{name}")),
        (
            "Group of {n} photos, {selected} selected",
            crate::i18n::tr_format!("Group of {n} photos, {selected} selected", n = "{n}", selected = "{selected}"),
        ),
        ("In private location “{name}”", crate::i18n::tr_format!("In private location “{name}”", name = "{name}")),
        ("{n} photos without GPS", crate::i18n::tr_format!("{n} photos without GPS", n = "{n}")),
        ("Set the location of {n} photos", crate::i18n::tr_format!("Set the location of {n} photos", n = "{n}")),
    ])));
    ctx.data_mut(|d| d.insert_temp(id, (language, labels.clone())));
    labels
}
fn render_top_filter_bar(app: &mut LightcraftApp, ui: &mut egui::Ui, canvas: Rect, map_ui: &mut crate::state::MapUi, center: LatLon) {
    use lightcraft_workspace_api::map as v;
    let mut current = current_view(map_ui).unwrap_or(v::View { center: [center.lat, center.lon], zoom: map_ui.zoom, size: [1., 1.] });
    current.center = [center.lat, center.lon];
    let counts = app.caches.map_view.counts(&app.map_points, current);
    let filter = match map_ui.filter {
        LocationFilter::VisibleOnMap => v::Filter::Visible,
        LocationFilter::Tagged => v::Filter::Tagged,
        LocationFilter::Untagged => v::Filter::Untagged,
        LocationFilter::None => v::Filter::None,
    };
    let model = v::FilterBar { filter, counts, center: [center.lat, center.lon] };
    if let Some(f) = lightcraft_workspace_ui::map::filter_bar(ui, canvas, &model, &map_labels(ui.ctx())) {
        let f = match f {
            v::Filter::Visible => LocationFilter::VisibleOnMap,
            v::Filter::Tagged => LocationFilter::Tagged,
            v::Filter::Untagged => LocationFilter::Untagged,
            v::Filter::None => LocationFilter::None,
        };
        let mut probe = crate::state::MapUi { center_lat: center.lat, center_lon: center.lon, ..map_ui.clone() };
        choose_location(&mut probe, f);
        map_ui.filter = probe.filter;
        map_ui.applied_area = probe.applied_area;
        map_ui.seen_area = None;
    }
}
fn render_bottom_toolbar(app: &mut LightcraftApp, ui: &mut egui::Ui, canvas: Rect, map_ui: &mut crate::state::MapUi, zoom: &mut f64) -> bool {
    use lightcraft_workspace_api::map as v;
    use lightcraft_workspace_runtime::tracks as r;
    let mut model = r::controls(
        &app.session,
        &mut app.map_tracks,
        app.selection_seen.1,
        MIN_ZOOM,
        app.services.pick_tracklog.is_some() || app.services.picker.is_some(),
    );
    let recent = r::recent(&mut app.map_tracks, &app.ui.map.recent_tracks);
    if !recent.is_empty() {
        let mut track = (*model.track).clone();
        track.recent = recent;
        model.track = std::sync::Arc::new(track);
    }
    let mut state = v::BarState { zoom: *zoom, show_pins: map_ui.show_pins, locked: map_ui.locked, toolbar_hidden: map_ui.toolbar_hidden.clone() };
    let mut fit = false;
    for action in lightcraft_workspace_ui::map::toolbar(ui, canvas, &model, &mut state, &map_labels(ui.ctx())) {
        match action {
            v::Action::Source(id) => {
                let result = r::source(&app.session, model.library, &id).and_then(|p| app.run("map.tileSource", p));
                if let Err(e) = result {
                    app.ui.toast = Some((e, app.tick_now() + 6.0, None));
                }
            }
            v::Action::Track(action) => tracks::run(app, ui.ctx(), model.track.key, action),
            v::Action::FitPhotos => fit = true,
        }
    }
    *zoom = state.zoom;
    map_ui.show_pins = state.show_pins;
    map_ui.locked = state.locked;
    map_ui.toolbar_hidden = state.toolbar_hidden;
    fit
}

fn render_legend_overlay(ui: &mut egui::Ui, canvas: Rect, _m: &mut crate::state::MapUi) {
    view::legend(ui, canvas, &map_labels(ui.ctx()))
}

fn render_loupe_popover(app: &mut LightcraftApp, ui: &mut egui::Ui, at: Pos2, photo: PhotoId, m: &mut crate::state::MapUi) {
    let Some(current) = current_view(m) else { return };
    let photo = lightcraft_workspace_api::PhotoRef { library: app.session.library_generation(), id: photo.0 };
    let Some(card) = runtime::card(&app.session, photo, current) else { return };
    let mut active = true;
    if view::loupe(ui, at, &card, &mut active, &map_labels(ui.ctx())) {
        app.ui.view = ViewMode::Detail
    }
    if !active {
        m.active_pin_photo = None
    }
}

/// `center` moved by `delta` screen pixels at `zoom` (longitude wraps, latitude stops at the map's edge).
#[cfg(test)]
fn moved_by(center: LatLon, delta: egui::Vec2, zoom: f64) -> LatLon {
    let view = v::View { center: [center.lat, center.lon], zoom, size: [1., 1.] };
    let next = runtime::navigate(view, v::Navigation::Offset { delta: v::Point { x: f64::from(delta.x), y: f64::from(delta.y) }, zoom });
    LatLon { lat: next.center[0], lon: next.center[1] }
}

fn render_left_navigator(
    app: &mut LightcraftApp,
    ui: &mut egui::Ui,
    rects: (Rect, Rect),
    _dims: (f32, f32),
    center: &mut LatLon,
    zoom: &mut f64,
    m: &mut crate::state::MapUi,
) {
    let max = f64::from(app.session.map.effective_source().max_zoom().saturating_sub(2).max(1));
    let mut nav = view::navigator(ui, rects.0, rects.1, &mut m.navigator_zoom, max, &map_labels(ui.ctx()));
    if let Some(movement) = nav.movement {
        let current = v::View { center: [center.lat, center.lon], zoom: *zoom, size: [f64::from(rects.1.width()), f64::from(rects.1.height())] };
        let next = runtime::navigate(current, movement);
        *center = LatLon { lat: next.center[0], lon: next.center[1] };
    }
    let p = ui.painter().with_clip_rect(nav.rect);
    if private_view_gate(app, *center, m).is_none() {
        tiles::draw(&mut app.session, &p, nav.rect, *center, nav.zoom, 0);
    }
    view::navigator_overlay(ui.painter(), nav.rect, rects.1, nav.zoom, *zoom);
    let rest = Rect::from_min_max(pos2(rects.0.left(), nav.panel.cursor().top()), pos2(rects.0.left() + view::NAVIGATOR_W, rects.0.bottom()));
    let albums_h = if m.albums_open { (rest.height() * 0.45).max(ALBUMS_HEADER_H) } else { ALBUMS_HEADER_H };
    let (top, bottom) = rest.split_top_bottom_at_y(rest.bottom() - albums_h);
    let mut locations_ui = nav.panel.new_child(egui::UiBuilder::new().max_rect(top).layout(egui::Layout::top_down(egui::Align::Min)));
    locations::list(app, &mut locations_ui, m, center, zoom);
    let mut albums_ui = nav.panel.new_child(egui::UiBuilder::new().max_rect(bottom).layout(egui::Layout::top_down(egui::Align::Min)));
    albums(app, &mut albums_ui, m);
}

fn current_view(m: &crate::state::MapUi) -> Option<v::View> {
    let r = m.last_canvas?;
    Some(v::View { center: [m.center_lat, m.center_lon], zoom: m.zoom, size: [f64::from(r.width()), f64::from(r.height())] })
}
fn filter(f: LocationFilter) -> v::Filter {
    match f {
        LocationFilter::VisibleOnMap => v::Filter::Visible,
        LocationFilter::Tagged => v::Filter::Tagged,
        LocationFilter::Untagged => v::Filter::Untagged,
        LocationFilter::None => v::Filter::None,
    }
}

/// Show or hide toolbar item `key` (one of [`TOOLBAR_ITEMS`]).
fn set_toolbar_item(m: &mut crate::state::MapUi, key: &str, on: bool) {
    m.toolbar_hidden.retain(|h| h != key);
    if !on {
        m.toolbar_hidden.push(key.to_string());
    }
}

/// Height of the Map view's Albums header.
const ALBUMS_HEADER_H: f32 = 28.0;

/// The Map view's Albums section (opened and closed with its header, saved): the sidebar's album
/// tree, so another album's photos become the pins. With the sidebar closed it also does what the
/// sidebar does for its list: it follows an album drag, scrolls while one is held near its edge, offers the
/// top level as a drop target and opens the folders down to an album just made.
fn albums(app: &mut LightcraftApp, ui: &mut egui::Ui, map_ui: &mut crate::state::MapUi) {
    use crate::panels::left;
    let t = Tokens::get(ui.ctx());
    // (with the sidebar drawn, it adopts the drag and takes the reveal: its list is the one that shows them)
    let sidebar = app.ui.left_panel;
    if !sidebar {
        left::adopt_drags(app, ui);
    }
    let reveal = if sidebar { None } else { app.ui.reveal_album.take() };
    if reveal.is_some() {
        map_ui.albums_open = true;
    }
    ui.painter().line_segment([ui.max_rect().left_top(), ui.max_rect().right_top()], Stroke::new(1.0, t.button_border));
    ui.add_space(6.0);
    let header = ui.horizontal(|ui| {
        ui.add_space(6.0);
        let open = map_ui.albums_open;
        let name = crate::i18n::tr("Albums");
        let toggle = crate::widgets::icon_button(
            ui,
            "map:albums:toggle",
            if open { Icon::ChevronDown } else { Icon::ChevronRight },
            vec2(16.0, 16.0),
            false,
            true,
            &left::disclosure_name(open, name),
        );
        // (the label toggles too, with the pointer; the button is the header's one stop for the keyboard)
        let label = ui.add(egui::Label::new(egui::RichText::new(name).strong().color(Tokens::get(ui.ctx()).text)).sense(Sense::CLICK));
        if toggle.clicked() || label.clicked() {
            map_ui.albums_open = !open;
        }
    });
    if map_ui.albums_open {
        egui::ScrollArea::vertical().id_salt("map-albums").show(ui, |ui| {
            left::drag_auto_scroll(app, ui);
            left::albums_rows(app, ui, reveal, "map-albums");
        });
    }
    left::top_level_drop_target(app, ui, header.response.rect);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Services;
    use crate::headless::HeadlessView;

    /// The Navigator moves its centre a tile's worth of pixels per tile: at zoom 1 the world is two
    /// tiles wide, so half a tile east is a quarter turn; it wraps across 180° and stops at the poles.
    #[test]
    fn navigator_moves_the_centre_by_screen_pixels() {
        let at = |lat, lon| LatLon { lat, lon };
        let east = moved_by(at(0.0, 0.0), vec2(128.0, 0.0), 1.0);
        assert!((east.lon - 90.0).abs() < 1e-9 && east.lat.abs() < 1e-9, "{east:?}");
        // zoom 0: one 256-pixel tile is the whole 360°, so 20° east of 170° is −170°
        let across = moved_by(at(0.0, 170.0), vec2(256.0 / 18.0, 0.0), 0.0);
        assert!((across.lon + 170.0).abs() < 1e-6, "{across:?}");
        let north = moved_by(at(80.0, 0.0), vec2(0.0, -10_000.0), 2.0);
        assert!(north.lat > 85.0 && north.lat <= 85.06, "{north:?}");
    }

    /// Rating a photo rebuilds the list of points, but the photos are where they were: the photos
    /// each saved location holds aren't found again (a recount over every point and location).
    /// A photo moved: they are.
    #[test]
    fn a_rating_keeps_the_saved_locations_counts_and_a_move_drops_them() {
        let mut app = LightcraftApp::new(lightcraft_engine::Session::with_demo(), Services::default());
        let ids: Vec<u64> = app.session.visible().iter().map(|p| p.0).collect();
        app.session.execute("photo.setGps", &json!({"ids": &ids[..2], "lat": 48.86, "lon": 2.33})).unwrap();
        refresh_points(&mut app);
        app.map_points.inside = Some((7, std::collections::HashMap::new()));
        app.session.execute("photo.rate", &json!({"ids": [ids[0]], "rating": 4})).unwrap();
        refresh_points(&mut app);
        assert!(app.map_points.inside.is_some(), "a rating: the counts stay");
        app.session.execute("photo.setGps", &json!({"ids": [ids[0]], "lat": 40.0, "lon": 2.33})).unwrap();
        refresh_points(&mut app);
        assert!(app.map_points.inside.is_none(), "a move: counted again");
    }

    #[test]
    fn headless_map_view_renders_cleanly() {
        let mut app = LightcraftApp::new(lightcraft_engine::Session::new(), Services::default());
        app.ui.view = ViewMode::Map;

        let mut view = HeadlessView::new();
        let raw = HeadlessView::raw_input(vec2(1000.0, 700.0), 1.0, 0.0, vec![]);
        view.run(raw, |ui| {
            show(&mut app, ui);
        });

        assert_eq!(app.ui.view, ViewMode::Map);
        assert_eq!(app.session.map.effective_source(), lightcraft_engine::map::TileSource::Osm);
    }

    #[test]
    fn continuous_zoom_and_pan_preserves_coordinates() {
        let mut app = LightcraftApp::new(lightcraft_engine::Session::new(), Services::default());
        app.ui.view = ViewMode::Map;
        app.ui.map.center_lat = 45.57;
        app.ui.map.center_lon = -73.2;
        app.ui.map.zoom = 10.35;

        let mut view = HeadlessView::new();
        let mut raw = HeadlessView::raw_input(vec2(1000.0, 700.0), 1.0, 0.0, vec![]);
        raw.events.push(egui::Event::PointerMoved(pos2(500.0, 350.0)));
        raw.events.push(egui::Event::PointerButton {
            pos: pos2(500.0, 350.0),
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::default(),
        });
        raw.events.push(egui::Event::PointerMoved(pos2(550.0, 370.0)));

        view.run(raw, |ui| {
            show(&mut app, ui);
        });

        assert!(app.ui.map.center_lat.is_finite());
        assert!(app.ui.map.center_lon.is_finite());
        assert!((app.ui.map.center_lat - 45.57).abs() < 1.0);
        assert!((app.ui.map.center_lon - (-73.2)).abs() < 1.0);
    }

    #[test]
    fn navigator_zoom_is_independent_from_map_zoom() {
        let mut app = LightcraftApp::new(lightcraft_engine::Session::new(), Services::default());
        app.ui.view = ViewMode::Map;
        app.ui.map.zoom = 14.0;
        app.ui.map.navigator_zoom = 3.0;

        let mut view = HeadlessView::new();
        let raw = HeadlessView::raw_input(vec2(1000.0, 700.0), 1.0, 0.0, vec![]);
        view.run(raw, |ui| {
            show(&mut app, ui);
        });

        assert_eq!(app.ui.map.zoom, 14.0);
        assert_eq!(app.ui.map.navigator_zoom, 3.0);
    }

    /// A custom source may stop at zoom 0 (`maxZoom: 0` is accepted): drawing the map, the zoom
    /// commands, `map.setView` and Fit to Photos keep the view at 0 instead of panicking in `clamp`.
    #[test]
    fn a_source_with_no_zoom_past_zero_draws_and_zooms() {
        let mut app = LightcraftApp::new(lightcraft_engine::Session::new(), Services::default());
        app.session
            .execute(
                "map.tileSource",
                &json!({"id": "world", "urlTemplate": "https://tiles.test/{z}/{x}/{y}.png", "attribution": "© Test", "maxZoom": 0}),
            )
            .unwrap();
        app.ui.view = ViewMode::Map;
        app.ui.map.zoom = 5.0;
        let mut view = HeadlessView::new();
        let raw = HeadlessView::raw_input(vec2(1000.0, 700.0), 1.0, 0.0, vec![]);
        view.run(raw, |ui| show(&mut app, ui));
        for (id, p) in [("map.zoomIn", json!({})), ("map.zoomOut", json!({})), ("map.setView", json!({"zoom": 3})), ("map.fit", json!({}))] {
            command(&mut app, id, &p).unwrap().unwrap();
            assert_eq!(app.ui.map.zoom, 0.0, "{id}");
        }
    }

    /// A transport that serves a flat 256 × 256 PNG for every tile and records the URLs (never
    /// the internet).
    struct FakeTiles {
        urls: std::sync::Mutex<Vec<String>>,
        png: Vec<u8>,
        /// While set, requests wait, so a draw can't see a tile that arrives during it.
        hold: std::sync::atomic::AtomicBool,
    }

    impl lightcraft_engine::map::Transport for FakeTiles {
        fn get(
            &self,
            url: &str,
            _headers: &[(&'static str, String)],
            _max: usize,
            cancel: &std::sync::atomic::AtomicBool,
        ) -> Result<lightcraft_engine::map::HttpResponse, lightcraft_engine::map::TransportError> {
            while self.hold.load(std::sync::atomic::Ordering::Acquire) && !cancel.load(std::sync::atomic::Ordering::Acquire) {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            self.urls.lock().unwrap().push(url.to_string());
            Ok(lightcraft_engine::map::HttpResponse { status: 200, headers: vec![], body: self.png.clone() })
        }
    }

    fn fake_tiles() -> std::sync::Arc<FakeTiles> {
        use lightcraft_codecs::{EncodeImage, EncodeMeta, Samples, encode_png};
        let data: Vec<u8> = (0..256 * 256).flat_map(|_| [10u8, 120, 200, 255]).collect();
        let png = encode_png(&EncodeImage::new(256, 256, 4, Samples::U8(&data)), &EncodeMeta::default()).unwrap();
        std::sync::Arc::new(FakeTiles { urls: std::sync::Mutex::new(Vec::new()), png, hold: std::sync::atomic::AtomicBool::new(false) })
    }

    /// A session whose map uses `id` (a custom source, so tests don't share textures) served by
    /// the fake transport.
    fn session_with_fake_tiles(id: &str, fake: std::sync::Arc<FakeTiles>) -> lightcraft_engine::Session {
        use lightcraft_engine::map::{TileService, TileSource};
        let mut session = lightcraft_engine::Session::new();
        let source = TileSource::custom(Some(id), "https://tiles.test/{z}/{x}/{y}.png", Some("© Test tiles"), Some(19)).unwrap();
        session
            .execute(
                "map.tileSource",
                &json!({"id": id, "urlTemplate": "https://tiles.test/{z}/{x}/{y}.png", "attribution": "© Test tiles", "maxZoom": 19}),
            )
            .unwrap();
        session.map.set_service(TileService::with_transport(source, None, Some(fake)).with_activity(Some(session.activity.clone())));
        session
    }

    /// Draws `center` at `zoom` in a 512 × 512 map once and returns what was drawn.
    fn draw_once(session: &mut lightcraft_engine::Session, center: LatLon, zoom: f64) -> tiles::Drawn {
        let mut view = HeadlessView::new();
        let raw = HeadlessView::raw_input(vec2(600.0, 600.0), 1.0, 0.0, vec![]);
        let mut drawn = tiles::Drawn::default();
        view.run(raw, |ui| {
            let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(512.0, 512.0));
            drawn = tiles::draw(session, &ui.painter_at(rect), rect, center, zoom, 1);
        });
        drawn
    }

    fn wait_idle(session: &lightcraft_engine::Session) {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !session.map.service().is_some_and(|s| s.is_idle()) {
            assert!(std::time::Instant::now() < end, "the tile service never finished");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// Tiles come from the engine's tile service; one not loaded yet is drawn from a loaded
    /// ancestor (scaled) instead of a blank square.
    #[test]
    fn tiles_are_drawn_from_the_service_and_missing_ones_from_an_ancestor() {
        let fake = fake_tiles();
        let mut session = session_with_fake_tiles("ui-parent", fake.clone());
        let center = LatLon::new(48.8566, 2.3522).unwrap();
        // the transport is held during each draw that expects nothing loaded yet, so a tile can't
        // arrive mid-draw (the draw hands its tiles to the service before looking them up)
        fake.hold.store(true, std::sync::atomic::Ordering::Release);
        let first = draw_once(&mut session, center, 10.0);
        fake.hold.store(false, std::sync::atomic::Ordering::Release);
        assert!(first.missing > 0 && first.tiles == 0, "{first:?}");
        wait_idle(&session);
        let loaded = draw_once(&mut session, center, 10.0);
        assert!(loaded.tiles > 0 && loaded.missing == 0, "{loaded:?}");
        // two zooms in: none of those tiles is loaded yet, but their zoom-10 ancestors are
        fake.hold.store(true, std::sync::atomic::Ordering::Release);
        let deeper = draw_once(&mut session, center, 12.0);
        fake.hold.store(false, std::sync::atomic::Ordering::Release);
        assert!(deeper.from_parent > 0 && deeper.tiles == 0, "{deeper:?}");
        assert!(fake.urls.lock().unwrap().iter().all(|u| u.starts_with("https://tiles.test/")));
    }

    /// A view with more tiles than the service keeps decoded: the ones it let go of before they
    /// were drawn come from the arrival events, so none stays blank while the view doesn't change.
    #[test]
    fn tiles_evicted_before_they_were_drawn_are_still_drawn() {
        let fake = fake_tiles();
        let mut session = session_with_fake_tiles("ui-evicted", fake.clone());
        let center = LatLon::new(48.8566, 2.3522).unwrap();
        // one view across frames, as the app has: its textures keep what was drawn
        let mut view = HeadlessView::new();
        let mut draw = |session: &mut lightcraft_engine::Session| {
            let raw = HeadlessView::raw_input(vec2(600.0, 600.0), 1.0, 0.0, vec![]);
            let mut drawn = tiles::Drawn::default();
            view.run(raw, |ui| {
                // about 19 × 19 tiles: more than the service's MEMORY_TILES
                let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(4800.0, 4800.0));
                drawn = tiles::draw(session, &ui.painter_at(rect), rect, center, 10.0, 0);
            });
            drawn
        };
        let first = draw(&mut session);
        assert!(first.missing > lightcraft_engine::map::service::MEMORY_TILES, "{first:?}");
        wait_idle(&session);
        // a tile dropped before a frame took it is looked for again while in view (the map repaints
        // every 100 ms while one is missing)
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let mut loaded = draw(&mut session);
        while loaded.missing + loaded.from_parent > 0 && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(100));
            loaded = draw(&mut session);
        }
        assert_eq!(loaded.missing + loaded.from_parent, 0, "{loaded:?}");
    }

    /// The offline source draws a grey map and starts no tile service (no threads, no network).
    #[test]
    fn the_offline_source_starts_no_tile_service() {
        let mut session = lightcraft_engine::Session::new();
        session.execute("map.tileSource", &json!({"offline": true})).unwrap();
        let drawn = draw_once(&mut session, LatLon::new(0.0, 0.0).unwrap(), 3.0);
        assert!(drawn.offline);
        assert!(session.map.service().is_none());
        assert!(session.activity.list().is_empty());
    }

    /// A session the host didn't put online never fetches: the Map view in tests (and any
    /// session without `with_default_map_cache`) stays off the network.
    #[test]
    fn a_session_not_put_online_never_fetches() {
        let mut session = lightcraft_engine::Session::new();
        let drawn = draw_once(&mut session, LatLon::new(51.5, -0.12).unwrap(), 6.0);
        assert!(!drawn.offline && drawn.tiles == 0);
        assert!(session.map.service().is_some_and(|s| s.is_idle() && s.stats().requests == 0));
    }

    /// The Esri layers are not in the Map Style list without an ArcGIS API key (docs/map.md).
    #[test]
    fn the_map_style_list_has_no_esri_layer_without_a_key() {
        let session = lightcraft_engine::Session::new();
        let offered: Vec<String> = session.map.offered().iter().map(|s| s.label().to_string()).collect();
        assert_eq!(offered, vec!["OpenStreetMap", "OpenTopoMap", "Offline (no tiles)"]);
    }

    #[test]
    fn a_copy_under_the_legend_shows_less_of_its_pulse_than_one_partly_on_the_canvas() {
        let canvas = Rect::from_min_size(pos2(0.0, 0.0), vec2(700.0, 600.0));
        let legend = legend_box(canvas);
        let under_legend = pulse_shown(pos2(507.0, 460.0), canvas, &[legend]);
        let partly_off_canvas = pulse_shown(pos2(-5.0, 460.0), canvas, &[legend]);
        assert!(partly_off_canvas > under_legend, "{partly_off_canvas} vs {under_legend}");
        // a short canvas, where the legend and the filter bar overlap: a partly shown pulse still beats a clipped one
        let short = Rect::from_min_size(pos2(0.0, 0.0), vec2(700.0, 180.0));
        let covered = [filter_bar_box(short), legend_box(short)];
        let partly = pulse_shown(pos2(485.0, 53.0), short, &covered);
        let clipped = pulse_shown(pos2(-27.0, 53.0), short, &covered);
        assert!(partly > clipped, "{partly} vs {clipped}");
    }
}
