//! Settings › Map: tile sources, the custom server draft, tile cache and the ArcGIS API key.
//!
//! The host measures and deletes the tile cache, opens documentation links and writes the key file.

use egui::{RichText, Ui};
use lightcraft_workspace_api::settings::{MAX_ZOOM_ERROR, MapAction, MapCustomSource, MapSettings, parse_max_zoom};

use crate::labels::Labels;
use crate::registry;
use crate::text_field::{Ending, TextField};
use crate::theme::Tokens;

use super::PageChrome;
use super::controls::{self, button, field, heading, hint, row};

pub const KEYS: &[&str] = &[
    "Map tiles",
    "Tile source",
    "OpenStreetMap",
    "OpenTopoMap",
    "Esri Streets",
    "Esri Outdoor (topographic)",
    "Offline (no tiles)",
    "Custom tile server",
    "URL template",
    "Attribution",
    "© the provider",
    "Max zoom",
    "Apply",
    "Max zoom is a whole number from 0 to 24",
    "A tile server sees which tiles you look at (so roughly which places), your IP address and Craftone's name and version; nothing else leaves the machine. Offline fetches nothing. A custom server's address may carry your own key, on your own responsibility.",
    "Tile cache",
    "{size} MB, {n} tiles",
    "Measuring…",
    "Delete Cached Tiles",
    "About map tiles and privacy (docs/map.md)",
    "Esri map layers",
    "The Esri Streets and Esri Outdoor map styles need your own ArcGIS Location Platform API key. A free account gives a monthly tile allowance; tiles count against your key. Esri's server then sees which places you look at.",
    "Status",
    "A key is set",
    "No key: the Esri styles are not offered",
    "ArcGIS API key",
    "Paste a new key to replace it",
    "Paste your key",
    "Remove Key",
    "Get a free key at location.arcgis.com",
    "Give the key only the static basemap tiles privilege. It is kept in Craftone's settings folder (map-keys.json), never in your library, and sent only to Esri's tile server. Choose the style in the Map view's Map Style list.",
];

fn custom_field(ui: &mut Ui, labels: &Labels, chrome: PageChrome, id: &str, text: &mut String, hint_text: &str, width: f32) -> Ending {
    let shown = field(ui, TextField::singleline(id, text).hint(hint_text).width(width), controls::opts(ui, labels, chrome));
    shown.ending.unwrap_or(Ending::Away)
}

