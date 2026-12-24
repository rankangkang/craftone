//! Map search state, pure field/result geometry and typed UI intents.

use super::Point;
use crate::geometry::Rect;

pub const WIDTH: f32 = 260.0;
pub const ROW_H: f32 = 24.0;
pub const FIELD_H: f32 = 28.0;
/// Places requested from `map.search` when a name is looked up.
pub const LIMIT: u64 = 8;

/// A search result: what the list shows, and where it is.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchHit {
    pub label: String,
    pub lat: f64,
    pub lon: f64,
    /// A place (a town): shown less close than a typed position.
    pub place: bool,
}

impl SearchHit {
    /// The zoom the map shows it at.
    pub fn zoom(&self, max_zoom: f64) -> f64 {
        (if self.place { 11.0 } else { 15.0_f64 }).min(max_zoom)
    }
}

/// Offline place-name download state shown under a search that needs names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlaceNamesState {
    pub downloading: bool,
    pub can_download: bool,
}

/// The Map search field, its open result list and the search pin.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SearchState {
    pub query: String,
    pub hits: Vec<SearchHit>,
    pub error: Option<String>,
    pub pin: Option<SearchHit>,
    pub place_names: PlaceNamesState,
}

impl SearchState {
    pub fn is_open(&self) -> bool {
        !self.hits.is_empty() || self.error.is_some()
    }

    pub fn needs_names(&self) -> bool {
        self.error.as_deref().is_some_and(needs_names)
    }

    /// Close the result list while keeping the query and any search pin.
    pub fn dismiss(&mut self) {
        self.hits.clear();
        self.error = None;
    }

    /// Escape: forget the query, the list and the pin.
    pub fn clear(&mut self) {
        self.query.clear();
        self.pin = None;
        self.dismiss();
    }
}

/// What the search surface asks the host/runtime to do.
#[derive(Clone, Debug, PartialEq)]
pub enum SearchIntent {
    QueryChanged(String),
    Submit(String),
    Choose(SearchHit),
    Dismiss,
    Clear,
    DownloadPlaceNames,
}

/// The search pin as drawn in the canvas.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchPin {
    pub hit: SearchHit,
    pub at: Point,
}

/// The engine refused a name search because the place names aren't downloaded.
pub fn needs_names(error: &str) -> bool {
    error.contains("download the place names")
}

/// Where the field goes: the canvas's top right, `top` points down; `None` when the canvas is too narrow.
pub fn origin(canvas: Rect, top: f32) -> Option<Point> {
    let x = f64::from(canvas.right() - 16.0 - WIDTH);
    let y = f64::from(canvas.top() + top + 6.0);
    (x >= f64::from(canvas.left() + 16.0)).then_some(Point { x, y })
}

/// How many rows fit between the field and the bottom toolbar, or the legend when it is open and
/// at the list's edge (at least one).
pub fn fit(canvas: Rect, at: Point, legend_open: bool) -> usize {
    let bottom = if legend_open { f64::from(super::legend_box(canvas).top()) } else { f64::from(canvas.bottom() - super::TOOLBAR_H) };
    ((bottom - at.y - 34.0) / f64::from(ROW_H)).floor().max(1.0) as usize
}

/// The list under the field: the places found that fit, or the reason (with the download button, three rows).
pub fn list_rect(canvas: Rect, at: Point, state: &SearchState, legend_open: bool) -> Rect {
    let rows = match &state.error {
        Some(e) if needs_names(e) => 3,
        Some(_) => 1,
        None => state.hits.len().min(fit(canvas, at, legend_open)),
    };
    Rect::from_min_size(at.x as f32, at.y as f32 + 30.0, WIDTH, ROW_H * rows as f32 + 4.0)
}

/// The field and its open list, which photos carried over the map aren't dropped on.
pub fn area(canvas: Rect, state: &SearchState, top: f32, legend_open: bool) -> Option<Rect> {
    let at = origin(canvas, top)?;
    let field = Rect::from_min_size(at.x as f32, at.y as f32, WIDTH, FIELD_H);
    Some(if state.is_open() { field.union(list_rect(canvas, at, state, legend_open)) } else { field })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_layout_stays_inside_the_canvas_and_uses_the_available_rows() {
        let canvas = Rect::new(0.0, 0.0, 1000.0, 700.0);
        let at = origin(canvas, 0.0).expect("wide canvas holds the field");
        assert!(at.x < 1000.0 && at.y == 6.0);
        assert_eq!(origin(Rect::new(0.0, 0.0, 280.0, 700.0), 0.0), None);

        let state = SearchState {
            hits: (0..12).map(|i| SearchHit { label: format!("Place {i}"), lat: i as f64, lon: 0.0, place: true }).collect(),
            ..Default::default()
        };
        let listed = list_rect(canvas, at, &state, false);
        assert!(fit(canvas, at, false) >= 1);
        assert!(listed.bottom() <= canvas.bottom() - super::super::TOOLBAR_H);
        let covered = area(canvas, &state, 0.0, false).expect("field area");
        assert!(covered.contains(listed.min_x, listed.max_y));
    }

    #[test]
    fn search_hits_and_names_hint_keep_typed_intent_semantics() {
        let place = SearchHit { label: "Paris, France".into(), lat: 48.8566, lon: 2.3522, place: true };
        let coordinate = SearchHit { label: "48.85660, 2.35220".into(), lat: 48.8566, lon: 2.3522, place: false };
        assert_eq!(place.zoom(19.0), 11.0);
        assert_eq!(coordinate.zoom(19.0), 15.0);
        assert_eq!(place.zoom(8.0), 8.0);

        let mut state = SearchState { error: Some("download the place names first".into()), ..Default::default() };
        assert!(state.needs_names());
        assert!(state.is_open());
        state.dismiss();
        assert!(!state.is_open());
        let mut state = SearchState { query: "x".into(), pin: Some(place), error: Some("bad".into()), ..Default::default() };
        state.clear();
        assert!(state.query.is_empty() && state.pin.is_none() && state.error.is_none());
    }
}
