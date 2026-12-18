//! Immutable Crop and Geometry presentation models and typed actions.
//!
//! This module is standalone: geometry conversion, develop controls and registered commands stay in
//! the runtime and host adapter.
use crate::{
    PhotoRef,
    edit::{EditPhase, Slider},
};

/// The aspect presets of the Crop panel: (menu label, `crop.aspect` value).
pub const ASPECT_PRESETS: [(&str, &str); 10] = [
    ("Free", "free"),
    ("Original", "original"),
    ("1 × 1", "1x1"),
    ("4 × 5 / 8 × 10", "4x5"),
    ("8.5 × 11", "8.5x11"),
    ("5 × 7", "5x7"),
    ("2 × 3 / 4 × 6", "2x3"),
    ("4 × 3", "4x3"),
    ("16 × 9", "16x9"),
    ("16 × 10", "16x10"),
];

/// The engine's per-axis custom aspect limit, mirrored so the UI and runtime agree without importing geom.
pub const CUSTOM_ASPECT_MAX: f64 = 1000.0;
/// The largest custom width:height ratio accepted by the crop tool.
pub const MAX_ASPECT_RATIO: f64 = 20.0;
/// The crop straighten range in degrees, matching the registered `crop.angle` control.
pub const ANGLE_MIN: f64 = -45.0;
/// The crop straighten range in degrees, matching the registered `crop.angle` control.
pub const ANGLE_MAX: f64 = 45.0;

/// Custom aspect bounds shared by the UI parser and runtime request validation.
pub fn custom_aspect_bounds(width: f64, height: f64) -> bool {
    width.is_finite()
        && height.is_finite()
        && width > 0.0
        && height > 0.0
        && width <= CUSTOM_ASPECT_MAX
        && height <= CUSTOM_ASPECT_MAX
        && (1.0 / MAX_ASPECT_RATIO..=MAX_ASPECT_RATIO).contains(&(width / height))
}

/// Parse the two custom aspect fields. `3`, `2.5` and `3,5` are accepted; zero, negative, text,
/// huge values and ratios beyond 20:1 are rejected.
pub fn parse_custom_aspect(width: &str, height: &str) -> Option<[f64; 2]> {
    let num = |text: &str| text.trim().replace(',', ".").parse::<f64>().ok();
    let (width, height) = (num(width)?, num(height)?);
    custom_aspect_bounds(width, height).then_some([width, height])
}

