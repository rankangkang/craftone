//! Data exchanged by the photo workspace and its session adapter.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

/// No photo objects or settings are cloned to paint the status line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub selected: usize,
    pub visible: usize,
    pub filtered_total: Option<usize>,
    pub dimensions: Option<[u32; 2]>,
    pub syncing: bool,
    pub has_tasks: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuickFilter {
    Picks,
    FourOrMore,
    Unrated,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FilterKey {
    pub filter: QuickFilter,
    pub selected: bool,
}

/// A catalog-local id alone cannot identify pixels after a library switch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PhotoRef {
    pub library: u64,
    pub id: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Thumbnail {
    pub photo: PhotoRef,
    pub long_edge: usize,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum DisplayMode {
    #[default]
    Standard,
    Hdr,
    P3,
}

impl DisplayMode {
    pub fn name(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Hdr => "hdr",
            Self::P3 => "p3",
        }
    }
}

/// The visible rectangle in physical pixels of a virtual, zoomed image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrecisionRequest {
    pub photo: PhotoRef,
    pub mode: DisplayMode,
    pub size: [usize; 2],
    pub origin: [usize; 2],
    pub extent: [usize; 2],
}

/// The packing step borrows the render's RGB samples on the worker. The host
/// owns the resulting platform texture or upload buffer.
pub enum DisplayPixels<'a> {
    DisplayP3(&'a [u16]),
    ExtendedLinearP3(&'a [f32]),
}

mod photos;
pub use photos::*;
pub mod bottombar;
pub mod chips;
pub mod edit;
pub mod empty_library;
pub mod filterbar;
pub mod geometry;
pub mod i18n;
pub mod library_problem;
pub mod notices;
pub mod saved;
pub mod strip;
pub mod tools;
pub mod topbar;

pub mod files;
pub mod host;

pub mod activity;
pub mod map;
pub mod people;
pub mod printing;

/// Active photo title and badge data borrowed for one header.
pub struct Heading<'a> {
    pub title: &'a str,
    pub format: &'a str,
    pub preview_only: Option<&'a str>,
}
pub struct Filters {
    pub active: bool,
    pub count: usize,
}
pub struct Search<'a> {
    pub library: u64,
    pub text: &'a str,
}

pub mod curve;

pub mod dialogs;

pub mod denoise;

pub mod optics;

pub mod aidefringe;

pub mod lens_blur;

pub mod mixer;

pub mod grading;

pub mod header;

pub mod white_balance;

pub mod light;

pub mod zones;

pub mod color;

pub mod channel_mixer;

pub mod editor;

pub mod mask_effects;
pub mod masking;

pub mod bursts;
pub mod crop;
pub mod detail;
pub mod histogram;
pub mod info;
pub mod keyword_list;
pub mod keywords;
pub mod negative;
pub mod pixel_values;
pub mod presets;
pub mod red_eye;
pub mod remove;
pub mod scopes;
pub mod settings;
pub mod sidebar;
pub mod tool_overlay;
