//! Map settings read models, drafts and typed actions.
//!
//! Tile cache measurement, folder access, the key file and opening documentation links stay in the
//! host and runtime. This module is only the data the settings page shows and edits.

/// Where users get an ArcGIS Location Platform API key (free tier).
pub const ARCGIS_SIGN_UP: &str = "https://location.arcgis.com";
/// The project's map documentation (sources, the OSM policy, Esri, privacy).
pub const MAP_DOCS: &str = "https://github.com/rankangkang/lightcraft/blob/HEAD/docs/map.md";
/// The validation message for a malformed custom-source maximum zoom.
pub const MAX_ZOOM_ERROR: &str = "Max zoom is a whole number from 0 to 24";

/// One offered tile source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapSourceOption {
    pub id: String,
    /// English label (the UI translates it).
    pub label: String,
}

/// The saved custom tile source's fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapCustomSource {
    pub url_template: String,
    pub attribution: String,
    pub max_zoom: u8,
}

/// The custom-server draft kept in egui temporary memory between frames and tab switches.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MapDraft {
    pub template: String,
    pub attribution: String,
    pub max_zoom: String,
    /// The fields were filled from the current custom source (once, when the tab opened).
    pub seeded: bool,
    /// The last refusal, shown below the custom fields.
    pub error: Option<String>,
}

/// A finished tile cache measurement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MapCacheInfo {
    pub bytes: u64,
    pub tiles: u64,
}

/// Everything the Map tab displays and edits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapSettings {
    pub sources: Vec<MapSourceOption>,
    pub current_id: String,
    pub custom: bool,
    pub custom_source: Option<MapCustomSource>,
    /// `None` while the host's worker is measuring the cache.
    pub cache: Option<MapCacheInfo>,
    pub esri_key_set: bool,
}

/// Parse the custom server's max zoom field: empty uses the engine's default, otherwise 0–24.
pub fn parse_max_zoom(text: &str) -> Result<Option<u8>, &'static str> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    match text.parse::<u8>() {
        Ok(zoom) if zoom <= 24 => Ok(Some(zoom)),
        _ => Err(MAX_ZOOM_ERROR),
    }
}

/// A typed Map preference, command or host action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MapAction {
    SelectSource(String),
    ApplyCustom { url_template: String, attribution: String, max_zoom: String },
    ClearCache,
    OpenMapDocs,
    OpenArcgisSignUp,
    SetEsriKey(String),
    ClearEsriKey,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn max_zoom_accepts_only_empty_or_a_whole_number_up_to_24() {
        assert_eq!(parse_max_zoom(""), Ok(None));
        assert_eq!(parse_max_zoom("18"), Ok(Some(18)));
        assert_eq!(parse_max_zoom("24"), Ok(Some(24)));
        assert_eq!(parse_max_zoom("25"), Err(MAX_ZOOM_ERROR));
        assert_eq!(parse_max_zoom("-1"), Err(MAX_ZOOM_ERROR));
        assert_eq!(parse_max_zoom("1.5"), Err(MAX_ZOOM_ERROR));
    }
}