/// Draw the Map tab and return its typed actions. `draft` keeps the custom-server fields between
/// frames; the API-key draft stays in `settings:esriKeyDraft` temporary memory.
pub fn show(
    ui: &mut Ui,
    t: &Tokens,
    labels: &Labels,
    chrome: PageChrome,
    state: &mut MapSettings,
    draft: &mut lightcraft_workspace_api::settings::MapDraft,
) -> Vec<MapAction> {
    let mut actions = Vec::new();
    if !draft.seeded && controls::live(ui) {
        if let Some(MapCustomSource { url_template, attribution, max_zoom }) = &state.custom_source {
            draft.template = url_template.clone();
            draft.attribution = attribution.clone();
            draft.max_zoom = max_zoom.to_string();
        }
        draft.seeded = true;
    }

    heading(ui, t, "Map tiles", labels.text("Map tiles"));
    let mut chosen: Option<String> = None;
    row(ui, t, labels.text("Tile source"), |ui| {
        ui.horizontal_wrapped(|ui| {
            for source in &state.sources {
                let response = ui.radio(source.id == state.current_id, labels.text(&source.label));
                if controls::live(ui) {
                    registry::register(ui, format!("settings:mapSource:{}", source.id), response.rect);
                }
                if response.clicked() && source.id != state.current_id && controls::live(ui) && ui.is_enabled() {
                    chosen = Some(source.id.clone());
                }
            }
            let response = ui.radio(state.custom, labels.text("Custom tile server"));
            if controls::live(ui) {
                registry::register(ui, "settings:mapSource:custom", response.rect);
            }
        });
    });
    if let Some(source) = chosen {
        state.current_id.clone_from(&source);
        state.custom = false;
        actions.push(MapAction::SelectSource(source));
    }

    let mut apply = false;
    row(ui, t, labels.text("URL template"), |ui| {
        apply |= custom_field(ui, labels, chrome, "field:mapTemplate", &mut draft.template, "https://…/{z}/{x}/{y}.png", 320.0) == Ending::Return;
    });
    row(ui, t, labels.text("Attribution"), |ui| {
        apply |=
            custom_field(ui, labels, chrome, "field:mapAttribution", &mut draft.attribution, labels.text("© the provider"), 320.0) == Ending::Return;
    });
    row(ui, t, labels.text("Max zoom"), |ui| {
        apply |= custom_field(ui, labels, chrome, "field:mapMaxZoom", &mut draft.max_zoom, "18", 60.0) == Ending::Return;
        apply |= button(ui, "mapCustomApply", labels.text("Apply"), !draft.template.trim().is_empty());
    });
    if apply && controls::live(ui) && ui.is_enabled() && !draft.template.trim().is_empty() {
        if parse_max_zoom(&draft.max_zoom).is_err() {
            draft.error = Some(labels.text(MAX_ZOOM_ERROR).to_owned());
        } else {
            actions.push(MapAction::ApplyCustom {
                url_template: draft.template.trim().to_owned(),
                attribution: draft.attribution.trim().to_owned(),
                max_zoom: draft.max_zoom.trim().to_owned(),
            });
        }
    }
    if let Some(error) = &draft.error {
        let response = ui.label(RichText::new(error).size(11.5).color(t.caution));
        if controls::live(ui) {
            registry::register(ui, "settings:mapError", response.rect);
        }
    }
    hint(
        ui,
        t,
        labels.text(
            "A tile server sees which tiles you look at (so roughly which places), your IP address and Craftone's name and version; nothing else leaves the machine. Offline fetches nothing. A custom server's address may carry your own key, on your own responsibility.",
        ),
    );

    row(ui, t, labels.text("Tile cache"), |ui| {
        let text = match state.cache {
            Some(cache) => {
                labels.format("{size} MB, {n} tiles", &[("size", format!("{:.1}", cache.bytes as f64 / 1_048_576.0)), ("n", cache.tiles.to_string())])
            }
            None => labels.text("Measuring…").to_owned(),
        };
        let response = ui.label(text);
        if controls::live(ui) {
            registry::register(ui, "settings:mapCacheSize", response.rect);
        }
        if button(ui, "mapClearCache", labels.text("Delete Cached Tiles"), state.cache.is_some_and(|cache| cache.tiles > 0)) {
            state.cache = None;
            actions.push(MapAction::ClearCache);
        }
    });
    row(ui, t, "", |ui| {
        let response = ui.link(labels.text("About map tiles and privacy (docs/map.md)"));
        if controls::live(ui) {
            registry::register(ui, "link:mapDocs", response.rect);
            if ui.is_enabled() && response.clicked() {
                actions.push(MapAction::OpenMapDocs);
            }
        }
    });

    ui.add_space(8.0);
    heading(ui, t, "Esri map layers", labels.text("Esri map layers"));
    hint(
        ui,
        t,
        labels.text(
            "The Esri Streets and Esri Outdoor map styles need your own ArcGIS Location Platform API key. A free account gives a monthly tile allowance; tiles count against your key. Esri's server then sees which places you look at.",
        ),
    );
    row(ui, t, labels.text("Status"), |ui| {
        let text = if state.esri_key_set { labels.text("A key is set") } else { labels.text("No key: the Esri styles are not offered") };
        let response = ui.label(RichText::new(text).color(if state.esri_key_set { t.text } else { t.text_dim }));
        if controls::live(ui) {
            registry::register(ui, "settings:esriKeyStatus", response.rect);
        }
    });

    let draft_id = egui::Id::unique("settings:esriKeyDraft");
    let mut key_draft: String = ui.data(|data| data.get_temp::<String>(draft_id)).unwrap_or_default();
    let mut key_apply = false;
    row(ui, t, labels.text("ArcGIS API key"), |ui| {
        let hint_text = labels.text(if state.esri_key_set { "Paste a new key to replace it" } else { "Paste your key" });
        let shown =
            field(ui, TextField::singleline("field:esriKey", &mut key_draft).hint(hint_text).width(260.0), controls::opts(ui, labels, chrome));
        key_apply |= shown.ending == Some(Ending::Return);
        key_apply |= button(ui, "esriKeyApply", labels.text("Apply"), !key_draft.trim().is_empty());
        if button(ui, "esriKeyClear", labels.text("Remove Key"), state.esri_key_set) {
            actions.push(MapAction::ClearEsriKey);
        }
    });
    if key_apply && controls::live(ui) && ui.is_enabled() && !key_draft.trim().is_empty() {
        actions.push(MapAction::SetEsriKey(key_draft.trim().to_owned()));
    }
    if controls::live(ui) {
        ui.data_mut(|data| data.insert_temp(draft_id, key_draft));
    }
    row(ui, t, "", |ui| {
        let response = ui.link(labels.text("Get a free key at location.arcgis.com"));
        if controls::live(ui) {
            registry::register(ui, "link:arcgisSignUp", response.rect);
            if ui.is_enabled() && response.clicked() {
                actions.push(MapAction::OpenArcgisSignUp);
            }
        }
    });
    hint(
        ui,
        t,
        labels.text(
            "Give the key only the static basemap tiles privilege. It is kept in Craftone's settings folder (map-keys.json), never in your library, and sent only to Esri's tile server. Choose the style in the Map view's Map Style list.",
        ),
    );
    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_cover_the_map_sections() {
        for key in ["Map tiles", "Tile cache", "Esri map layers"] {
            assert!(KEYS.contains(&key), "{key}");
        }
    }
}
