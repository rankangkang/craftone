//! Photo Merge options, view state, and user intents.

/// The four Photo Merge commands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MergeMode {
    #[default]
    Hdr,
    Panorama,
    HdrPanorama,
    Stack,
}

impl MergeMode {
    pub const ALL: [Self; 4] = [Self::Hdr, Self::Panorama, Self::HdrPanorama, Self::Stack];

    pub fn from_command(command: &str) -> Option<Self> {
        match command {
            "merge.hdr" => Some(Self::Hdr),
            "merge.panorama" => Some(Self::Panorama),
            "merge.hdrPanorama" => Some(Self::HdrPanorama),
            "merge.stack" => Some(Self::Stack),
            _ => None,
        }
    }

    pub fn command(self) -> &'static str {
        match self {
            Self::Hdr => "merge.hdr",
            Self::Panorama => "merge.panorama",
            Self::HdrPanorama => "merge.hdrPanorama",
            Self::Stack => "merge.stack",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Hdr => "HDR Merge Preview",
            Self::Panorama => "Panorama Merge Preview",
            Self::HdrPanorama => "HDR Panorama Merge Preview",
            Self::Stack => "Image Stack Preview",
        }
    }

    pub fn is_hdr(self) -> bool {
        matches!(self, Self::Hdr | Self::HdrPanorama)
    }

    pub fn is_pano(self) -> bool {
        matches!(self, Self::Panorama | Self::HdrPanorama)
    }
}

/// How much movement between bracket frames HDR deghosting removes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Deghost {
    #[default]
    None,
    Low,
    Medium,
    High,
}

impl Deghost {
    pub const ALL: [Self; 4] = [Self::None, Self::Low, Self::Medium, Self::High];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.as_str() == value)
    }
}

/// Panorama projection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Projection {
    #[default]
    Auto,
    Spherical,
    Cylindrical,
    Perspective,
}

impl Projection {
    pub const ALL: [Self; 4] = [Self::Auto, Self::Spherical, Self::Cylindrical, Self::Perspective];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Spherical => "spherical",
            Self::Cylindrical => "cylindrical",
            Self::Perspective => "perspective",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.as_str() == value)
    }
}

/// Image-stack combination method.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StackMode {
    #[default]
    Focus,
    Mean,
    RobustMean,
    Median,
    Add,
    Lighten,
    Darken,
    Screen,
    StarTrails,
}

impl StackMode {
    pub const ALL: [Self; 9] =
        [Self::Focus, Self::Mean, Self::RobustMean, Self::Median, Self::Add, Self::Lighten, Self::Darken, Self::Screen, Self::StarTrails];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Focus => "focus",
            Self::Mean => "mean",
            Self::RobustMean => "robustMean",
            Self::Median => "median",
            Self::Add => "add",
            Self::Lighten => "lighten",
            Self::Darken => "darken",
            Self::Screen => "screen",
            Self::StarTrails => "starTrails",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.as_str() == value)
    }
}

/// The file a finished merge adds to the library.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Master {
    #[default]
    Auto,
    Dng32,
    Tiff32,
}

impl Master {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Dng32, Self::Tiff32];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Dng32 => "dng32",
            Self::Tiff32 => "tiff32",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|master| master.as_str() == value)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BrushAction {
    #[default]
    Keep,
    Exclude,
}

impl BrushAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Keep => "keep",
            Self::Exclude => "exclude",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "keep" => Some(Self::Keep),
            "exclude" => Some(Self::Exclude),
            _ => None,
        }
    }
}

/// One source-selection stroke, in normalized upright image coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    /// One-based source position.
    pub source: usize,
    pub action: BrushAction,
    /// Fraction of the shorter side of the image.
    pub radius: f32,
    pub points: Vec<[f32; 2]>,
}

