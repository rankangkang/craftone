//! Pure Info, Loupe and Focus Point readout models.

use super::Bounds;
use crate::{
    Flag, PhotoRef,
    geometry::Rect,
    settings::{InfoOverlay, LoupeInfo, LoupeInfoField},
};

/// The source a quick loupe stand-in came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickSource {
    Cached,
    Embedded,
    Small,
}

impl QuickSource {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Cached => "cached",
            Self::Embedded => "embedded",
            Self::Small => "small",
        }
    }
}

/// One photo's read-only Info / Loupe / Focus Point snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct InfoSnapshot {
    pub photo: PhotoRef,
    pub library_generation: u64,
    pub revision: u64,
    pub file_name: String,
    pub format: String,
    pub camera: String,
    pub camera_name: String,
    pub exposure_parts: Vec<String>,
    pub info1: Vec<String>,
    pub info2: Vec<String>,
    pub rating: u8,
    pub flag: Flag,
    pub focus_box: Option<Bounds>,
    pub preview_only: Option<String>,
    pub soft_proof: bool,
    pub vignette: bool,
    pub filters: Vec<String>,
}

/// State the host supplies for one Info pass.
#[derive(Clone, Debug, PartialEq)]
pub struct InfoState {
    pub overlay: InfoOverlay,
    pub loupe: LoupeInfo,
    pub brief_shown: bool,
    pub fullscreen: bool,
    pub integrated_titlebar: bool,
    pub window_is_fullscreen: bool,
    pub top_bar_h: f32,
    pub soft_proof: bool,
    pub filter_labels: Vec<String>,
    pub filter_shown: bool,
}

impl Default for InfoState {
    fn default() -> Self {
        Self {
            overlay: InfoOverlay::Off,
            loupe: LoupeInfo::default(),
            brief_shown: false,
            fullscreen: false,
            integrated_titlebar: false,
            window_is_fullscreen: false,
            top_bar_h: 42.0,
            soft_proof: false,
            filter_labels: Vec::new(),
            filter_shown: false,
        }
    }
}

/// Typed Info/Loupe actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intent {
    ClearFilters { library: u64 },
    OpenCameraInfo { photo: PhotoRef },
}

/// Decoded strings needed to format one Info line without the catalog.
pub struct InfoFields<'a> {
    pub file_name: &'a str,
    pub captured: Option<&'a str>,
    pub imported: &'a str,
    pub width: u32,
    pub height: u32,
    pub exposure_parts: &'a [String],
    pub camera: &'a str,
    pub lens: &'a str,
}

/// Shutter, aperture, ISO and focal length in the canvas capture bar.
pub fn exposure_parts(shutter: &str, aperture: Option<f32>, iso: Option<u32>, focal_mm: Option<f32>) -> Vec<String> {
    [
        (!shutter.is_empty()).then(|| format!("{shutter} s")),
        aperture.map(|a| format!("f/{a:.1}")),
        iso.map(|i| format!("ISO {i}")),
        focal_mm.map(|f| format!("{f:.0} mm")),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// `2026-09-30T12:00:00` → `2026-09-30 12:00`.
pub fn pretty_date(iso: &str) -> String {
    let d = iso.replacen('T', " ", 1);
    d.get(..16).map(str::to_string).unwrap_or(d)
}

/// One Loupe Info line, or `None` when that field is off or empty.
pub fn info_line(field: LoupeInfoField, fields: &InfoFields<'_>) -> Option<String> {
    let text = match field {
        LoupeInfoField::None => return None,
        LoupeInfoField::FileName => fields.file_name.to_owned(),
        LoupeInfoField::CaptureDate => pretty_date(fields.captured.unwrap_or(fields.imported)),
        LoupeInfoField::Dimensions => format!("{} × {}", fields.width, fields.height),
        LoupeInfoField::Exposure => {
            if fields.exposure_parts.is_empty() {
                "No exposure information".into()
            } else {
                fields.exposure_parts.join("  ")
            }
        }
        LoupeInfoField::Camera => fields.camera.to_owned(),
        LoupeInfoField::Lens => fields.lens.to_owned(),
        LoupeInfoField::CameraAndLens => [fields.camera, fields.lens].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · "),
    };
    (!text.is_empty()).then_some(text)
}

/// The info-overlay lines selected for a pass.
pub fn selected_lines(snapshot: &InfoSnapshot, state: &InfoState) -> Vec<String> {
    let mode = if state.overlay != InfoOverlay::Off {
        state.overlay
    } else if state.brief_shown {
        state.loupe.briefly
    } else {
        InfoOverlay::Off
    };
    match mode {
        InfoOverlay::Off => Vec::new(),
        InfoOverlay::Basic => snapshot.info1.clone(),
        InfoOverlay::Exposure => snapshot.info2.clone(),
    }
}

/// Where a dark label pill sits over the photo, clear of the pane edges and the filter pill.
pub fn label_badge_rect(photo: Rect, pane: Rect, text: (f32, f32), top_inset: f32) -> Rect {
    let (w, h) = (text.0 + 16.0, text.1 + 8.0);
    let left = photo.left().max(pane.left()).min(pane.right() - w - 16.0).max(pane.left());
    let top = photo.top().max(pane.top() + top_inset);
    Rect::from_min_size(left + 8.0, top + 8.0, w, h)
}

/// Where the bottom pill goes: twelve points above the bottom of `over`, or above the navigator.
pub fn loupe_pill_rect(over: Rect, navigator: Option<Rect>, text: (f32, f32), caution: bool) -> Rect {
    let inset = if caution { 29.0 } else { 10.0 };
    let (w, h) = (text.0 + inset + 10.0, 20.0);
    let r = Rect::from_center_size(over.center_x(), over.bottom() - 12.0 - h / 2.0, w, h);
    match navigator.filter(|n| Rect::new(n.min_x - 8.0, n.min_y - 8.0, n.max_x + 8.0, n.max_y + 8.0).intersects(r)) {
        Some(nav) => Rect::from_min_size(nav.right() - w, nav.top() - 8.0 - h, w, h),
        None => r,
    }
}

/// Shortened reason for a preview-only raw.
pub fn preview_only_variant(reason: &str) -> &str {
    reason.split(" (").next().unwrap_or(reason).trim()
}

/// What [`rendering_overdue`] keeps between frames while a render is coming.
pub type RenderingWait = Option<([Option<u64>; 4], f64, bool)>;

/// How long a render may be on its way before the loupe says "Rendering…".
pub const RENDERING_AFTER_SECS: f64 = 0.5;

pub fn rendering_overdue(wait: &mut RenderingWait, keys: [Option<u64>; 4], coming: bool, now: f64) -> bool {
    if !coming {
        *wait = None;
        return false;
    }
    let (seen, since, up) = wait.get_or_insert((keys, now, false));
    if !*up && *seen != keys {
        (*seen, *since) = (keys, now);
    }
    *up |= now - *since > RENDERING_AFTER_SECS;
    *up
}
