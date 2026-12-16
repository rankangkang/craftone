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
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackAction {
    Load,
    Active(Option<usize>),
    Offset,
    AutoTag,
    Fit,
    Clear,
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

#[derive(Clone, Debug)]
pub struct Location {
    pub id: u64,
    pub name: String,
    pub private: bool,
    pub count: usize,
    pub selected: bool,
}
#[derive(Clone, Debug, Default)]
pub struct Locations {
    pub library: u64,
    pub revision: u64,
    pub rows: Vec<Location>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum LocationAction {
    New,
    GoTo,
    Select(bool),
    Rename(String),
    Private(bool),
    Remove,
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
    pub renaming: Option<(u64, String)>,
    pub confirm_delete: Option<u64>,
}
