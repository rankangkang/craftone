//! Immutable curve display data and scoped editing requests.
use crate::edit::{Scalar, Target};

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}
impl Point {
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    Parametric,
    Master,
    Red,
    Green,
    Blue,
    Luma,
}
impl Channel {
    pub fn key(self) -> &'static str {
        match self {
            Self::Parametric => "parametric",
            Self::Master => "master",
            Self::Red => "red",
            Self::Green => "green",
            Self::Blue => "blue",
            Self::Luma => "luma",
        }
    }
    pub fn from_key(key: &str) -> Option<Self> {
        Some(match key {
            "parametric" => Self::Parametric,
            "master" => Self::Master,
            "red" => Self::Red,
            "green" => Self::Green,
            "blue" => Self::Blue,
            "luma" => Self::Luma,
            _ => return None,
        })
    }
}
#[derive(Clone, Debug)]
pub struct Graph {
    pub target: Target,
    pub channel: Channel,
    pub points: Vec<Point>,
    pub line: Vec<Point>,
    pub controls: Vec<Scalar>,
}
#[derive(Clone, Copy, Debug)]
pub struct Probe {
    pub x: f64,
    pub y: f64,
    pub region: usize,
    pub amount: f64,
}
#[derive(Clone, Debug)]
pub struct Preset {
    pub name: String,
    pub builtin: bool,
}
#[derive(Clone, Debug)]
pub struct Presets {
    pub entries: Vec<Preset>,
    pub current: Option<String>,
    pub can_import: bool,
    pub can_export: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistogramStatus {
    Sampled,
    Loading,
    Unavailable,
}
pub struct Histogram {
    pub status: HistogramStatus,
    pub profile: Option<[f32; 256]>,
}
#[derive(Clone, Debug)]
pub enum Action {
    InteriorPointNotice,
    Begin,
    End { cancel: bool },
    Points(Vec<Point>),
    Parametric { region: usize, x: f64, from: f64, delta: f64 },
    Insert { interval: usize },
    ResetChannel,
    ResetAll,
    ApplyPreset(String),
    DeletePreset(String),
    SavePreset,
    ImportPresets,
    ExportPresets,
}
#[derive(Clone, Debug)]
pub struct Request {
    pub target: Target,
    pub channel: Channel,
    pub action: Action,
}
