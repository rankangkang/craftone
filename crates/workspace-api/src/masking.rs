//! Immutable Masking presentation models and typed requests.
//!
//! Nothing here knows the engine's settings types, egui or the session. The runtime converts
//! these models into registered commands and the UI emits only the actions defined here.
use crate::{
    PhotoRef,
    edit::{Parameter, Ramp, Scalar},
};

/// Overlay colours offered as swatches.
pub const OVERLAY_COLORS: [[u8; 3]; 5] = [[230, 30, 40], [40, 200, 70], [40, 110, 240], [250, 210, 30], [255, 255, 255]];
/// The names of [`OVERLAY_COLORS`], in the same order.
pub const OVERLAY_COLOR_NAMES: [&str; 5] = ["Red", "Green", "Blue", "Yellow", "White"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum OverlayMode {
    #[default]
    Color,
    ColorOnBw,
    ImageOnBlack,
    ImageOnWhite,
    WhiteOnBlack,
}

impl OverlayMode {
    pub const ALL: [Self; 5] = [Self::Color, Self::ColorOnBw, Self::ImageOnBlack, Self::ImageOnWhite, Self::WhiteOnBlack];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Color => "color",
            Self::ColorOnBw => "colorOnBw",
            Self::ImageOnBlack => "imageOnBlack",
            Self::ImageOnWhite => "imageOnWhite",
            Self::WhiteOnBlack => "whiteOnBlack",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Color => "Color Overlay",
            Self::ColorOnBw => "Color Overlay on B&W",
            Self::ImageOnBlack => "Image on Black",
            Self::ImageOnWhite => "Image on White",
            Self::WhiteOnBlack => "White on Black",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.name() == name)
    }

    pub const fn colored(self) -> bool {
        matches!(self, Self::Color | Self::ColorOnBw)
    }
}