/// Dialog draft and the parameters of the `merge.*` commands.
#[derive(Clone, Debug, PartialEq)]
pub struct MergeOptions {
    /// `"merge.hdr"`, `"merge.panorama"`, `"merge.hdrPanorama"`, or `"merge.stack"`.
    pub command: String,
    pub mode: StackMode,
    pub dark_frame: Option<usize>,
    pub gap_pixels: u8,
    pub trail_decay: u8,
    pub sequence: bool,
    pub master: Master,
    pub strokes: Vec<Stroke>,
    pub disabled: Vec<usize>,
    pub align: bool,
    /// `none` | `low` | `medium` | `high`.
    pub deghost: String,
    pub show_overlay: bool,
    pub auto_settings: bool,
    pub stack: bool,
    /// `auto` | `spherical` | `cylindrical` | `perspective`.
    pub projection: String,
    pub boundary_warp: f64,
    pub auto_crop: bool,
    pub fill_edges: bool,
    /// HDR panorama: photos per bracket (0 = from EXIF).
    pub bracket: u32,
    pub max_megapixels: Option<f64>,
    /// The 100% comparison source; preview-only and never saved in preferences.
    pub inspect_source: Option<usize>,
}

impl Default for MergeOptions {
    fn default() -> Self {
        Self {
            command: "merge.hdr".into(),
            mode: StackMode::Focus,
            dark_frame: None,
            gap_pixels: 0,
            trail_decay: 0,
            sequence: false,
            master: Master::Auto,
            strokes: Vec::new(),
            disabled: Vec::new(),
            align: true,
            deghost: "none".into(),
            show_overlay: false,
            auto_settings: true,
            stack: false,
            projection: "auto".into(),
            boundary_warp: 0.0,
            auto_crop: true,
            fill_edges: false,
            bracket: 0,
            max_megapixels: None,
            inspect_source: None,
        }
    }
}

impl MergeOptions {
    pub fn for_command(command: &str) -> Self {
        Self { command: command.into(), ..Self::default() }
    }

    pub fn merge_mode(&self) -> MergeMode {
        MergeMode::from_command(&self.command).unwrap_or(MergeMode::Hdr)
    }

    pub fn title(&self) -> &'static str {
        match self.command.as_str() {
            "merge.stack" => "Image Stack Preview",
            "merge.panorama" => "Panorama Merge Preview",
            "merge.hdrPanorama" => "HDR Panorama Merge Preview",
            _ => "HDR Merge Preview",
        }
    }

    pub fn is_hdr(&self) -> bool {
        matches!(self.command.as_str(), "merge.hdr" | "merge.hdrPanorama")
    }

    pub fn is_pano(&self) -> bool {
        matches!(self.command.as_str(), "merge.panorama" | "merge.hdrPanorama")
    }

    /// Whether a one-based source may take part in the merge.
    pub fn source_enabled(&self, source: usize) -> bool {
        self.dark_frame != Some(source) && !self.disabled.contains(&source)
    }

    /// The middle available source, used when 100% comparison is switched on.
    pub fn default_inspection_source(&self, source_count: usize) -> Option<usize> {
        let middle = source_count / 2 + 1;
        (1..=source_count).filter(|source| self.source_enabled(*source)).min_by_key(|source| source.abs_diff(middle))
    }
}

/// A photo in the merge source-list snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourcePhoto {
    pub id: u64,
    /// `None` when the catalog no longer holds the photo.
    pub name: Option<String>,
}

/// View state of the 100% source/result comparison.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InspectionState {
    /// Normalized point of the image at the middle of the pane.
    pub center: Option<[f64; 2]>,
    /// Physical-pixel pane dimensions the host last rendered.
    pub pane: [usize; 2],
}

/// Draft of an in-progress source brush stroke.
#[derive(Clone, Debug, PartialEq)]
pub struct BrushState {
    pub enabled: bool,
    pub source: usize,
    pub action: BrushAction,
    pub radius: f64,
    pub x: f64,
    pub y: f64,
    pub points: Vec<[f32; 2]>,
}

impl Default for BrushState {
    fn default() -> Self {
        Self { enabled: false, source: 1, action: BrushAction::Keep, radius: 5.0, x: 50.0, y: 50.0, points: Vec::new() }
    }
}