/// What the aspect button says for the stored lock (`aspect` = width × 100, height × 100):
/// a preset's name when the ratio matches one in either orientation, "Original" for the photo's
/// own shape, otherwise the ratio as `1.37 : 1`.
pub fn aspect_label(aspect: Option<(u32, u32)>, original: Option<f64>) -> String {
    let Some((width, height)) = aspect else { return "Free".into() };
    if width == 0 || height == 0 {
        return "Free".into();
    }
    let ratio = f64::from(width) / f64::from(height);
    let is = |target: f64| {
        target.is_finite() && target > 0.0 && ((ratio - target).abs() / target < 0.004 || (1.0 / ratio - target).abs() / target < 0.004)
    };
    if original.is_some_and(is) {
        return "Original".into();
    }
    for (label, key) in ASPECT_PRESETS {
        if let Some((x, y)) = key.split_once('x')
            && let (Ok(x), Ok(y)) = (x.parse::<f64>(), y.parse::<f64>())
            && is(x / y)
        {
            return label.to_string();
        }
    }
    format!("{:.2} : 1", ratio.max(1.0 / ratio))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CropOverlay {
    #[default]
    Thirds,
    Grid,
    Golden,
    Diagonal,
    Triangle,
    Spiral,
    None,
}

impl CropOverlay {
    pub const ALL: [Self; 7] = [Self::Thirds, Self::Grid, Self::Golden, Self::Diagonal, Self::Triangle, Self::Spiral, Self::None];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Thirds => "thirds",
            Self::Grid => "grid",
            Self::Golden => "golden",
            Self::Diagonal => "diagonal",
            Self::Triangle => "triangle",
            Self::Spiral => "spiral",
            Self::None => "none",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Thirds => "Thirds",
            Self::Grid => "Grid",
            Self::Golden => "Golden Ratio",
            Self::Diagonal => "Diagonal",
            Self::Triangle => "Triangle",
            Self::Spiral => "Spiral",
            Self::None => "None",
        }
    }

    /// Flip Overlay is offered for the two orientations with a handedness.
    pub const fn flips(self) -> bool {
        matches!(self, Self::Triangle | Self::Spiral)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CropStyle {
    Lightroom,
    #[default]
    Photoshop,
}

impl CropStyle {
    pub const ALL: [Self; 2] = [Self::Lightroom, Self::Photoshop];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Lightroom => "lightroom",
            Self::Photoshop => "photoshop",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Lightroom => "Rotate photo",
            Self::Photoshop => "Rotate frame",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Upright {
    #[default]
    Off,
    Auto,
    Guided,
    Level,
    Vertical,
    Full,
}

impl Upright {
    pub const ALL: [Self; 6] = [Self::Off, Self::Auto, Self::Guided, Self::Level, Self::Vertical, Self::Full];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Auto => "auto",
            Self::Guided => "guided",
            Self::Level => "level",
            Self::Vertical => "vertical",
            Self::Full => "full",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Auto => "Auto",
            Self::Guided => "Guided",
            Self::Level => "Level",
            Self::Vertical => "Vertical",
            Self::Full => "Full",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GeometryControl {
    Vertical,
    Horizontal,
    Rotate,
    Aspect,
    Scale,
    OffsetX,
    OffsetY,
    Angle,
}

impl GeometryControl {
    pub const ALL: [Self; 8] = [Self::Vertical, Self::Horizontal, Self::Rotate, Self::Aspect, Self::Scale, Self::OffsetX, Self::OffsetY, Self::Angle];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Vertical => "geometry.vertical",
            Self::Horizontal => "geometry.horizontal",
            Self::Rotate => "geometry.rotate",
            Self::Aspect => "geometry.aspect",
            Self::Scale => "geometry.scale",
            Self::OffsetX => "geometry.offsetX",
            Self::OffsetY => "geometry.offsetY",
            Self::Angle => "crop.angle",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Vertical => "Vertical",
            Self::Horizontal => "Horizontal",
            Self::Rotate => "Rotate",
            Self::Aspect => "Aspect",
            Self::Scale => "Scale",
            Self::OffsetX => "Offset X",
            Self::OffsetY => "Offset Y",
            Self::Angle => "Straighten",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|control| control.key() == key)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CropGeometry {
    pub rect: [f64; 4],
    pub angle: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AspectValue {
    Toggle,
    Free,
    Original,
    Preset(&'static str),
    Custom { width: f64, height: f64 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Aspect {
    pub photo: PhotoRef,
    pub aspect: Option<(u32, u32)>,
    pub label: String,
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Crop {
    pub photo: PhotoRef,
    pub revision: u64,
    pub active: bool,
    pub aspect: Option<(u32, u32)>,
    pub aspect_label: String,
    pub size: Option<String>,
    pub flip_h: bool,
    pub flip_v: bool,
    pub angle: Slider,
    pub geometry: CropGeometry,
    pub straighten_active: bool,
    pub overlay: CropOverlay,
    pub overlay_orientation: u8,
    pub style: CropStyle,
    pub upright: Upright,
    pub guides: usize,
    pub drawing_guides: bool,
    pub constrain_crop: bool,
    pub geometry_rows: Vec<Slider>,
}

impl Crop {
    pub fn as_aspect(&self) -> Aspect {
        Aspect { photo: self.photo, aspect: self.aspect, label: self.aspect_label.clone(), active: self.active }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CropEdit {
    pub photo: PhotoRef,
    pub control: GeometryControl,
    pub phase: EditPhase,
    pub value: f64,
    /// The crop a continuous drag or scrub began with; whole-value commits leave it `None`.
    pub from: Option<CropGeometry>,
    pub interaction: Option<u64>,
    /// Whether the value came from the exact-angle number field instead of a slider row.
    pub field: bool,
}

impl CropEdit {
    pub fn slider(photo: PhotoRef, control: GeometryControl, phase: EditPhase, value: f64) -> Self {
        Self { photo, control, phase, value, from: None, interaction: None, field: false }
    }

    pub fn field(photo: PhotoRef, phase: EditPhase, value: f64) -> Self {
        Self { photo, control: GeometryControl::Angle, phase, value, from: None, interaction: None, field: true }
    }

    pub fn from(mut self, from: Option<CropGeometry>) -> Self {
        self.from = from;
        self
    }

    pub fn interaction(mut self, interaction: Option<u64>) -> Self {
        self.interaction = interaction;
        self
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Aspect { photo: PhotoRef, aspect: AspectValue },
    RotateLeft { photo: PhotoRef },
    RotateRight { photo: PhotoRef },
    FlipHorizontal { photo: PhotoRef },
    FlipVertical { photo: PhotoRef },
    SwapAspect { photo: PhotoRef },
    Reset { photo: PhotoRef },
    Straighten(CropEdit),
    AutoStraighten { photo: PhotoRef },
    ToggleStraightenTool { photo: PhotoRef, active: bool },
    SetOverlay { photo: PhotoRef, overlay: CropOverlay },
    FlipOverlay { photo: PhotoRef },
    SetStyle { photo: PhotoRef, style: CropStyle },
    SetUpright { photo: PhotoRef, mode: Upright },
    UpdateUpright { photo: PhotoRef },
    ToggleGuides { photo: PhotoRef, drawing: bool },
    ClearGuides { photo: PhotoRef },
    SetConstrainCrop { photo: PhotoRef, on: bool },
    Geometry(CropEdit),
}

impl Action {
    pub fn photo(&self) -> PhotoRef {
        match self {
            Self::Aspect { photo, .. }
            | Self::RotateLeft { photo }
            | Self::RotateRight { photo }
            | Self::FlipHorizontal { photo }
            | Self::FlipVertical { photo }
            | Self::SwapAspect { photo }
            | Self::Reset { photo }
            | Self::AutoStraighten { photo }
            | Self::ToggleStraightenTool { photo, .. }
            | Self::SetOverlay { photo, .. }
            | Self::FlipOverlay { photo }
            | Self::SetStyle { photo, .. }
            | Self::SetUpright { photo, .. }
            | Self::UpdateUpright { photo }
            | Self::ToggleGuides { photo, .. }
            | Self::ClearGuides { photo }
            | Self::SetConstrainCrop { photo, .. } => *photo,
            Self::Straighten(edit) | Self::Geometry(edit) => edit.photo,
        }
    }
}
