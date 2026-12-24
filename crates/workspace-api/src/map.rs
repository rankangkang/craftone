//! Map presentation and scoped requests. Coordinates in a drawing are relative to the canvas.
use crate::PhotoRef;
use crate::geometry::Rect;
use std::sync::Arc;

pub mod search;
pub use search::{PlaceNamesState, SearchHit, SearchIntent, SearchPin, SearchState};

/// The lowest zoom the map shows.
pub const MIN_ZOOM: f64 = 1.0;
/// The deepest zoom Fit to Photos goes (a single photo isn't shown at street level).
pub const FIT_MAX_ZOOM: f64 = 16.0;
/// How long the view must rest before Visible on Map narrows the filmstrip to it (seconds).
pub const AREA_SETTLE_S: f64 = 0.25;
pub const TOOLBAR_H: f32 = 36.0;
pub const FILTER_BAR_H: f32 = 50.0;

/// The lowest zoom for a source whose deepest is `max_zoom`: [`MIN_ZOOM`], or less for a custom
/// source with no tiles past zoom 0 (`clamp` panics when its minimum is above its maximum).
pub fn min_zoom(max_zoom: f64) -> f64 {
    MIN_ZOOM.min(max_zoom)
}

/// Top exclusion (including margin), bottom toolbar. Hidden navigation preference is retained.
pub fn heights(width: f32) -> [f32; 2] {
    if width >= 980.0 {
        [50.0, 36.0]
    } else if width >= 500.0 {
        [102.0, 72.0]
    } else if width >= 400.0 {
        [102.0, 144.0]
    } else {
        [180.0, 144.0]
    }
}

/// The legend's box: above the tile credit (which sits just above the toolbar and must stay visible).
pub fn legend_box(canvas: Rect) -> Rect {
    Rect::from_min_size(canvas.right() - 210.0, canvas.bottom() - heights(canvas.width())[1] - 30.0 - 124.0, 196.0, 124.0)
}

/// The top filter bar's box.
pub fn filter_bar_box(canvas: Rect) -> Rect {
    Rect::from_min_size(canvas.left() + 16.0, canvas.top() + 14.0, canvas.width() - 32.0, heights(canvas.width())[0] - 14.0)
}

/// The part of the map the filter bar and the toolbar leave free (where a hover card is placed).
pub fn card_free(canvas: Rect, filter_bar: bool) -> Rect {
    let [top, bottom] = heights(canvas.width());
    Rect::new(canvas.left(), canvas.top() + if filter_bar { top } else { 0.0 }, canvas.right(), canvas.bottom() - bottom)
}

/// Where the hover card of a pin drawn at `at` goes: above it, or below it when the room above is short
/// (the filter bar is over the top of the map), as long as the room below is there (`free`).
pub fn card_rect(at: Point, free: Rect) -> Rect {
    let above = Rect::from_center_size(at.x as f32, at.y as f32 - 34.0 - 60.0, 124.0, 96.0);
    let below = Rect::from_min_size(at.x as f32 - 62.0, at.y as f32 + 22.0, 124.0, 96.0);
    if above.top() >= free.top() || below.bottom() > free.bottom() { above } else { below }
}

