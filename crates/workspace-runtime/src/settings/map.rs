//! Map settings snapshot, validation and command adaptation.
//!
//! The cache walk and documentation links stay host-side.

use lightcraft_engine::Session;
use lightcraft_engine::map::TileSource;
use lightcraft_workspace_api::settings::{MapAction, MapCacheInfo, MapCustomSource, MapSettings, MapSourceOption, parse_max_zoom};
use serde_json::{Value, json};

use super::Command;

/// Compose the Map settings snapshot from the session and the host's last cache measurement.
pub fn map_settings(session: &Session, cache: Option<MapCacheInfo>) -> MapSettings {
    let effective = session.map.effective_source();
    let custom = matches!(effective, TileSource::Custom { .. });
    let custom_source = match session.map.source() {
        TileSource::Custom { url_template, attribution, max_zoom, .. } => {
            Some(MapCustomSource { url_template: url_template.clone(), attribution: attribution.clone(), max_zoom: *max_zoom })
        }
        _ => None,
    };
    MapSettings {
        sources: session
            .map
            .offered()
            .into_iter()
            .map(|source| MapSourceOption { id: source.id().to_owned(), label: source.label().to_owned() })
            .collect(),
        current_id: effective.id().to_owned(),
        custom,
        custom_source,
        cache,
        esri_key_set: session.map.esri_key_set(),
    }
}

/// Validate a Map action before the host adapts or runs it.
pub fn validate_map_action(settings: &MapSettings, action: &MapAction) -> Result<(), String> {
    match action {
        MapAction::SelectSource(id) => {
            if settings.sources.iter().any(|source| source.id == *id) {
                Ok(())
            } else {
                Err(format!("map source `{id}` is not offered by the current map"))
            }
        }
        MapAction::ApplyCustom { url_template, max_zoom, .. } => {
            if url_template.trim().is_empty() {
                return Err("a custom tile server needs a URL template".into());
            }
            parse_max_zoom(max_zoom).map(|_| ()).map_err(str::to_owned)
        }
        MapAction::SetEsriKey(key) => {
            if key.trim().is_empty() {
                Err("ArcGIS API key is empty".into())
            } else {
                Ok(())
            }
        }
        MapAction::ClearCache | MapAction::OpenMapDocs | MapAction::OpenArcgisSignUp | MapAction::ClearEsriKey => Ok(()),
    }
}

/// Adapt a Map action to a registered command when it has one.
pub fn map_command(settings: &MapSettings, action: &MapAction) -> Result<Option<Command>, String> {
    validate_map_action(settings, action)?;
    Ok(match action {
        MapAction::SelectSource(id) => Some(("map.tileSource", json!({"id": id}))),
        MapAction::ApplyCustom { url_template, attribution, max_zoom } => {
            let mut params = json!({"urlTemplate": url_template.trim(), "attribution": attribution.trim()});
            if let Some(zoom) = parse_max_zoom(max_zoom).map_err(str::to_owned)? {
                params["maxZoom"] = json!(zoom);
            }
            Some(("map.tileSource", params))
        }
        MapAction::ClearCache => Some(("map.clearCache", json!({}))),
        MapAction::SetEsriKey(key) => Some(("map.setEsriKey", json!({"key": key.trim()}))),
        MapAction::ClearEsriKey => Some(("map.setEsriKey", json!({"key": ""}))),
        MapAction::OpenMapDocs | MapAction::OpenArcgisSignUp => None,
    })
}

/// Parse a `map.cacheInfo` response into the API cache model.
pub fn cache_info(value: &Value) -> MapCacheInfo {
    MapCacheInfo { bytes: value["bytes"].as_u64().unwrap_or(0), tiles: value["tiles"].as_u64().unwrap_or(0) }
}