/// Typed statistics of the latest preview.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PreviewInfo {
    pub used: usize,
    /// Full paths reported for panorama photos that were left out.
    pub omitted: Vec<String>,
    /// Every omitted photo, including entries that carried no path.
    pub omitted_total: usize,
    pub projection: String,
    pub fov: [f64; 2],
    pub ev: Vec<f64>,
    pub frames: usize,
    pub unaligned: usize,
    pub linear_reason: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BusyState {
    /// Fraction and stage of an active preview merge.
    pub preview_progress: Option<f32>,
    pub preview_stage: Option<String>,
    pub updating: bool,
    pub merging: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PreviewState {
    pub has_image: bool,
    /// The preview was made with the current options and no replacement is running.
    pub current: bool,
    pub info: Option<PreviewInfo>,
}

/// Complete draft state of the Photo Merge dialog.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ViewState {
    pub options: MergeOptions,
    /// Fitted (`None`) or zoomed/pointed comparison in normalized image coordinates.
    pub zoom: Option<(f32, f32)>,
    pub inspection: InspectionState,
    pub brush: BrushState,
    pub busy: BusyState,
    pub preview: PreviewState,
    pub error: Option<String>,
}

impl ViewState {
    /// Apply a draft-only intent to this view.
    pub fn apply(&mut self, intent: &Intent) -> bool {
        intent.apply(self)
    }
}

/// User intentions the dialog can express without touching the session.
#[derive(Clone, Debug, PartialEq)]
pub enum Intent {
    SetOptions(MergeOptions),
    UndoStroke,
    PlaceDab { source: usize, action: BrushAction, radius: f32, x: f64, y: f64 },
    ToggleInspection { enabled: bool, source_count: usize },
    Zoom(Option<(f32, f32)>),
    Pan { x: f64, y: f64 },
    Submit,
    Cancel,
}

impl Intent {
    /// Apply a draft-only intent. Submit and Cancel are host actions and return `false`.
    pub fn apply(&self, view: &mut ViewState) -> bool {
        match self {
            Self::SetOptions(options) => {
                if view.options == *options {
                    false
                } else {
                    view.options = options.clone();
                    true
                }
            }
            Self::UndoStroke => view.options.strokes.pop().is_some(),
            Self::PlaceDab { source, action, radius, x, y } => {
                view.options.strokes.push(Stroke {
                    source: *source,
                    action: *action,
                    radius: *radius / 100.0,
                    points: vec![[(*x / 100.0) as f32, (*y / 100.0) as f32]],
                });
                true
            }
            Self::ToggleInspection { enabled, source_count } => {
                if *enabled {
                    view.brush.enabled = false;
                    view.inspection.center = view.zoom.map(|(x, y)| [f64::from(x), f64::from(y)]);
                    view.options.inspect_source = view.options.default_inspection_source(*source_count);
                    view.options.inspect_source.is_some()
                } else {
                    view.options.inspect_source.take().is_some()
                }
            }
            Self::Zoom(zoom) => {
                if view.zoom == *zoom {
                    false
                } else {
                    view.zoom = *zoom;
                    true
                }
            }
            Self::Pan { x, y } => {
                let Some(center) = view.inspection.center.as_mut() else { return false };
                center[0] = (center[0] + x).clamp(0.0, 1.0);
                center[1] = (center[1] + y).clamp(0.0, 1.0);
                true
            }
            Self::Submit | Self::Cancel => false,
        }
    }
}

/// A numeric control without a dependency on the engine or develop crates.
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

pub const BRACKET: SliderSpec =
    SliderSpec { id: "merge.bracket", label: "Photos per bracket (0 = auto)", min: 0.0, max: 9.0, default: 0.0, step: 1.0, decimals: 0 };
pub const BOUNDARY_WARP: SliderSpec =
    SliderSpec { id: "merge.boundaryWarp", label: "Boundary Warp", min: 0.0, max: 100.0, default: 0.0, step: 1.0, decimals: 0 };
pub const DECAY: SliderSpec = SliderSpec { id: "merge.trailDecay", label: "Fade per frame (%)", max: 100.0, ..BRACKET };
pub const GAP: SliderSpec = SliderSpec { id: "merge.gapPixels", label: "Fill gaps (px)", max: 8.0, ..BRACKET };
pub const BRUSH_RADIUS: SliderSpec =
    SliderSpec { id: "merge.brushRadius", label: "Radius (%)", min: 1.0, max: 50.0, default: 5.0, step: 1.0, decimals: 0 };
pub const BRUSH_X: SliderSpec =
    SliderSpec { id: "merge.brushX", label: "Horizontal (%)", min: 0.0, max: 100.0, default: 50.0, step: 1.0, decimals: 0 };
pub const BRUSH_Y: SliderSpec = SliderSpec { id: "merge.brushY", label: "Vertical (%)", ..BRUSH_X };
