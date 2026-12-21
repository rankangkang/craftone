//! The Map view's search field (top right): typed coordinates, or a place from the offline place
//! names (`map.search`). This host adapter owns the session query and maps the shared search
//! surface's intents to runtime results and registered commands.

use egui::{Painter, Pos2, Rect};
use lightcraft_workspace_api::map as v;
use lightcraft_workspace_runtime::map_view as runtime;
use lightcraft_workspace_ui::map_view as view;

use crate::LightcraftApp;
use crate::state::MapUi;
use crate::theme::Tokens;

/// A search result: what the list shows, and where it is.
pub use lightcraft_workspace_api::map::SearchHit as Hit;

/// What `query` finds: one hit for coordinates, else the places (best first). Blank: nothing.
pub fn hits(app: &mut LightcraftApp, query: &str) -> Result<Vec<Hit>, String> {
    runtime::search(app.runtime_mut().session_mut(), query)
        .map_err(|e| if e == runtime::NO_SEARCH_MATCH { crate::i18n::tr("No place or coordinates match this.").to_string() } else { e })
}

/// Centre the map on `hit` and pin it (`map.find`).
pub fn go_to(m: &mut MapUi, hit: Hit, max_zoom: f64) {
    let mut current = v::View { center: [m.center_lat, m.center_lon], zoom: m.zoom, size: [1000.0, 700.0] };
    runtime::go_to(&mut current, &hit, max_zoom);
    m.center_lat = current.center[0];
    m.center_lon = current.center[1];
    m.zoom = current.zoom;
    m.fitted = true;
    m.search_hits.clear();
    m.search_error = None;
    m.search_pin = Some(hit);
}

fn search_state(m: &MapUi, place_names: v::PlaceNamesState) -> v::SearchState {
    v::SearchState { query: m.search.clone(), hits: m.search_hits.clone(), error: m.search_error.clone(), pin: m.search_pin.clone(), place_names }
}

/// The field and its open list, which photos carried over the map aren't dropped on.
pub fn area(canvas: Rect, m: &MapUi, top: f32) -> Option<Rect> {
    v::search::area(super::api_rect(canvas), &search_state(m, v::PlaceNamesState::default()), top, m.legend_open).map(super::host_rect)
}

/// The search field at the canvas's top right (under the filter bar when it is shown), with the
/// places found listed under it. Returns the hit picked (Return takes the first).
pub fn field(app: &mut LightcraftApp, ui: &mut egui::Ui, canvas: Rect, m: &mut MapUi, top: f32) -> Option<Hit> {
    let place_names =
        v::PlaceNamesState { downloading: app.runtime().session().place_names.downloading(), can_download: !cfg!(target_arch = "wasm32") };
    let mut state = search_state(m, place_names);
    let before = state.clone();
    let intents = view::search_field(ui, canvas, top, m.legend_open, &mut state, &super::map_labels(ui.ctx()));
    let repaint = !intents.is_empty();
    let mut picked = None;
    for intent in intents {
        match intent {
            v::SearchIntent::QueryChanged(query) => {
                state.query = query;
                match hits(app, &state.query) {
                    Ok(found) => {
                        state.hits = found;
                        state.error = None;
                    }
                    Err(e) => {
                        state.hits.clear();
                        state.error = Some(e);
                    }
                }
            }
            v::SearchIntent::Submit(query) => {
                state.query = query;
                match hits(app, &state.query) {
                    Ok(found) => {
                        state.error = None;
                        picked = found.first().cloned();
                        state.hits = found;
                    }
                    Err(e) => {
                        state.hits.clear();
                        state.error = Some(e);
                    }
                }
            }
            v::SearchIntent::Choose(hit) => picked = Some(hit),
            v::SearchIntent::Dismiss => state.dismiss(),
            v::SearchIntent::Clear => state.clear(),
            v::SearchIntent::DownloadPlaceNames => {
                if let Err(e) = app.run("metadata.downloadPlaceNames", serde_json::json!({})) {
                    app.toast(ui.ctx(), e);
                }
            }
        }
    }
    let changed = state != before;
    m.search = state.query;
    m.search_hits = state.hits;
    m.search_error = state.error;
    m.search_pin = state.pin;
    if changed || repaint {
        ui.ctx().request_repaint();
    }
    picked
}

/// The search pin for a screen reader: an image named for the place, in a polite live region, so a jump
/// to a place is read out where the focus is.
pub fn describe_pin(ui: &egui::Ui, at: Pos2, hit: &Hit) {
    view::describe_search_pin(ui, at, hit, &super::map_labels(ui.ctx()));
}

/// The search pin: the accent colour, so it can't be taken for a photo's.
pub fn draw_pin(p: &Painter, t: &Tokens, at: Pos2) {
    view::draw_search_pin(p, t, at);
}