/// How much of a pin's pulse (a box above its point) a user can see: the sample points of the box that
/// are on the canvas and under no overlay.
pub fn pulse_shown(at: Point, canvas: Rect, covered: &[Rect]) -> f32 {
    const N: usize = 8;
    let pulse = Rect::from_center_size(at.x as f32, at.y as f32 - 12.0, 32.0, 32.0);
    let step = pulse.width() / N as f32;
    let mut shown = 0;
    for i in 0..N {
        for j in 0..N {
            let x = pulse.left() + (i as f32 + 0.5) * step;
            let y = pulse.top() + (j as f32 + 0.5) * step;
            if canvas.contains(x, y) && !covered.iter().any(|c| c.contains(x, y)) {
                shown += 1;
            }
        }
    }
    shown as f32
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrackKey {
    pub library: u64,
    pub generation: u64,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}
#[derive(Clone, Debug, Default)]
pub struct TrackLines {
    pub lines: Vec<Vec<Point>>,
}
#[derive(Clone, Debug, Default)]
pub struct Drawing {
    pub lines: Arc<[TrackLines]>,
    pub active: Option<usize>,
    pub ticks: Vec<(PhotoRef, Point)>,
}
#[derive(Clone, Debug, Default)]
pub struct Track {
    pub index: usize,
    pub name: String,
    pub points: usize,
}
#[derive(Clone, Debug, Default)]
pub struct TrackMenu {
    pub key: TrackKey,
    pub loaded: bool,
    pub name: String,
    pub hover: String,
    pub tracks: Vec<Track>,
    pub count: usize,
    pub active: Option<usize>,
    pub offset: Option<String>,
    pub start: String,
    pub end: String,
    pub duration: f64,
    pub targets: usize,
    pub on_track: Option<usize>,
    pub can_tag: bool,
    pub more: usize,
    pub recent: Vec<RecentTrack>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecentTrack {
    pub path: String,
    pub name: String,
    pub available: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackAction {
    Load,
    Active(Option<usize>),
    Offset,
    AutoTag,
    Fit,
    Clear,
    LoadRecent(usize),
    ClearRecent,
}
#[derive(Clone, Copy, Debug)]
pub struct TrackRequest {
    pub key: TrackKey,
    pub action: TrackAction,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    Visible,
    Tagged,
    Untagged,
    #[default]
    None,
}
impl Filter {
    pub fn id(self) -> &'static str {
        match self {
            Self::Visible => "visible",
            Self::Tagged => "tagged",
            Self::Untagged => "untagged",
            Self::None => "none",
        }
    }

    /// The location filter's choices as the menus list them: (mode, label).
    pub const CHOICES: [(Self, &'static str); 4] =
        [(Self::Visible, "Visible On Map"), (Self::Tagged, "Tagged"), (Self::Untagged, "Untagged"), (Self::None, "None")];
}

/// Whether photo pins should be drawn, hit-tested and dragged.
pub fn pins_visible(filter: Filter, show_pins: bool) -> bool {
    filter != Filter::Untagged && show_pins
}

/// Plain latitude/longitude bounds (west > east across the antimeridian).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GeoArea {
    pub south: f64,
    pub north: f64,
    pub west: f64,
    pub east: f64,
}

impl GeoArea {
    pub fn contains(&self, lat: f64, lon: f64) -> bool {
        if !lat.is_finite() || !lon.is_finite() || lat < self.south || lat > self.north {
            return false;
        }
        let within = |lon: f64| if self.west <= self.east { lon >= self.west && lon <= self.east } else { lon >= self.west || lon <= self.east };
        within(lon) || (lon.abs() == 180.0 && within(-lon))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FilterCounts {
    pub visible: usize,
    pub tagged: usize,
    pub untagged: usize,
    pub all: usize,
}

impl FilterCounts {
    /// The order used by [`FilterBar::counts`].
    pub fn as_array(self) -> [usize; 4] {
        [self.visible, self.tagged, self.untagged, self.all]
    }
}

/// Location-filter counts and the state Visible on Map is following.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LocationFilterState {
    pub filter: Filter,
    pub counts: FilterCounts,
    pub center: [f64; 2],
    pub area: Option<GeoArea>,
    pub settled: bool,
    pub count_ms: f64,
}

impl LocationFilterState {
    pub fn filter_bar(&self) -> FilterBar {
        FilterBar { filter: self.filter, counts: self.counts.as_array(), center: self.center }
    }
}

/// What Visible on Map should do after comparing the view with the settled area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AreaFollow {
    Idle,
    Wait(f64),
    Apply,
}

/// Pure settle rule: a command's view applies at once, a pan waits until the view rests.
pub fn follow_area(
    filter: Filter,
    applied: Option<GeoArea>,
    seen: Option<(GeoArea, f64)>,
    area: GeoArea,
    now: f64,
) -> (Option<(GeoArea, f64)>, AreaFollow) {
    if filter != Filter::Visible {
        return (seen, AreaFollow::Idle);
    }
    let since = match seen {
        Some((old, at)) if old == area => at,
        _ => now,
    };
    let seen = Some((area, since));
    if applied == Some(area) {
        return (seen, AreaFollow::Idle);
    }
    let wait = AREA_SETTLE_S - (now - since);
    if applied.is_none() || wait <= 0.0 { (seen, AreaFollow::Apply) } else { (seen, AreaFollow::Wait(wait.clamp(0.001, AREA_SETTLE_S))) }
}
#[derive(Clone, Debug)]
pub struct Source {
    pub id: String,
    pub label: String,
}
pub struct Controls {
    pub library: u64,
    pub current: String,
    pub sources: Vec<Source>,
    pub max_zoom: f64,
    pub min_zoom: f64,
    pub credit: String,
    pub track: Arc<TrackMenu>,
    pub can_load: bool,
}
pub struct FilterBar {
    pub filter: Filter,
    pub counts: [usize; 4],
    pub center: [f64; 2],
}
pub struct BarState {
    pub zoom: f64,
    pub show_pins: bool,
    pub locked: bool,
    pub toolbar_hidden: Vec<String>,
}
#[derive(Clone, Debug)]
pub enum Action {
    Source(String),
    Track(TrackAction),
    FitPhotos,
}
pub struct RemoveGps {
    pub library: u64,
    pub ids: Vec<PhotoRef>,
}

/// Maximum nesting depth of location folders (the engine's own limit).
pub const MAX_DEPTH: usize = 16;

#[derive(Clone, Debug, Default)]
pub struct Location {
    pub id: u64,
    pub name: String,
    pub private: bool,
    pub count: usize,
    pub selected: bool,
    pub folder: Option<u64>,
    pub radius: f64,
}
#[derive(Clone, Debug, Default)]
pub struct LocationFolder {
    pub id: u64,
    pub name: String,
    pub parent: Option<u64>,
    pub open: bool,
    pub count: usize,
    pub all_selected: bool,
}
#[derive(Clone, Debug, Default)]
pub struct Locations {
    pub library: u64,
    pub revision: u64,
    pub rows: Vec<Location>,
    pub folders: Vec<LocationFolder>,
    pub incomplete: bool,
    pub writable: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub enum LocationAction {
    New,
    NewFolder(Option<u64>),
    GoTo,
    Select(bool),
    Rename(String),
    Private(bool),
    Remove,
    FolderOpen(bool),
    FolderSelect(bool),
    FolderRename(String),
    FolderRemove,
    MoveLocation(Option<u64>),
    MoveFolder(Option<u64>),
    SetRadius(String),
    DropPhotos,
    ConfirmList,
}
#[derive(Clone, Debug)]
pub struct LocationRequest {
    pub library: u64,
    pub revision: u64,
    pub id: u64,
    pub action: LocationAction,
}
#[derive(Clone, Debug, Default)]
pub struct LocationState {
    pub active: Option<u64>,
    pub active_folder: Option<u64>,
    pub renaming: Option<(u64, String)>,
    pub renaming_folder: Option<(u64, String)>,
    pub confirm_delete: Option<u64>,
    pub confirm_delete_folder: Option<u64>,
    pub editing_radius: Option<(u64, String)>,
    pub radius_typed: bool,
    pub radius_unit: String,
    pub said: Option<String>,
    /// Photos are being dragged from the filmstrip/grid: a location row can take them.
    pub carrying: bool,
}

/// A geographic view requested by a surface. Projection is resolved by the runtime.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct View {
    pub center: [f64; 2],
    pub zoom: f64,
    pub size: [f64; 2],
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SetView {
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub zoom: Option<f64>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Navigation {
    Pan(Point),
    Zoom { anchor: Point, zoom: f64 },
    Offset { delta: Point, zoom: f64 },
}
#[derive(Clone, Debug)]
pub struct Pin {
    pub ids: Arc<[u64]>,
    pub center: Point,
    pub position: [f64; 2],
}
#[derive(Clone, Debug)]
pub struct Pins {
    pub library: u64,
    pub rows: Arc<[Pin]>,
    pub selected: Arc<[usize]>,
    pub with_gps: usize,
    pub without_gps: usize,
    pub cluster_ms: f64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    Centre,
    Radius,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LocationMove {
    pub id: u64,
    pub handle: Handle,
    pub at: Point,
}
#[derive(Clone, Debug)]
pub struct Circle {
    pub id: u64,
    pub name: String,
    pub private: bool,
    pub center: Point,
    pub radius: f32,
    pub position: [f64; 2],
    pub radius_m: f64,
    pub active: bool,
}
#[derive(Clone, Debug)]
pub struct Circles {
    pub library: u64,
    pub revision: u64,
    pub rows: Vec<Circle>,
}
#[derive(Clone, Debug)]
pub struct Card {
    pub photo: PhotoRef,
    pub position: Point,
    pub name: String,
    pub captured: Option<String>,
}
#[derive(Clone, Debug)]
pub enum Operation {
    Select { ids: Arc<[u64]>, add: bool },
    Place { ids: Arc<[u64]>, view: View, at: Point },
    MoveLocation { revision: u64, movement: LocationMove, view: View },
    NewLocation { name: String, center: [f64; 2], folder: Option<u64> },
}
#[derive(Clone, Debug)]
pub struct Request {
    pub library: u64,
    pub operation: Operation,
}
/// An opaque decoded tile version. Source URLs and engine objects stay in the runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TileRef {
    pub library: u64,
    pub source: u64,
    pub serial: u64,
    pub tile: [u32; 3],
}
#[derive(Clone, Copy, Debug)]
pub struct Tile {
    pub image: Option<TileRef>,
    pub rect: [f32; 4],
    pub uv: [f32; 4],
    pub parent: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TileStatus {
    Online,
    Offline,
    Unsupported,
}
#[derive(Clone, Debug)]
pub struct TilePlan {
    pub status: TileStatus,
    pub tiles: Vec<Tile>,
    pub repaint_ms: Option<u64>,
}
pub struct TilePixels<'a> {
    pub size: [usize; 2],
    pub rgba: &'a [u8],
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TilesDrawn {
    pub tiles: usize,
    pub from_parent: usize,
    pub missing: usize,
    pub offline: bool,
}

/// A pin or cluster as drawn: its photos, how many are selected, its screen point and position.
#[derive(Clone, Debug, PartialEq)]
pub struct PinSnapshot {
    pub cluster: usize,
    pub ids: Arc<[u64]>,
    pub selected: usize,
    pub at: Point,
    pub position: [f64; 2],
}

/// A hover thumbnail card: the shown photo, its cluster position and its screen geometry.
#[derive(Clone, Debug, PartialEq)]
pub struct Thumbnail {
    pub photo: PhotoRef,
    pub at: Point,
    pub count: usize,
    pub index: usize,
    pub card: Rect,
    pub keep: Rect,
}

/// Photos carried over the map and where they would land.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DropPreview {
    pub count: usize,
    pub at: Point,
    pub position: [f64; 2],
}

/// A single photo's pin being dragged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MovingPin {
    pub id: u64,
    pub at: Point,
}

/// A saved location's handle being dragged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LocationDragState {
    pub id: u64,
    pub handle: Handle,
    pub at: Point,
}

/// The hover card shown over a pin: its photos, the one shown, where it is and the area that keeps
/// it open while the pointer travels from the pin to its buttons.
#[derive(Clone, Debug, PartialEq)]
pub struct HoverCard {
    pub ids: Vec<u64>,
    pub index: usize,
    pub at: Point,
    pub keep: Rect,
    pub held: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HoverCardInput {
    pub hovered: Option<Vec<u64>>,
    pub hovered_at: Option<Point>,
    pub focused: Option<(Vec<u64>, Point)>,
    pub loupe_shown: Option<u64>,
    pub card_step: i64,
    pub hidden: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HoverCardOutput {
    pub card: Option<HoverCard>,
    pub closed: bool,
}

/// Resolve the hover card of this frame without painting or touching host state.
pub fn resolve_hover_card(
    current: Option<&HoverCard>,
    pins: &[PinSnapshot],
    canvas: Rect,
    filter_bar: bool,
    pointer: Option<Point>,
    input: &HoverCardInput,
) -> HoverCardOutput {
    let focused_ids = input.focused.as_ref().map(|(ids, _)| ids.clone());
    let focused = input.focused.clone().filter(|(ids, _)| input.loupe_shown.is_none_or(|shown| !ids.contains(&shown)));
    let (pointer_card, focus_card) = match &input.hovered {
        Some(ids) => (input.hovered_at.map(|at| (ids.clone(), at)), None),
        None => (None, focused),
    };
    let kept = current.filter(|card| card.held || pointer.is_some_and(|p| card.keep.contains(p.x as f32, p.y as f32))).and_then(|card| {
        pins.iter().filter(|pin| pin.ids.as_ref() == card.ids.as_slice()).map(|pin| (card.ids.clone(), pin.at)).reduce(|a, b| {
            let da = (b.1.x - card.at.x).powi(2) + (b.1.y - card.at.y).powi(2);
            let db = (a.1.x - card.at.x).powi(2) + (a.1.y - card.at.y).powi(2);
            if da < db { b } else { a }
        })
    });
    let had_card = current.is_some();
    let held_card = current.filter(|card| card.held && input.hidden).cloned();
    let free = card_free(canvas, filter_bar);
    let card = pointer_card.or(kept).or(focus_card).filter(|_| !input.hidden).map(|(ids, at)| {
        let same = current.filter(|card| card.ids == ids);
        let (index, held) = same.map_or((0, false), |card| (card.index, card.held));
        let own = focused_ids.as_ref() == Some(&ids);
        let n = i64::try_from(ids.len()).unwrap_or(1).max(1);
        let index = usize::try_from((i64::try_from(index).unwrap_or(0) + if own { input.card_step } else { 0 }).rem_euclid(n)).unwrap_or(0);
        let card = card_rect(at, free);
        let keep = card.union(Rect::from_center_size(at.x as f32, at.y as f32, 24.0, 24.0));
        HoverCard { ids, index, at, keep, held }
    });
    let card = card.or(held_card);
    HoverCardOutput { closed: had_card && card.is_none(), card }
}

/// A choice in a pin/map context menu.
#[derive(Clone, Debug, PartialEq)]
pub enum PinMenuAction {
    AddGps { lat: f64, lon: f64 },
    PasteCoordinates,
    CopyCoordinates { photo: u64 },
    CreateAlbum { ids: Arc<[u64]> },
    RemoveGps { ids: Arc<[u64]> },
}

/// What the map context menu is for: a pin's photos (empty for the empty map), its position and
/// the enabled states the host supplied.
#[derive(Clone, Debug, PartialEq)]
pub struct PinMenuContext {
    pub ids: Arc<[u64]>,
    pub lat: f64,
    pub lon: f64,
    pub selected: bool,
    pub copied: bool,
}

/// Typed gestures on the map canvas before they become scoped requests or view changes.
#[derive(Clone, Debug, PartialEq)]
pub enum CanvasIntent {
    Pan { delta: Point },
    Zoom { anchor: Point, zoom: f64 },
    Wheel { anchor: Point, delta: f64 },
    DoubleClick { photo: Option<u64> },
    ZoomTo { position: [f64; 2], zoom: f64 },
    BoxZoom { a: Point, b: Point },
    FitPhotos,
    Select { library: u64, ids: Arc<[u64]>, add: bool },
    OpenDetail { library: u64, photo: u64 },
    Place { library: u64, ids: Arc<[u64]>, view: View, at: Point },
    MovePin { library: u64, id: u64, view: View, at: Point },
}

/// Everything `map.state` reports from the last drawn frame, without engine objects.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapSnapshot {
    pub shown: bool,
    pub filmstrip: bool,
    pub canvas: Option<Rect>,
    pub view: View,
    pub pins: Vec<PinSnapshot>,
    pub cluster_ms: f64,
    pub with_gps: usize,
    pub without_gps: usize,
    pub lock_markers: bool,
    pub show_pins: bool,
    pub show_locations: bool,
    pub moving_pin: Option<MovingPin>,
    pub hovered: Option<Arc<[u64]>>,
    pub drop: Option<DropPreview>,
    pub location_filter: LocationFilterState,
    pub active_location: Option<u64>,
    pub location_drag: Option<LocationDragState>,
    pub search: SearchState,
    pub search_pin_at: Option<Point>,
    pub hover_photo: Option<u64>,
    pub hover_card: Option<HoverCard>,
    pub strip_hover: Option<(u64, Point)>,
}

/// A canvas/search/filter/pin action carrying the library generation it belongs to.
#[derive(Clone, Debug, PartialEq)]
pub struct Intent {
    pub library: u64,
    pub action: IntentAction,
}

#[derive(Clone, Debug, PartialEq)]
pub enum IntentAction {
    Select { ids: Arc<[u64]>, add: bool },
    OpenDetail { photo: u64 },
    Place { ids: Arc<[u64]>, view: View, at: Point },
    RemoveGps { ids: Arc<[u64]> },
    AddGps { ids: Option<Arc<[u64]>>, lat: f64, lon: f64 },
    PasteCoordinates { ids: Option<Arc<[u64]>> },
    CopyCoordinates { photo: u64 },
    CreateAlbum { ids: Arc<[u64]> },
    FitPhotos,
    SetView(SetView),
    ZoomStep(i32),
    LocationFilter(Filter),
    LockMarkers(Option<bool>),
    ShowPins(Option<bool>),
    Find(String),
    OpenSettings,
    DownloadPlaceNames,
    GoTo { hit: SearchHit, max_zoom: f64 },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_area_applies_at_once_and_pans_only_after_the_settle_time() {
        let area = GeoArea { south: 1.0, north: 2.0, west: 3.0, east: 4.0 };
        let (seen, first) = follow_area(Filter::Visible, None, None, area, 10.0);
        assert_eq!(first, AreaFollow::Apply);
        assert_eq!(seen, Some((area, 10.0)));
        let moved = GeoArea { south: 2.0, ..area };
        let (seen_moved, waiting) = follow_area(Filter::Visible, Some(area), seen, moved, 10.1);
        assert!(matches!(waiting, AreaFollow::Wait(wait) if wait > 0.0 && wait <= AREA_SETTLE_S));
        let (_, ready) = follow_area(Filter::Visible, Some(area), seen_moved, moved, 10.1 + AREA_SETTLE_S);
        assert_eq!(ready, AreaFollow::Apply);
        assert_eq!(follow_area(Filter::Tagged, None, None, area, 0.0).1, AreaFollow::Idle);
    }

    #[test]
    fn hover_card_keeps_the_cluster_while_the_pointer_crosses_to_its_card_and_steps() {
        let canvas = Rect::new(0.0, 0.0, 800.0, 600.0);
        let pin = PinSnapshot { cluster: 0, ids: Arc::from([1, 2, 3]), selected: 0, at: Point { x: 400.0, y: 300.0 }, position: [48.0, 2.0] };
        let input = HoverCardInput {
            hovered: Some(pin.ids.to_vec()),
            hovered_at: Some(pin.at),
            focused: Some((pin.ids.to_vec(), pin.at)),
            card_step: 1,
            ..Default::default()
        };
        let pins = std::slice::from_ref(&pin);
        let first = resolve_hover_card(None, pins, canvas, true, Some(pin.at), &input).card.expect("hovered card");
        assert_eq!((first.index, first.ids.len()), (1, 3));
        let kept = resolve_hover_card(
            Some(&first),
            pins,
            canvas,
            true,
            Some(Point { x: first.keep.center_x() as f64, y: first.keep.center_y() as f64 }),
            &HoverCardInput::default(),
        );
        assert_eq!(kept.card.expect("kept").index, 1);
        assert!(resolve_hover_card(Some(&first), pins, canvas, true, None, &HoverCardInput { hidden: true, ..Default::default() }).card.is_none());
        let held = HoverCard { held: true, ..first };
        let hidden = resolve_hover_card(Some(&held), pins, canvas, true, None, &HoverCardInput { hidden: true, ..Default::default() });
        assert!(hidden.card.is_some() && hidden.card.as_ref().is_some_and(|card| card.held));
    }

    #[test]
    fn zoom_and_overlay_geometry_follow_the_shrinking_canvas() {
        let canvas = Rect::new(0.0, 0.0, 1000.0, 600.0);
        assert_eq!(heights(1000.0), [50.0, 36.0]);
        assert_eq!(filter_bar_box(canvas).bottom(), 50.0);
        assert!(heights(450.0)[1] > heights(1000.0)[1]);
        let free = card_free(canvas, true);
        assert_eq!(free.top(), FILTER_BAR_H);
        for (width, top, bottom) in [(600.0, 102.0, 72.0), (450.0, 102.0, 144.0), (350.0, 180.0, 144.0)] {
            let narrow = Rect::new(0.0, 0.0, width, 600.0);
            assert_eq!(filter_bar_box(narrow).bottom(), top);
            let free = card_free(narrow, true);
            assert_eq!(free.top(), top);
            assert_eq!(free.bottom(), narrow.bottom() - bottom);
        }
        let pulse = pulse_shown(Point { x: 500.0, y: 300.0 }, canvas, &[]);
        assert!(pulse > 0.0);
    }
}
