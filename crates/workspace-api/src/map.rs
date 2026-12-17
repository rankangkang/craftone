//! Map presentation and scoped requests. Coordinates in a drawing are relative to the canvas.
use crate::PhotoRef;
use std::sync::Arc;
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
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub center: [f64; 2],
    pub zoom: f64,
    pub size: [f64; 2],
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
