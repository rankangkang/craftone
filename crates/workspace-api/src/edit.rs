//! Stateless presentation values and requests for the develop workspace.
use crate::PhotoRef;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Parameter {
    pub id: &'static str,
    pub value: f64,
    pub default: f64,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    /// Normalized by the engine. Temperature is not a linear track.
    pub position: f64,
    pub enabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    Position(f64),
    Nudge(f64),
    /// Parsed finite display input; the runtime applies the registered control's steps and range.
    Typed(f64),
    Reset,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Input {
    pub begin: bool,
    pub motion: Option<Motion>,
    pub end: bool,
    pub cancel: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Object {
    Global,
    Mask(u32),
    Component(u32, usize),
    Spot(usize),
    Eye(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Target {
    pub photo: PhotoRef,
    pub object: Object,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gesture {
    pub target: Target,
    pub control: String,
    pub serial: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Adjustment<'a> {
    Global(&'a str),
    Temperature,
    Tint,
    Mask(u32, &'a str),
    Feather(u32, usize),
    Spot(usize, SpotField),
    Eye(usize, &'a str),
    CurvePoint { mask: u32, channel: &'a str, point: usize, axis: usize },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpotField {
    Size,
    Feather,
    Opacity,
}

impl Adjustment<'_> {
    pub fn object(self) -> Object {
        match self {
            Self::Global(_) | Self::Temperature | Self::Tint => Object::Global,
            Self::Mask(id, _) | Self::CurvePoint { mask: id, .. } => Object::Mask(id),
            Self::Feather(id, i) => Object::Component(id, i),
            Self::Spot(i, _) => Object::Spot(i),
            Self::Eye(i, _) => Object::Eye(i),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Transfer {
    Copy,
    Paste,
    Sync,
}

#[derive(Clone, Copy, Debug)]
pub struct Settings<'a> {
    pub action: Transfer,
    pub groups: &'a [String],
    pub replace: bool,
    pub preview: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub added: u64,
    pub updated: u64,
    pub removed: u64,
    pub unchanged: u64,
    pub conflicts: u64,
    pub skipped: u64,
    pub outside: bool,
    pub unavailable: bool,
    pub no_source: bool,
    pub incompatible: bool,
}
#[derive(Clone, Debug)]
pub struct Destination {
    pub photo: u64,
    pub masks: Counts,
    pub spots: Counts,
}
#[derive(Clone, Debug)]
pub struct LocalPreview {
    pub total: Counts,
    pub photos: Vec<Destination>,
}

/// Presentation hints for the original coloured tracks, independent of develop types.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ramp {
    Plain,
    Temp,
    Tint,
    Gradient { from: &'static str, to: &'static str },
    Hue { band: u8 },
    Sat { band: u8 },
    Lum { band: u8 },
    Rainbow,
}
#[derive(Clone, Debug)]
pub struct Scalar {
    pub parameter: Parameter,
    pub label: &'static str,
    /// The exact displayed control id when it differs from the template parameter id.
    pub id: Option<String>,
    /// A fuller screen-reader name when the caption alone is ambiguous, such as `"Red (Hue)"`.
    pub spoken: Option<&'static str>,
    pub shown: String,
    pub ramp: Ramp,
}

/// The range and formatting of one linear numeric control, independent of its engine spec.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliderSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub step: f64,
    pub decimals: u8,
}

impl SliderSpec {
    pub fn clamp(&self, value: f64) -> f64 {
        if value.is_finite() { value.clamp(self.min, self.max) } else { self.default }
    }

    pub fn parameter(&self, value: f64, enabled: bool) -> Parameter {
        let value = self.clamp(value);
        let span = (self.max - self.min).max(1e-12);
        Parameter {
            id: self.id,
            value,
            default: self.default,
            min: self.min,
            max: self.max,
            step: self.step,
            position: ((value - self.min) / span).clamp(0.0, 1.0),
            enabled,
        }
    }

    pub fn shown(&self, value: f64) -> String {
        let text = format!("{:.*}", usize::from(self.decimals), value);
        if value.is_finite() && !text.bytes().any(|b| matches!(b, b'1'..=b'9')) {
            return text.trim_start_matches('-').to_string();
        }
        if value > 0.0 && self.min < 0.0 { format!("+{text}") } else { text }
    }

    pub fn slider(&self, value: f64, enabled: bool) -> Slider {
        Slider {
            parameter: self.parameter(value, enabled),
            label: self.label,
            shown: self.shown(self.clamp(value)),
            decimals: self.decimals,
            ramp: Ramp::Plain,
            control: None,
        }
    }

    pub fn nudge_unit(&self) -> f64 {
        let step = self.step.max(1e-9);
        ((self.max - self.min) / 200.0 / step).round().max(1.0) * step
    }

    pub fn typed(&self, text: &str) -> Option<f64> {
        let text = text.trim().replace(',', ".");
        let text = text.trim_end_matches(|c: char| matches!(c, '%' | '°' | 'K' | 'k') || c.is_whitespace());
        let value = text.parse::<f64>().ok().filter(|value| value.is_finite())?;
        let step = self.step.max(1e-9);
        Some(((value / step).round() * step).clamp(self.min, self.max))
    }
}

/// A numeric slider's presentation and exact development control target.
#[derive(Clone, Debug, PartialEq)]
pub struct Slider {
    pub parameter: Parameter,
    pub label: &'static str,
    pub shown: String,
    pub decimals: u8,
    pub ramp: Ramp,
    /// The exact control id when the command target differs from the template slider id.
    pub control: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditPhase {
    Begin,
    Live,
    Commit,
    /// A whole gesture (begin, edit, end) submitted at once.
    Set,
    /// A one-shot edit that opens and closes no interaction of its own.
    Direct,
    End,
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BasicSection {
    Effects,
    Calibration,
}
#[derive(Clone, Debug)]
pub struct Basic {
    pub photo: PhotoRef,
    pub effects: Vec<Scalar>,
    pub calibration: Vec<Scalar>,
    pub vignette: usize,
}

#[derive(Clone, Debug)]
pub struct SectionChange {
    pub photo: PhotoRef,
    pub section: String,
    pub enabled: bool,
}
