//! Immutable Remove-tool models and typed actions.
use crate::{
    PhotoRef,
    edit::{EditPhase, Slider, SliderSpec, SpotField},
    tool_overlay,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mode {
    #[default]
    None,
    Remove,
    Fill,
    Heal,
    Clone,
}

impl Mode {
    pub const ALL: [Self; 5] = [Self::None, Self::Remove, Self::Fill, Self::Heal, Self::Clone];

    pub const fn key(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Remove => "remove",
            Self::Fill => "fill",
            Self::Heal => "heal",
            Self::Clone => "clone",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Remove => "Remove",
            Self::Fill => "Content-Aware",
            Self::Heal => "Heal",
            Self::Clone => "Clone",
        }
    }

    pub const fn tool(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Remove => "remove",
            Self::Fill => "fill",
            Self::Heal => "heal",
            Self::Clone => "clone",
        }
    }

    pub fn from_tool(tool: &str) -> Self {
        match tool {
            "remove" => Self::Remove,
            "fill" => Self::Fill,
            "heal" => Self::Heal,
            "clone" => Self::Clone,
            _ => Self::None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SpotMode {
    Remove,
    Heal,
    Clone,
    ContentAware,
}

impl SpotMode {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Remove => "Remove",
            Self::Heal => "Heal",
            Self::Clone => "Clone",
            Self::ContentAware => "Content-Aware",
        }
    }
}

pub const SIZE_SPEC: SliderSpec = SliderSpec { id: "ui.removeSize", label: "Size", min: 1.0, max: 250.0, default: 20.0, step: 1.0, decimals: 0 };
pub const FEATHER_SPEC: SliderSpec =
    SliderSpec { id: "ui.removeFeather", label: "Feather", min: 0.0, max: 100.0, default: 50.0, step: 1.0, decimals: 0 };
pub const OPACITY_SPEC: SliderSpec =
    SliderSpec { id: "ui.removeOpacity", label: "Opacity", min: 0.0, max: 100.0, default: 100.0, step: 1.0, decimals: 0 };
pub const THRESHOLD_SPEC: SliderSpec =
    SliderSpec { id: "ui.spotsThreshold", label: "Threshold", min: 0.0, max: 100.0, default: 50.0, step: 1.0, decimals: 0 };

pub const fn field_key(field: SpotField) -> &'static str {
    match field {
        SpotField::Size => "size",
        SpotField::Feather => "feather",
        SpotField::Opacity => "opacity",
    }
}

pub const fn field_label(field: SpotField) -> &'static str {
    match field {
        SpotField::Size => "Size",
        SpotField::Feather => "Feather",
        SpotField::Opacity => "Opacity",
    }
}

pub const fn field_slider_id(field: SpotField) -> &'static str {
    match field {
        SpotField::Size => "ui.removeSize",
        SpotField::Feather => "ui.removeFeather",
        SpotField::Opacity => "ui.removeOpacity",
    }
}

pub const fn field_spec(field: SpotField) -> SliderSpec {
    match field {
        SpotField::Size => SIZE_SPEC,
        SpotField::Feather => FEATHER_SPEC,
        SpotField::Opacity => OPACITY_SPEC,
    }
}

/// Spot sizes are stored as a fraction of the long edge but edited as `fraction × 1000`.
pub const fn to_display(field: SpotField, stored: f64) -> f64 {
    match field {
        SpotField::Size => stored * 1000.0,
        SpotField::Feather | SpotField::Opacity => stored,
    }
}

pub const fn to_stored(field: SpotField, display: f64) -> f64 {
    match field {
        SpotField::Size => display / 1000.0,
        SpotField::Feather | SpotField::Opacity => display,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SelectedSpot {
    pub index: usize,
    pub count: usize,
    pub mode: SpotMode,
    pub size: f64,
    pub feather: f64,
    pub opacity: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Remove {
    pub photo: PhotoRef,
    pub revision: u64,
    pub active: bool,
    pub mode: Mode,
    pub spots: usize,
    pub selected: Option<SelectedSpot>,
    pub size: Slider,
    pub feather: Slider,
    pub opacity: Slider,
    pub visualize_spots: bool,
    pub threshold: Slider,
    pub overlay: tool_overlay::Options,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpotEdit {
    pub photo: PhotoRef,
    pub spot: usize,
    pub field: SpotField,
    pub phase: EditPhase,
    /// Display units: size is 1..250, feather/opacity are 0..100.
    pub value: f64,
    pub interaction: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    SetMode { photo: PhotoRef, mode: Mode },
    FindDust { photo: PhotoRef },
    Edit(SpotEdit),
    SetBrush { photo: PhotoRef, field: SpotField, value: f64 },
    RefreshSource { photo: PhotoRef, index: usize },
    DeleteSpot { photo: PhotoRef, index: usize },
    DeleteAll { photo: PhotoRef },
    SetVisualizeSpots { photo: PhotoRef, on: bool },
    SetThreshold { photo: PhotoRef, value: f64 },
    ToolOverlay(tool_overlay::Action),
}

impl Action {
    pub fn photo(&self) -> PhotoRef {
        match self {
            Self::SetMode { photo, .. }
            | Self::FindDust { photo }
            | Self::SetBrush { photo, .. }
            | Self::RefreshSource { photo, .. }
            | Self::DeleteSpot { photo, .. }
            | Self::DeleteAll { photo }
            | Self::SetVisualizeSpots { photo, .. }
            | Self::SetThreshold { photo, .. } => *photo,
            Self::Edit(edit) => edit.photo,
            Self::ToolOverlay(action) => action.photo,
        }
    }
}
