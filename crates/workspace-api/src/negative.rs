//! Convert Negative display models and typed actions.
use crate::{PhotoRef, edit::Slider};

/// The Simple panel's sliders.
pub const SIMPLE: [&str; 6] =
    ["negative.exposure", "negative.brightness", "negative.contrast", "negative.temp", "negative.tint", "negative.saturation"];

/// The tone sliders Advanced adds.
pub const ADVANCED: [&str; 7] =
    ["negative.highlights", "negative.shadows", "negative.whites", "negative.blacks", "negative.fade", "negative.glow", "negative.range"];

pub const TONES: [(&str, &str); 13] = [
    ("lab_standard", "Lab Standard"),
    ("lab_soft", "Lab Soft"),
    ("lab_hard", "Lab Hard"),
    ("lab_highlight_soft", "Lab Highlight Soft"),
    ("lab_highlight_hard", "Lab Highlight Hard"),
    ("lab_shadow_soft", "Lab Shadow Soft"),
    ("lab_shadow_hard", "Lab Shadow Hard"),
    ("linear", "Linear"),
    ("linear_deep", "Linear Deep"),
    ("linear_flat", "Linear Flat"),
    ("cinematic", "Cinematic"),
    ("cinematic_flat", "Cinematic Flat"),
    ("cinematic_rich", "Cinematic Rich"),
];
pub const LOOKS: [(&str, &str); 5] =
    [("neutral", "Neutral"), ("lab_warm", "Lab Warm"), ("lab_cool", "Lab Cool"), ("print", "Print"), ("clean", "Clean")];
pub const WBS: [(&str, &str); 4] = [("as_is", "As Shot"), ("warm", "Warm"), ("cool", "Cool"), ("tungsten_film", "Tungsten Film")];
pub const BALANCES: [(&str, &str); 2] = [("neutral", "Neutral"), ("scene", "Scene Color")];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Picker {
    Base,
    Gray,
}

impl Picker {
    pub const fn tool(self) -> &'static str {
        match self {
            Self::Base => "negBase",
            Self::Gray => "negGray",
        }
    }

    pub const fn clear_id(self) -> &'static str {
        match self {
            Self::Base => "negative-clearBase",
            Self::Gray => "negative-clearGray",
        }
    }

    pub const fn clear_name(self) -> &'static str {
        match self {
            Self::Base => "Clear Film Base",
            Self::Gray => "Clear Gray Point",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Base => "Film Base",
            Self::Gray => "Gray Point",
        }
    }

    pub const fn swatch_name(self) -> &'static str {
        match self {
            Self::Base => "Film Base color",
            Self::Gray => "Gray Point color",
        }
    }

    pub const fn hint(self) -> &'static str {
        match self {
            Self::Base => "Pick the film base from the unexposed border",
            Self::Gray => "Pick something that should be gray",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Balance {
    Neutral,
    Scene,
}

impl Balance {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Neutral => "neutral",
            Self::Scene => "scene",
        }
    }
}

/// One photo's Convert Negative display state.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub photo: PhotoRef,
    pub active: bool,
    pub enabled: bool,
    pub advanced: bool,
    pub hidden: bool,
    pub shown: bool,
    pub preset: String,
    pub presets: Vec<&'static str>,
    pub base: Option<[f64; 3]>,
    pub base_rgb: Option<[u8; 3]>,
    pub base_fallback: &'static str,
    pub gray: Option<[f64; 3]>,
    pub gray_rgb: Option<[u8; 3]>,
    pub gray_fallback: &'static str,
    pub measure_neutral: bool,
    pub tone: String,
    pub tone_default: &'static str,
    pub look: String,
    pub look_default: &'static str,
    pub wb: String,
    pub border_percent: f64,
    pub simple: Vec<Slider>,
    pub advanced_rows: Vec<Slider>,
    pub selection_count: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    pub photo: PhotoRef,
    pub control: &'static str,
    pub phase: crate::edit::EditPhase,
    pub value: f64,
    pub interaction: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Enabled(bool),
    Advanced(bool),
    Preset(String),
    Balance(Balance),
    Tone(Option<String>),
    Look(Option<String>),
    Wb(String),
    ClearBase,
    ClearGray,
    Measure,
    MeasureRoll,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Set { photo: PhotoRef, change: Change },
    ArmSelector { photo: PhotoRef, picker: Picker },
    ClearTool,
    Done,
    Edit(Edit),
}