/// View preferences the host supplies when reading the mask overlay strip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverlayState {
    pub shown: bool,
    pub mode: OverlayMode,
    pub color: [u8; 3],
    pub opacity: f64,
    pub pins: bool,
    pub overlay_all: bool,
    /// The selected mask is in the host's per-mask hidden list, so its automatic overlay stays off.
    pub active_hidden: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Overlay {
    pub photo: PhotoRef,
    pub revision: u64,
    pub shown: bool,
    /// The compact bar's checkbox value: the selected mask's effective overlay visibility.
    pub active_shown: bool,
    pub mode: OverlayMode,
    pub color: [u8; 3],
    pub opacity: f64,
    pub pins: bool,
    pub overlay_all: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum OverlayAction {
    SetShown { photo: PhotoRef, show: bool },
    SetMode { photo: PhotoRef, mode: OverlayMode },
    SetColor { photo: PhotoRef, color: [u8; 3] },
    SetOpacity { photo: PhotoRef, value: f64 },
    SetPins { photo: PhotoRef, show: bool },
    ToggleAll { photo: PhotoRef },
}

impl OverlayAction {
    pub fn photo(&self) -> PhotoRef {
        match self {
            Self::SetShown { photo, .. }
            | Self::SetMode { photo, .. }
            | Self::SetColor { photo, .. }
            | Self::SetOpacity { photo, .. }
            | Self::SetPins { photo, .. }
            | Self::ToggleAll { photo } => *photo,
        }
    }

    /// Whether this action changes only host view state rather than a registered command.
    pub fn view_only(&self) -> bool {
        matches!(self, Self::SetOpacity { .. })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LocalSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub step: f64,
    pub decimals: u8,
    pub ramp: Ramp,
}

impl LocalSpec {
    /// Native keyboard nudge in model units before clamping.
    pub fn nudge_unit(&self) -> f64 {
        let step = self.step.max(1e-9);
        ((self.max - self.min) / 200.0 / step).round().max(1.0) * step
    }

    pub fn parameter(&self, value: f64) -> Parameter {
        let span = (self.max - self.min).max(1e-12);
        Parameter {
            id: self.id,
            value,
            default: self.default,
            min: self.min,
            max: self.max,
            step: self.step,
            position: ((value - self.min) / span).clamp(0.0, 1.0),
            enabled: true,
        }
    }

    /// Display text for a value in this spec's model units.
    pub fn shown(&self, value: f64) -> String {
        let text = format!("{:.*}", self.decimals as usize, value);
        let text = if value.is_finite() && !text.bytes().any(|b| matches!(b, b'1'..=b'9')) { text.trim_start_matches('-').to_string() } else { text };
        let text = if value > 0.0 && self.min < 0.0 { format!("+{text}") } else { text };
        if matches!(text.as_str(), "+0" | "-0" | "+0.00" | "-0.00") { "0".to_string() } else { text }
    }
}

const fn local(id: &'static str, label: &'static str, min: f64, max: f64, default: f64, step: f64, decimals: u8) -> LocalSpec {
    LocalSpec { id, label, min, max, default, step, decimals, ramp: Ramp::Plain }
}

/// The flat local adjustments in panel order, excluding the mask Amount and the Lens Blur block.
pub const LOCAL: &[LocalSpec] = &[
    LocalSpec { id: "temp", label: "Temp", min: -100.0, max: 100.0, default: 0.0, step: 1.0, decimals: 0, ramp: Ramp::Temp },
    LocalSpec { id: "tint", label: "Tint", min: -100.0, max: 100.0, default: 0.0, step: 1.0, decimals: 0, ramp: Ramp::Tint },
    local("exposure", "Exposure", -4.0, 4.0, 0.0, 0.01, 2),
    local("contrast", "Contrast", -100.0, 100.0, 0.0, 1.0, 0),
    local("highlights", "Highlights", -100.0, 100.0, 0.0, 1.0, 0),
    local("shadows", "Shadows", -100.0, 100.0, 0.0, 1.0, 0),
    local("whites", "Whites", -100.0, 100.0, 0.0, 1.0, 0),
    local("blacks", "Blacks", -100.0, 100.0, 0.0, 1.0, 0),
    local("texture", "Texture", -100.0, 100.0, 0.0, 1.0, 0),
    local("clarity", "Clarity", -100.0, 100.0, 0.0, 1.0, 0),
    local("dehaze", "Dehaze", -100.0, 100.0, 0.0, 1.0, 0),
    LocalSpec { id: "hue", label: "Hue", min: -100.0, max: 100.0, default: 0.0, step: 1.0, decimals: 0, ramp: Ramp::Rainbow },
    LocalSpec {
        id: "saturation",
        label: "Saturation",
        min: -100.0,
        max: 100.0,
        default: 0.0,
        step: 1.0,
        decimals: 0,
        ramp: Ramp::Gradient { from: "#7a7a7a", to: "#e04a3a" },
    },
    local("sharpness", "Sharpness", -100.0, 100.0, 0.0, 1.0, 0),
    local("sharpen_radius", "Radius (0 = global)", 0.0, 3.0, 0.0, 0.1, 1),
    local("sharpen_masking", "Edge Masking", 0.0, 100.0, 0.0, 1.0, 0),
    local("nr_luminance", "Luminance NR", 0.0, 100.0, 0.0, 1.0, 0),
    local("nr_color", "Color NR", 0.0, 100.0, 0.0, 1.0, 0),
    local("noise", "Noise (combined)", -100.0, 100.0, 0.0, 1.0, 0),
    local("moire", "Moiré", -100.0, 100.0, 0.0, 1.0, 0),
    local("defringe", "Defringe", -100.0, 100.0, 0.0, 1.0, 0),
];

pub const AMOUNT_SPEC: LocalSpec = local("amount", "Amount", 0.0, 200.0, 100.0, 1.0, 0);
pub const REFINE_SPEC: LocalSpec = local("refine", "Refine Edges", 0.0, 100.0, 0.0, 1.0, 0);
pub const MASK_FEATHER_SPEC: LocalSpec = local("maskFeather", "Feather", 0.0, 100.0, 0.0, 1.0, 0);
pub const MASK_EDGE_SPEC: LocalSpec = local("maskEdge", "Edge", -100.0, 100.0, 0.0, 1.0, 0);
pub const LENS_BLUR_SPECS: [LocalSpec; 3] = [
    local("lens_blur", "Amount", 0.0, 100.0, 0.0, 1.0, 0),
    local("lens_blur_boost", "Boost", 0.0, 100.0, 0.0, 1.0, 0),
    local("lens_blur_transition", "Transition", 0.0, 100.0, 0.0, 1.0, 0),
];
pub const RADIAL_FEATHER_SPEC: LocalSpec = local("mask.feather", "Feather", 0.0, 100.0, 50.0, 1.0, 0);
pub const OVERLAY_OPACITY_SPEC: LocalSpec = local("ui.maskOverlayOpacity", "Opacity", 0.0, 100.0, 50.0, 1.0, 0);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LocalField {
    Temp,
    Tint,
    Exposure,
    Contrast,
    Highlights,
    Shadows,
    Whites,
    Blacks,
    Texture,
    Clarity,
    Dehaze,
    Hue,
    Saturation,
    Sharpness,
    SharpenRadius,
    SharpenMasking,
    NrLuminance,
    NrColor,
    Noise,
    Moire,
    Defringe,
}

impl LocalField {
    pub const ALL: [Self; 21] = [
        Self::Temp,
        Self::Tint,
        Self::Exposure,
        Self::Contrast,
        Self::Highlights,
        Self::Shadows,
        Self::Whites,
        Self::Blacks,
        Self::Texture,
        Self::Clarity,
        Self::Dehaze,
        Self::Hue,
        Self::Saturation,
        Self::Sharpness,
        Self::SharpenRadius,
        Self::SharpenMasking,
        Self::NrLuminance,
        Self::NrColor,
        Self::Noise,
        Self::Moire,
        Self::Defringe,
    ];

    pub fn spec(self) -> &'static LocalSpec {
        let index = Self::ALL.iter().position(|field| *field == self).unwrap_or(0);
        &LOCAL[index]
    }

    pub fn key(self) -> &'static str {
        self.spec().id
    }

    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|field| field.key() == key)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LensBlurField {
    Amount,
    Boost,
    Transition,
}

impl LensBlurField {
    pub const ALL: [Self; 3] = [Self::Amount, Self::Boost, Self::Transition];

    pub fn spec(self) -> &'static LocalSpec {
        match self {
            Self::Amount => &LENS_BLUR_SPECS[0],
            Self::Boost => &LENS_BLUR_SPECS[1],
            Self::Transition => &LENS_BLUR_SPECS[2],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AdjustmentField {
    Local(LocalField),
    Amount,
    Refine,
    Feather,
    Edge,
    LensBlur(LensBlurField),
}

impl AdjustmentField {
    pub fn spec(self) -> &'static LocalSpec {
        match self {
            Self::Local(field) => field.spec(),
            Self::Amount => &AMOUNT_SPEC,
            Self::Refine => &REFINE_SPEC,
            Self::Feather => &MASK_FEATHER_SPEC,
            Self::Edge => &MASK_EDGE_SPEC,
            Self::LensBlur(field) => field.spec(),
        }
    }

    pub fn key(self) -> &'static str {
        self.spec().id
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AdjustmentScalar {
    pub field: AdjustmentField,
    pub value: f64,
    pub shown: String,
}

impl AdjustmentScalar {
    pub fn new(field: AdjustmentField, value: f64) -> Self {
        Self { field, value, shown: field.spec().shown(value) }
    }

    pub fn spec(&self) -> &'static LocalSpec {
        self.field.spec()
    }

    pub fn parameter(&self) -> Parameter {
        self.spec().parameter(self.value)
    }

    pub fn edit_scalar(&self) -> Scalar {
        let parameter = self.parameter();
        Scalar { parameter, label: self.spec().label, id: None, spoken: None, shown: self.shown.clone(), ramp: self.spec().ramp }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ComponentField {
    Low,
    High,
    LowFeather,
    HighFeather,
    Feather,
    Smoothness,
    Refine,
    Edge,
}

impl ComponentField {
    pub const ALL: [Self; 8] =
        [Self::Low, Self::High, Self::LowFeather, Self::HighFeather, Self::Feather, Self::Smoothness, Self::Refine, Self::Edge];

    pub fn spec(self) -> LocalSpec {
        match self {
            Self::Low => local("lo", "Low", 0.0, 1.0, 0.0, 0.01, 2),
            Self::High => local("hi", "High", 0.0, 1.0, 1.0, 0.01, 2),
            Self::LowFeather => local("lo_feather", "Low Feather", 0.0, 1.0, 0.1, 0.01, 2),
            Self::HighFeather => local("hi_feather", "High Feather", 0.0, 1.0, 0.1, 0.01, 2),
            Self::Feather => local("feather", "Feather", 0.0, 1.0, 0.1, 0.01, 2),
            Self::Smoothness => local("smoothness", "Smoothness", 0.0, 100.0, 20.0, 1.0, 0),
            Self::Refine => local("refine", "Refine", 0.0, 100.0, 50.0, 1.0, 0),
            Self::Edge => local("edge", "Edge", -100.0, 100.0, 0.0, 1.0, 0),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ComponentScalar {
    pub field: ComponentField,
    pub value: f64,
    pub shown: String,
}

impl ComponentScalar {
    pub fn new(field: ComponentField, value: f64) -> Self {
        let spec = field.spec();
        Self { field, value, shown: spec.shown(value) }
    }

    pub fn spec(&self) -> LocalSpec {
        self.field.spec()
    }

    pub fn parameter(&self) -> Parameter {
        self.spec().parameter(self.value)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ComponentShape {
    Luminance {
        lo: f64,
        hi: f64,
        lo_feather: f64,
        hi_feather: f64,
    },
    /// Storage exists in the engine, but depth data and the depth map are not available yet.
    Depth {
        lo: f64,
        hi: f64,
        feather: f64,
        available: bool,
    },
    ColorRange {
        samples: Vec<[u8; 3]>,
        sample_count: usize,
        refine: f64,
    },
    Object {
        bounds: Option<[f64; 4]>,
        edge: f64,
    },
    Prompt {
        edge: f64,
    },
    People {
        parts: Vec<String>,
        has_seg: bool,
    },
    Radial {
        feather: f64,
    },
    Other,
}

impl ComponentShape {
    pub fn scalar(&self, field: ComponentField) -> Option<ComponentScalar> {
        let value = match (self, field) {
            (Self::Luminance { lo, .. }, ComponentField::Low) => *lo,
            (Self::Luminance { hi, .. }, ComponentField::High) => *hi,
            (Self::Luminance { lo_feather, .. }, ComponentField::LowFeather) => *lo_feather,
            (Self::Luminance { hi_feather, .. }, ComponentField::HighFeather) => *hi_feather,
            (Self::Luminance { lo_feather, hi_feather, .. }, ComponentField::Smoothness) => {
                ((*lo_feather + *hi_feather) / 2.0 / 0.5 * 100.0).clamp(0.0, 100.0)
            }
            (Self::Depth { lo, .. }, ComponentField::Low) => *lo,
            (Self::Depth { hi, .. }, ComponentField::High) => *hi,
            (Self::Depth { feather, .. }, ComponentField::Feather) => *feather,
            (Self::Depth { feather, .. }, ComponentField::Smoothness) => (*feather / 0.5 * 100.0).clamp(0.0, 100.0),
            (Self::ColorRange { refine, .. }, ComponentField::Refine) => *refine,
            (Self::Object { edge, .. } | Self::Prompt { edge }, ComponentField::Edge) => *edge,
            _ => return None,
        };
        Some(ComponentScalar::new(field, value))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Component {
    pub index: usize,
    pub invert: bool,
    pub shape: ComponentShape,
}

impl Component {
    pub fn scalar(&self, field: ComponentField) -> Option<ComponentScalar> {
        self.shape.scalar(field)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaskTitle {
    pub id: u32,
    pub name: String,
    pub invert: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub photo: PhotoRef,
    pub mask: Option<MaskTitle>,
}

impl Header {
    pub fn empty(photo: PhotoRef) -> Self {
        Self { photo, mask: None }
    }

    pub fn mask_id(&self) -> Option<u32> {
        self.mask.as_ref().map(|mask| mask.id)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LensBlurBlock {
    pub enabled: bool,
    pub outside: bool,
    pub rows: Vec<AdjustmentScalar>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Adjustments {
    pub header: Header,
    pub revision: u64,
    pub locals: Vec<AdjustmentScalar>,
    pub amount: AdjustmentScalar,
    pub refine: AdjustmentScalar,
    pub feather: AdjustmentScalar,
    pub edge: AdjustmentScalar,
    pub lens_blur: LensBlurBlock,
    pub components: Vec<Component>,
}

impl Adjustments {
    /// Disabled empty-preview model used while no mask is selected.
    pub fn empty(photo: PhotoRef) -> Self {
        Self {
            header: Header::empty(photo),
            revision: 0,
            locals: LocalField::ALL.into_iter().map(|field| AdjustmentScalar::new(AdjustmentField::Local(field), field.spec().default)).collect(),
            amount: AdjustmentScalar::new(AdjustmentField::Amount, AMOUNT_SPEC.default),
            refine: AdjustmentScalar::new(AdjustmentField::Refine, REFINE_SPEC.default),
            feather: AdjustmentScalar::new(AdjustmentField::Feather, MASK_FEATHER_SPEC.default),
            edge: AdjustmentScalar::new(AdjustmentField::Edge, MASK_EDGE_SPEC.default),
            lens_blur: LensBlurBlock {
                enabled: false,
                outside: false,
                rows: LensBlurField::ALL
                    .into_iter()
                    .map(|field| AdjustmentScalar::new(AdjustmentField::LensBlur(field), field.spec().default))
                    .collect(),
            },
            components: Vec::new(),
        }
    }

    pub fn has_mask(&self) -> bool {
        self.header.mask.is_some()
    }

    pub fn scalar(&self, field: AdjustmentField) -> Option<&AdjustmentScalar> {
        match field {
            AdjustmentField::Local(..) => self.locals.iter().find(|row| row.field == field),
            AdjustmentField::Amount => Some(&self.amount),
            AdjustmentField::Refine => Some(&self.refine),
            AdjustmentField::Feather => Some(&self.feather),
            AdjustmentField::Edge => Some(&self.edge),
            AdjustmentField::LensBlur(..) => self.lens_blur.rows.iter().find(|row| row.field == field),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EditTarget {
    Adjustment(AdjustmentField),
    ComponentScalar { component: usize, field: ComponentField },
    RadialFeather { component: usize },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EditEvent {
    Begin {
        label: &'static str,
    },
    Live {
        value: f64,
    },
    Commit {
        value: f64,
    },
    End,
    Cancel,
    /// Retire a held interaction after a structural change; the adapter checks the control lease.
    Retire {
        cancel: bool,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct AdjustmentEdit {
    pub photo: PhotoRef,
    pub mask: u32,
    pub target: EditTarget,
    /// The legacy control marker used for drag ownership and overlay visibility rules.
    pub control: String,
    pub event: EditEvent,
    /// A live gesture commit must never fall back to a serial-less typed edit when its lease is gone.
    pub live: bool,
    /// The engine interaction serial when this event belongs to an already-begun interaction.
    pub interaction: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RangeEvent {
    Begin { label: &'static str },
    SetLuminance { lo: f64, hi: f64 },
    SetDepth { lo: f64, hi: f64, feather: f64 },
    SetObjectBounds { bounds: [f64; 4] },
    ClearObjectBounds,
    ClearColorSamples,
    Invert,
    End,
    Cancel,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RangeEdit {
    pub photo: PhotoRef,
    pub mask: u32,
    pub component: usize,
    pub control: String,
    pub event: RangeEvent,
    /// The engine interaction serial when this event belongs to an already-begun interaction.
    pub interaction: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AdjustmentAction {
    Edit(AdjustmentEdit),
    Range(RangeEdit),
    SetColorPicking { photo: PhotoRef, mask: u32, component: usize, on: bool },
    SetLuminanceMap { photo: PhotoRef, on: bool },
    SetDepthMap { photo: PhotoRef, on: bool },
    ToggleLensBlurFolded { photo: PhotoRef, mask: u32 },
    SetLensBlurEnabled { photo: PhotoRef, mask: u32, on: bool },
    SetLensBlurOutside { photo: PhotoRef, mask: u32, outside: bool },
    InvertMask { photo: PhotoRef, mask: u32 },
    DeleteMask { photo: PhotoRef, mask: u32 },
}

/// Host view flags that affect how component range controls are drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RangeUi {
    pub color_picking: bool,
    pub luminance_map: bool,
    pub depth_map: bool,
    pub workspace: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BrushOwner {
    pub photo: PhotoRef,
    pub mask: u32,
}

/// Host-owned brush preferences, in the app's original units (size is a long-edge fraction).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrushState {
    pub size: f32,
    pub feather: f32,
    pub flow: f32,
    pub density: f32,
    pub auto_mask: bool,
    pub pressure: bool,
    pub erase: bool,
    pub workspace: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrushField {
    Size,
    Feather,
    Flow,
    Density,
}

impl BrushField {
    pub const ALL: [Self; 4] = [Self::Size, Self::Feather, Self::Flow, Self::Density];

    pub fn spec(self) -> LocalSpec {
        match self {
            Self::Size => local("ui.brushSize", "Size", 1.0, 100.0, 1.0, 1.0, 0),
            Self::Feather => local("ui.brushFeather", "Feather", 0.0, 100.0, 0.0, 1.0, 0),
            Self::Flow => local("ui.brushFlow", "Flow", 1.0, 100.0, 1.0, 1.0, 0),
            Self::Density => local("ui.brushDensity", "Density", 1.0, 100.0, 100.0, 1.0, 0),
        }
    }

    pub fn value(self, brush: &Brush) -> f64 {
        match self {
            Self::Size => brush.size,
            Self::Feather => brush.feather,
            Self::Flow => brush.flow,
            Self::Density => brush.density,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Brush {
    pub owner: BrushOwner,
    pub revision: u64,
    pub size: f64,
    pub feather: f64,
    pub flow: f64,
    pub density: f64,
    pub auto_mask: bool,
    pub pressure: bool,
    pub erase: bool,
    pub workspace: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BrushAction {
    SetField { owner: BrushOwner, field: BrushField, value: f64 },
    SetAutoMask { owner: BrushOwner, on: bool },
    SetPressure { owner: BrushOwner, on: bool },
    SetMode { owner: BrushOwner, erase: bool },
}

impl BrushAction {
    pub fn owner(&self) -> BrushOwner {
        match self {
            Self::SetField { owner, .. } | Self::SetAutoMask { owner, .. } | Self::SetPressure { owner, .. } | Self::SetMode { owner, .. } => *owner,
        }
    }
}

/// The shape category a stack row or creation choice represents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MaskKind {
    Mask,
    Brush,
    Linear,
    Radial,
    ColorRange,
    LuminanceRange,
    DepthRange,
    Subject,
    Sky,
    Background,
    Object,
    Prompt,
    People,
    Landscape,
}

impl MaskKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Mask => "Mask",
            Self::Brush => "Brush",
            Self::Linear => "Linear Gradient",
            Self::Radial => "Radial Gradient",
            Self::ColorRange => "Color Range",
            Self::LuminanceRange => "Luminance Range",
            Self::DepthRange => "Depth Range",
            Self::Subject => "Subject",
            Self::Sky => "Sky",
            Self::Background => "Background",
            Self::Object => "Object",
            Self::Prompt => "Describe",
            Self::People => "People",
            Self::Landscape => "Landscape",
        }
    }

    pub const fn compact_label(self) -> &'static str {
        match self {
            Self::Linear => "Linear",
            Self::Radial => "Radial",
            Self::ColorRange => "Color",
            Self::LuminanceRange => "Luminance",
            _ => self.label(),
        }
    }

    pub const fn is_gradient(self) -> bool {
        matches!(self, Self::Linear | Self::Radial)
    }
}

/// The mask operation a component applies to the mask.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MaskOp {
    #[default]
    Add,
    Subtract,
    Intersect,
}

impl MaskOp {
    pub const ALL: [Self; 3] = [Self::Add, Self::Subtract, Self::Intersect];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Add => "add",
            Self::Subtract => "subtract",
            Self::Intersect => "intersect",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Add => "Add",
            Self::Subtract => "Subtract",
            Self::Intersect => "Intersect",
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|op| op.key() == key)
    }
}

/// Whether a creation request starts a new mask or combines with the selected one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Combine {
    #[default]
    New,
    Add,
    Subtract,
    Intersect,
}

impl Combine {
    pub const fn key(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Add => "add",
            Self::Subtract => "subtract",
            Self::Intersect => "intersect",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::New => "New",
            Self::Add => "Add",
            Self::Subtract => "Subtract",
            Self::Intersect => "Intersect",
        }
    }

    pub const fn mask_op(self) -> Option<MaskOp> {
        match self {
            Self::New => None,
            Self::Add => Some(MaskOp::Add),
            Self::Subtract => Some(MaskOp::Subtract),
            Self::Intersect => Some(MaskOp::Intersect),
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        match key {
            "new" => Some(Self::New),
            "add" => Some(Self::Add),
            "subtract" => Some(Self::Subtract),
            "intersect" => Some(Self::Intersect),
            _ => None,
        }
    }
}

impl From<MaskOp> for Combine {
    fn from(op: MaskOp) -> Self {
        match op {
            MaskOp::Add => Self::Add,
            MaskOp::Subtract => Self::Subtract,
            MaskOp::Intersect => Self::Intersect,
        }
    }
}

/// One component in a mask stack snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComponentRow {
    pub mask: u32,
    pub index: usize,
    pub name: Option<String>,
    pub kind: MaskKind,
    pub kind_label: &'static str,
    pub prompt: Option<String>,
    pub op: MaskOp,
    pub invert: bool,
}

/// One mask in a stack or browser snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaskLayer {
    pub id: u32,
    pub name: String,
    pub visible: bool,
    pub inverted: bool,
    pub selected: bool,
    pub kind: MaskKind,
    pub kind_label: &'static str,
    pub compact_label: &'static str,
    pub components: Vec<ComponentRow>,
}

/// The ordered masks of one photo, independent of engine settings types.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaskStack {
    pub photo: PhotoRef,
    pub revision: u64,
    pub active_mask: Option<u32>,
    pub masks: Vec<MaskLayer>,
}

impl MaskStack {
    pub fn mask(&self, id: u32) -> Option<&MaskLayer> {
        self.masks.iter().find(|mask| mask.id == id)
    }

    pub fn selected(&self) -> Option<&MaskLayer> {
        self.active_mask.and_then(|id| self.mask(id))
    }

    /// The live menu target for a component, or `None` once that row is no longer current.
    pub fn component_target(&self, mask: u32, component: usize) -> Option<ComponentTarget> {
        (self.active_mask == Some(mask) && self.mask(mask).and_then(|layer| layer.components.get(component)).is_some()).then_some(ComponentTarget {
            library: self.photo.library,
            photo: self.photo.id,
            revision: self.revision,
            mask,
            component,
        })
    }
}

/// The identity a component menu captures while open. A newer photo, library generation,
/// revision, mask or component makes the captured row stale.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ComponentTarget {
    pub library: u64,
    pub photo: u64,
    pub revision: u64,
    pub mask: u32,
    pub component: usize,
}

impl ComponentTarget {
    pub const fn key(self) -> (u64, u64, u64, u32, usize) {
        (self.library, self.photo, self.revision, self.mask, self.component)
    }
}

/// One direct component command. Rename is separate because it carries a string.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ComponentAction {
    Invert,
    Duplicate,
    Delete,
    Mode(MaskOp),
}

/// Actions from the Classic mask list and Craftone mask stack/browser.
#[derive(Clone, Debug, PartialEq)]
pub enum StackAction {
    Select {
        photo: PhotoRef,
        mask: u32,
    },
    ToggleVisible {
        photo: PhotoRef,
        mask: u32,
    },
    Rename {
        photo: PhotoRef,
        mask: u32,
        name: String,
    },
    Duplicate {
        photo: PhotoRef,
        mask: u32,
        invert: bool,
    },
    Invert {
        photo: PhotoRef,
        mask: u32,
    },
    Move {
        photo: PhotoRef,
        mask: u32,
        delta: i32,
    },
    Delete {
        photo: PhotoRef,
        mask: u32,
    },
    DeleteAll {
        photo: PhotoRef,
    },
    /// Host UI state: open the inline mask rename field.
    BeginRename {
        photo: PhotoRef,
        mask: u32,
        name: String,
    },
    /// Host UI state: focus one workbench component and arm its matching tool.
    FocusComponent {
        photo: PhotoRef,
        mask: u32,
        component: usize,
        kind: MaskKind,
    },
    /// Host UI state: leave one-component focus and put down its tool.
    ClearFocus {
        photo: PhotoRef,
    },
    Component {
        target: ComponentTarget,
        action: ComponentAction,
    },
    RenameComponent {
        target: ComponentTarget,
        name: String,
    },
    /// Host UI state: open the inline component rename field.
    BeginComponentRename {
        target: ComponentTarget,
        label: String,
    },
    ToggleMaskEffects {
        photo: PhotoRef,
    },
    ToggleOverlay {
        photo: PhotoRef,
    },
    ToggleOverlayAll {
        photo: PhotoRef,
    },
}

/// What a creation tile, menu row or workbench choice represents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CreateKind {
    Object,
    Prompt,
    Subject,
    Sky,
    Background,
    Brush,
    Linear,
    Radial,
    LuminanceRange,
    ColorRange,
    Highlights,
    People,
    FindPeople,
}

impl CreateKind {
    /// Classic creation tiles, with Object and Describe first (hidden in builds without a segmenter).
    pub const CLASSIC_TILES: [Self; 10] = [
        Self::Object,
        Self::Prompt,
        Self::Subject,
        Self::Sky,
        Self::Background,
        Self::Brush,
        Self::Linear,
        Self::Radial,
        Self::LuminanceRange,
        Self::ColorRange,
    ];
    /// The compact bank under a collapsed Craftone mask list.
    pub const SHORTCUTS: [Self; 6] = [Self::Brush, Self::Linear, Self::Radial, Self::LuminanceRange, Self::ColorRange, Self::FindPeople];
    /// Shape rows in the Classic component menu.
    pub const COMPONENT_MENU: [Self; 10] = [
        Self::Object,
        Self::Prompt,
        Self::Brush,
        Self::Linear,
        Self::Radial,
        Self::Sky,
        Self::Subject,
        Self::LuminanceRange,
        Self::People,
        Self::Highlights,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Object => "object",
            Self::Prompt => "prompt",
            Self::Subject => "subject",
            Self::Sky => "sky",
            Self::Background => "background",
            Self::Brush => "brush",
            Self::Linear => "linear",
            Self::Radial => "radial",
            Self::LuminanceRange => "luminanceRange",
            Self::ColorRange => "colorRange",
            Self::Highlights => "highlights",
            Self::People => "people",
            Self::FindPeople => "findPeople",
        }
    }

    /// The short label on the Classic tile grid and two-column Craftone choices.
    pub const fn tile_label(self) -> &'static str {
        match self {
            Self::Object => "Object",
            Self::Prompt => "Describe",
            Self::Subject => "Subject",
            Self::Sky => "Sky",
            Self::Background => "Background",
            Self::Brush => "Brush",
            Self::Linear => "Linear",
            Self::Radial => "Radial",
            Self::LuminanceRange => "Luminance",
            Self::ColorRange => "Color",
            Self::Highlights => "Select Highlights",
            Self::People => "All people",
            Self::FindPeople => "Find People",
        }
    }

    /// A one-column choice has room for the full tool name.
    pub const fn long_label(self) -> &'static str {
        match self {
            Self::Linear => "Linear Gradient",
            Self::Radial => "Radial Gradient",
            Self::LuminanceRange => "Luminance Range",
            Self::ColorRange => "Color Range",
            _ => self.tile_label(),
        }
    }

    pub const fn menu_label(self) -> &'static str {
        match self {
            Self::Object => "Object",
            Self::Prompt => "Describe…",
            Self::Brush => "Brush",
            Self::Linear => "Linear Gradient",
            Self::Radial => "Radial Gradient",
            Self::Sky => "Sky",
            Self::Subject => "Subject",
            Self::Background => "Background",
            Self::LuminanceRange => "Luminance Range",
            Self::ColorRange => "Color Range",
            Self::Highlights => "Select Highlights",
            Self::People => "People",
            Self::FindPeople => "Find People",
        }
    }

    pub const fn mask_kind(self) -> Option<MaskKind> {
        match self {
            Self::Object => Some(MaskKind::Object),
            Self::Prompt => Some(MaskKind::Prompt),
            Self::Subject => Some(MaskKind::Subject),
            Self::Sky => Some(MaskKind::Sky),
            Self::Background => Some(MaskKind::Background),
            Self::Brush => Some(MaskKind::Brush),
            Self::Linear => Some(MaskKind::Linear),
            Self::Radial => Some(MaskKind::Radial),
            Self::LuminanceRange | Self::Highlights => Some(MaskKind::LuminanceRange),
            Self::ColorRange => Some(MaskKind::ColorRange),
            Self::People => Some(MaskKind::People),
            Self::FindPeople => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GradientKind {
    Linear,
    Radial,
}

impl GradientKind {
    pub const fn key(self) -> &'static str {
        match self {
            Self::Linear => "linear",
            Self::Radial => "radial",
        }
    }

    pub const fn from_kind(kind: CreateKind) -> Option<Self> {
        match kind {
            CreateKind::Linear => Some(Self::Linear),
            CreateKind::Radial => Some(Self::Radial),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GradientPlacement {
    Draw,
    Place,
}

/// Which panel presentation emitted a request. Classic picks gradients by drawing, while the
/// workspace adds a gradient with its default placement first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Surface {
    Classic,
    Workspace,
}

/// Actions from the Classic creation grid, Describe field, people picker and highlight review.
#[derive(Clone, Debug, PartialEq)]
pub enum CreateAction {
    ClearPickedGradient { photo: PhotoRef },
    AddMask { photo: PhotoRef, kind: CreateKind, surface: Surface },
    AddComponent { photo: PhotoRef, op: MaskOp, kind: CreateKind, part: Option<String>, surface: Surface },
    StartGradient { photo: PhotoRef, kind: GradientKind, op: Option<MaskOp>, placement: GradientPlacement },
    StartBrush { photo: PhotoRef, new_mask: bool, op: Option<MaskOp>, surface: Surface },
    BeginObject { photo: PhotoRef, op: Combine },
    BeginDescribe { photo: PhotoRef, op: Combine },
    SubmitDescribe { photo: PhotoRef, op: Combine, text: String },
    FindPeople { photo: PhotoRef },
    CreatePeople { photo: PhotoRef, batch: String, people: Vec<u32>, separate: bool, part: Option<String> },
    DismissPeople { photo: PhotoRef },
    OpenSamDownload { photo: PhotoRef },
    BeginHighlights { photo: PhotoRef, op: Combine },
    ApplyHighlights { photo: PhotoRef, target: Option<HighlightTarget>, lo: f64, feather: f64 },
    CancelHighlights { photo: PhotoRef },
}

impl CreateAction {
    pub fn photo(&self) -> PhotoRef {
        match self {
            Self::ClearPickedGradient { photo }
            | Self::AddMask { photo, .. }
            | Self::AddComponent { photo, .. }
            | Self::StartGradient { photo, .. }
            | Self::StartBrush { photo, .. }
            | Self::BeginObject { photo, .. }
            | Self::BeginDescribe { photo, .. }
            | Self::SubmitDescribe { photo, .. }
            | Self::FindPeople { photo }
            | Self::CreatePeople { photo, .. }
            | Self::DismissPeople { photo }
            | Self::OpenSamDownload { photo }
            | Self::BeginHighlights { photo, .. }
            | Self::ApplyHighlights { photo, .. }
            | Self::CancelHighlights { photo } => *photo,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DescribeDraft {
    pub op: Combine,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DownloadStatus {
    pub done: u64,
    pub total: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AiStatus {
    #[default]
    Idle,
    Analyzing,
    Selecting,
    Refining,
}

impl AiStatus {
    pub const fn message(self) -> Option<&'static str> {
        match self {
            Self::Idle => None,
            Self::Analyzing => Some("Analyzing the photo for AI masks…"),
            Self::Selecting => Some("Selecting…"),
            Self::Refining => Some("Refining the mask's detail…"),
        }
    }

    pub const fn working(self) -> bool {
        !matches!(self, Self::Idle)
    }
}

/// Segmenter availability, current AI status and an active model download.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CreationModel {
    pub photo: PhotoRef,
    pub segmenter_available: bool,
    pub workspace: bool,
    pub status: AiStatus,
    pub download: Option<DownloadStatus>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PersonPart {
    pub key: &'static str,
    pub label: &'static str,
}

/// The candidate batch presented by the People picker. Candidate textures and selection state stay
/// with the host and view respectively.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeoplePicker {
    pub photo: PhotoRef,
    pub batch: String,
    pub pending: bool,
    pub busy: bool,
    pub candidates: usize,
    pub parts: Vec<PersonPart>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HighlightTarget {
    pub mask: u32,
    pub op: MaskOp,
}

/// A prepared highlight preview. Slider values and coverage are view-owned; the host resolves the
/// coverage texture for the values the view reports.
#[derive(Clone, Debug, PartialEq)]
pub struct HighlightReview {
    pub token: u64,
    pub photo: PhotoRef,
    pub target: Option<HighlightTarget>,
    pub initial_lo: f64,
    pub initial_feather: f64,
    pub workspace: bool,
    pub workflow_open: bool,
}
