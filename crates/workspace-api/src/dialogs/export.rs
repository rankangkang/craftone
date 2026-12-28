//! Export dialog models, defaults, number specs, and pure formatting helpers.

/// Width of the label column in core dialogs.
pub const LABEL_W: f32 = 78.0;

pub const TIFF_LZW_NOTE_16: &str =
    "At 16 bit, LZW is often larger than no compression, and larger and slower than ZIP. Use it only if other software needs LZW.";
pub const TIFF_LZW_NOTE: &str =
    "LZW is usually larger and slower than ZIP, and can be larger than no compression. Use it only if other software needs LZW.";

pub const SUBFOLDER_NO_ALBUM_TO_FOLDER: &str = "The library isn't showing an album, so {album} in the subfolder is left empty: the files go straight into the export folder. Open the album, then export.";
pub const SUBFOLDER_NO_ALBUM_TO_ORIGINALS: &str = "The library isn't showing an album, so {album} in the subfolder is left empty: each file goes straight into its original photo's folder. Open the album, then export.";
pub const SUBFOLDER_NO_ALBUM_PART: &str = "The library isn't showing an album, so {album} in the subfolder is left empty: the rest of the subfolder still applies. Open the album, then export.";
pub const SUBFOLDER_ALBUM_NAME_EMPTY_TO_FOLDER: &str = "The album's name has nothing that can be used in a folder name, so {album} in the subfolder is left empty: the files go straight into the export folder. Rename the album, then export.";
pub const SUBFOLDER_ALBUM_NAME_EMPTY_TO_ORIGINALS: &str = "The album's name has nothing that can be used in a folder name, so {album} in the subfolder is left empty: each file goes straight into its original photo's folder. Rename the album, then export.";
pub const SUBFOLDER_ALBUM_NAME_EMPTY_PART: &str = "The album's name has nothing that can be used in a folder name, so {album} in the subfolder is left empty: the rest of the subfolder still applies. Rename the album, then export.";

pub const SUBFOLDER_ALBUM_WARNINGS: &[&str] = &[
    SUBFOLDER_NO_ALBUM_TO_FOLDER,
    SUBFOLDER_NO_ALBUM_TO_ORIGINALS,
    SUBFOLDER_NO_ALBUM_PART,
    SUBFOLDER_ALBUM_NAME_EMPTY_TO_FOLDER,
    SUBFOLDER_ALBUM_NAME_EMPTY_TO_ORIGINALS,
    SUBFOLDER_ALBUM_NAME_EMPTY_PART,
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ExportFormat {
    #[default]
    Jpeg,
    Png,
    Tiff,
    Psd,
    Webp,
    Avif,
    Jxl,
    Original,
    Dng,
    RenderedDng,
}

impl ExportFormat {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.to_ascii_lowercase().as_str() {
            "jpeg" | "jpg" => Self::Jpeg,
            "png" => Self::Png,
            "tiff" | "tif" => Self::Tiff,
            "psd" => Self::Psd,
            "webp" => Self::Webp,
            "avif" => Self::Avif,
            "jxl" | "jpegxl" | "jpeg-xl" | "jpeg_xl" => Self::Jxl,
            "original" => Self::Original,
            "dng" => Self::Dng,
            "rendereddng" | "renderdng" | "render-dng" | "lineardng" => Self::RenderedDng,
            _ => return None,
        })
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::Tiff => "tif",
            Self::Psd => "psd",
            Self::Webp => "webp",
            Self::Avif => "avif",
            Self::Jxl => "jxl",
            Self::Original => "",
            Self::Dng | Self::RenderedDng => "dng",
        }
    }

    pub fn is_rendered(self) -> bool {
        !matches!(self, Self::Original | Self::Dng)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ResizeMode {
    #[default]
    LongEdge,
    ShortEdge,
    Width,
    Height,
    WidthHeight,
    Dimensions,
    Megapixels,
    Percent,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Resize {
    pub mode: ResizeMode,
    pub value: f32,
    pub height: u32,
    pub dont_enlarge: bool,
}

impl Default for Resize {
    fn default() -> Self {
        Self { mode: ResizeMode::LongEdge, value: 2048.0, height: 2048, dont_enlarge: true }
    }
}

impl Resize {
    pub fn long_edge(px: u32) -> Self {
        Self { value: px as f32, ..Self::default() }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Conflict {
    #[default]
    Unique,
    Overwrite,
    Skip,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DestinationMode {
    #[default]
    SpecificFolder,
    SameAsOriginal,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SharpenFor {
    #[default]
    None,
    Screen,
    Matte,
    Glossy,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SharpenAmount {
    Low,
    #[default]
    Standard,
    High,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MetadataPolicy {
    #[default]
    All,
    AllExceptCamera,
    Copyright,
    None,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum HdrCurve {
    #[default]
    Pq,
    Hlg,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DngCompression {
    #[default]
    Lossless,
    Deflate,
    Uncompressed,
    Lossy,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum JxlEffort {
    Fast,
    #[default]
    Normal,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PngCompression {
    None,
    #[default]
    Fast,
    Default,
    Best,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TiffCompression {
    None,
    Lzw,
    #[default]
    Deflate,
    PackBits,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum OutputSpace {
    #[default]
    Srgb,
    DisplayP3,
    AdobeRgb,
    ProPhoto,
    Rec2020,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum OutputDepth {
    #[default]
    U8,
    U16,
    F32Linear,
    F32Hdr,
}

/// Background used when a transparent source is flattened for export.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MatteColor {
    #[default]
    White,
    Black,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CopyrightStatus {
    #[default]
    Unknown,
    Copyrighted,
    PublicDomain,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RightsOverride {
    pub creator: Option<String>,
    pub copyright: Option<String>,
    pub copyright_status: Option<CopyrightStatus>,
    pub usage_terms: Option<String>,
    pub copyright_url: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WatermarkAnchor {
    TopLeft,
    Top,
    TopRight,
    Left,
    Center,
    Right,
    BottomLeft,
    Bottom,
    #[default]
    BottomRight,
}

pub const WM_POSITIONS: [(WatermarkAnchor, &str); 9] = [
    (WatermarkAnchor::TopLeft, "↖"),
    (WatermarkAnchor::Top, "↑"),
    (WatermarkAnchor::TopRight, "↗"),
    (WatermarkAnchor::Left, "←"),
    (WatermarkAnchor::Center, "•"),
    (WatermarkAnchor::Right, "→"),
    (WatermarkAnchor::BottomLeft, "↙"),
    (WatermarkAnchor::Bottom, "↓"),
    (WatermarkAnchor::BottomRight, "↘"),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Watermark {
    pub text: String,
    pub photo_tags: bool,
    pub vertical: bool,
    pub size: f32,
    pub opacity: f32,
    pub anchor: WatermarkAnchor,
    pub inset_x: f32,
    pub inset_y: f32,
    pub rotation: u16,
    pub color: [u8; 3],
    pub shadow: bool,
    pub image: String,
    pub image_width: f32,
}

impl Default for Watermark {
    fn default() -> Self {
        Self {
            text: String::new(),
            photo_tags: false,
            vertical: false,
            size: 0.035,
            opacity: 0.7,
            anchor: WatermarkAnchor::BottomRight,
            inset_x: 0.025,
            inset_y: 0.025,
            rotation: 0,
            color: [255; 3],
            shadow: true,
            image: String::new(),
            image_width: 0.2,
        }
    }
}

impl Watermark {
    pub fn uses_photo_tags(&self) -> bool {
        self.photo_tags && self.image.trim().is_empty() && self.text.contains('{')
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExportOptions {
    pub format: ExportFormat,
    pub quality: u8,
    pub resize: Option<Resize>,
    pub ppi: u16,
    pub limit_kb: Option<u32>,
    pub sharpen: SharpenFor,
    pub sharpen_amount: SharpenAmount,
    pub naming: String,
    pub start_number: u32,
    pub destination_mode: DestinationMode,
    pub subfolder: String,
    pub conflict: Conflict,
    pub tiff_compression: TiffCompression,
    pub png_compression: PngCompression,
    pub dng_compression: DngCompression,
    pub metadata: MetadataPolicy,
    pub remove_location: bool,
    pub rights: Option<RightsOverride>,
    pub watermark: Option<Watermark>,
    pub color_space: OutputSpace,
    pub bit_depth: Option<u8>,
    pub hdr: bool,
    pub jxl_lossless: bool,
    pub jxl_effort: JxlEffort,
    pub jxl_progressive: bool,
    pub add_to_photos: bool,
    pub photos_album: String,
    pub hdr_transfer: HdrCurve,
    pub preserve_alpha: bool,
    pub jpeg_matte: MatteColor,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            format: ExportFormat::Jpeg,
            quality: 90,
            resize: None,
            ppi: 240,
            limit_kb: None,
            sharpen: SharpenFor::None,
            sharpen_amount: SharpenAmount::Standard,
            naming: "{name}".into(),
            start_number: 1,
            destination_mode: DestinationMode::SpecificFolder,
            subfolder: String::new(),
            conflict: Conflict::Unique,
            tiff_compression: TiffCompression::Deflate,
            png_compression: PngCompression::Fast,
            dng_compression: DngCompression::Lossless,
            metadata: MetadataPolicy::All,
            remove_location: false,
            rights: None,
            watermark: None,
            color_space: OutputSpace::Srgb,
            bit_depth: None,
            hdr: false,
            jxl_lossless: false,
            jxl_effort: JxlEffort::Normal,
            jxl_progressive: false,
            add_to_photos: false,
            photos_album: String::new(),
            hdr_transfer: HdrCurve::Pq,
            preserve_alpha: false,
            jpeg_matte: MatteColor::White,
        }
    }
}

impl ExportOptions {
    pub fn effective_depth(&self) -> OutputDepth {
        match (self.format, self.bit_depth) {
            (ExportFormat::Jpeg | ExportFormat::Webp | ExportFormat::Original | ExportFormat::Dng, _) => OutputDepth::U8,
            (ExportFormat::Png, _) if self.hdr => OutputDepth::F32Hdr,
            (ExportFormat::Png, Some(16 | 32)) => OutputDepth::U16,
            (ExportFormat::Png, _) => OutputDepth::U8,
            (ExportFormat::Tiff, Some(8)) => OutputDepth::U8,
            (ExportFormat::Tiff, Some(32)) if self.hdr => OutputDepth::F32Hdr,
            (ExportFormat::Tiff, Some(32)) => OutputDepth::F32Linear,
            (ExportFormat::Tiff, _) => OutputDepth::U16,
            (ExportFormat::RenderedDng, _) if self.hdr => OutputDepth::F32Hdr,
            (ExportFormat::RenderedDng, _) => OutputDepth::F32Linear,
            (ExportFormat::Psd, Some(8)) => OutputDepth::U8,
            (ExportFormat::Psd, _) => OutputDepth::U16,
            (ExportFormat::Avif, _) if self.hdr => OutputDepth::F32Hdr,
            (ExportFormat::Avif, Some(10 | 16 | 32)) => OutputDepth::U16,
            (ExportFormat::Avif, _) => OutputDepth::U8,
            (ExportFormat::Jxl, _) if self.hdr => OutputDepth::F32Hdr,
            (ExportFormat::Jxl, Some(10 | 16 | 32)) => OutputDepth::U16,
            (ExportFormat::Jxl, _) => OutputDepth::U8,
        }
    }

    pub fn bit_depths(format: ExportFormat) -> &'static [(u8, &'static str)] {
        match format {
            ExportFormat::Jpeg | ExportFormat::Webp | ExportFormat::Original | ExportFormat::Dng => &[(8, "8-bit")],
            ExportFormat::Png => &[(8, "8-bit"), (16, "16-bit")],
            ExportFormat::Tiff => &[(16, "16-bit"), (8, "8-bit"), (32, "32-bit float")],
            ExportFormat::Psd => &[(16, "16-bit"), (8, "8-bit")],
            ExportFormat::RenderedDng => &[(16, "16-bit float")],
            ExportFormat::Avif => &[(8, "8-bit"), (10, "10-bit")],
            ExportFormat::Jxl => &[(8, "8-bit"), (16, "16-bit")],
        }
    }

    pub fn hdr_output(&self) -> bool {
        self.hdr
            && matches!(
                (self.format, self.bit_depth),
                (ExportFormat::Jpeg | ExportFormat::Avif | ExportFormat::Png | ExportFormat::Jxl, _) | (ExportFormat::Tiff, Some(32))
            )
    }

    pub fn effective_space(&self) -> OutputSpace {
        match self.format {
            ExportFormat::Avif | ExportFormat::Png | ExportFormat::Jxl if self.hdr => OutputSpace::Rec2020,
            ExportFormat::Avif => OutputSpace::Srgb,
            ExportFormat::Jxl if !self.jxl_lossless && matches!(self.color_space, OutputSpace::AdobeRgb | OutputSpace::ProPhoto) => {
                OutputSpace::Rec2020
            }
            _ => self.color_space,
        }
    }
}

pub fn tiff_lzw_note(o: &ExportOptions) -> Option<&'static str> {
    if o.format != ExportFormat::Tiff || o.tiff_compression != TiffCompression::Lzw {
        return None;
    }
    Some(if o.effective_depth() == OutputDepth::U16 { TIFF_LZW_NOTE_16 } else { TIFF_LZW_NOTE })
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExportDraft {
    pub options: ExportOptions,
    pub full_size: bool,
    pub resize: Resize,
    pub preset_name: String,
    pub limit_kb: u32,
    pub dir: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExportPresetEntry {
    pub name: String,
    pub label: String,
    pub builtin: bool,
    pub lzw_note: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Variant {
    pub subfolder: String,
    pub format: ExportFormat,
    pub color_space: OutputSpace,
    pub long_edge: u32,
    pub quality: u8,
    pub remove_location: bool,
    pub naming: String,
    pub preserve_alpha: bool,
    pub jpeg_matte: MatteColor,
}

impl Default for Variant {
    fn default() -> Self {
        Self {
            subfolder: String::new(),
            format: ExportFormat::Jpeg,
            color_space: OutputSpace::Srgb,
            long_edge: 0,
            quality: 90,
            remove_location: false,
            naming: "{name}".into(),
            preserve_alpha: false,
            jpeg_matte: MatteColor::White,
        }
    }
}

impl Variant {
    pub fn defaults() -> Vec<Self> {
        vec![
            Self { subfolder: "Small".into(), long_edge: 1600, remove_location: true, ..Self::default() },
            Self { subfolder: "Full".into(), format: ExportFormat::Tiff, ..Self::default() },
        ]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct VariantSet {
    pub name: String,
    pub variants: Vec<Variant>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExportVariantsDraft {
    pub dir: String,
    pub variants: Vec<Variant>,
    pub set_name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExportJobLast {
    pub written: u64,
    pub verified: u64,
    pub failed: u64,
    pub cancelled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportJob {
    pub id: String,
    pub created: String,
    pub dir: String,
    pub photos: u64,
    pub total: u64,
    pub last: Option<ExportJobLast>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExportHistory {
    pub jobs: Vec<ExportJob>,
    pub unreadable: u64,
}

#[derive(Clone, Debug)]
pub struct PreflightReview {
    pub rows: Vec<crate::files::CheckedFile>,
    pub numbered: Vec<usize>,
    pub replaced: Vec<usize>,
    pub skipped: Vec<usize>,
    pub errors: Vec<usize>,
}

impl PreflightReview {
    pub fn new(rows: Vec<crate::files::CheckedFile>) -> Self {
        let mut report = Self { rows, numbered: Vec::new(), replaced: Vec::new(), skipped: Vec::new(), errors: Vec::new() };
        for (index, row) in report.rows.iter().enumerate() {
            match row.action {
                crate::files::Placement::Write => {}
                crate::files::Placement::Skip => report.skipped.push(index),
                crate::files::Placement::Replace => report.replaced.push(index),
                crate::files::Placement::Renumber => report.numbered.push(index),
                crate::files::Placement::Error(_) => report.errors.push(index),
            }
        }
        report
    }

    pub fn writes(&self) -> usize {
        self.rows.len().saturating_sub(self.skipped.len()).saturating_sub(self.errors.len())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportRowStatus {
    Error,
    Skipped,
    Written,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LastExportRow {
    pub index: usize,
    pub status: ExportRowStatus,
    pub name: Option<String>,
    pub path: String,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LastExportView {
    pub batch: u64,
    pub error: Option<String>,
    pub cancelled: bool,
    pub apple_photos_note: Option<String>,
    pub files: bool,
    pub rows: Vec<LastExportRow>,
    pub groups: [Vec<usize>; 3],
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExportWorkspaceInfo {
    pub summary: String,
    pub extension: String,
    pub output_size: Option<(usize, usize)>,
    pub file_name: Option<String>,
    pub preview_only: Option<String>,
    pub has_last_export: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NumberSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub step: f64,
    pub decimals: u8,
}

const fn spec(id: &'static str, label: &'static str, min: f64, max: f64, default: f64, step: f64) -> NumberSpec {
    NumberSpec { id, label, min, max, default, step, decimals: 0 }
}

pub const QUALITY: NumberSpec = spec("export.quality", "Quality", 1.0, 100.0, 90.0, 1.0);
pub const LIMIT_KB: NumberSpec = spec("export.limitKb", "Limit file size (KB, 0 = off)", 0.0, 20_000.0, 0.0, 10.0);
pub const SIZE_PX: NumberSpec = spec("export.sizePx", "Pixels", 16.0, 20_000.0, 2048.0, 1.0);
pub const SIZE_W: NumberSpec = spec("export.sizeW", "Width (px)", 16.0, 20_000.0, 2048.0, 1.0);
pub const SIZE_H: NumberSpec = spec("export.sizeH", "Height (px)", 16.0, 20_000.0, 2048.0, 1.0);
pub const SIZE_MP: NumberSpec = NumberSpec { decimals: 1, ..spec("export.sizeMp", "Megapixels", 0.1, 100.0, 12.0, 0.1) };
pub const SIZE_PCT: NumberSpec = spec("export.sizePercent", "Percent", 1.0, 400.0, 50.0, 1.0);
pub const START_NUMBER: NumberSpec = spec("export.startNumber", "Start number", 1.0, 9999.0, 1.0, 1.0);
pub const PPI: NumberSpec = spec("export.ppi", "Resolution (ppi)", 1.0, 1200.0, 240.0, 1.0);
pub const WM_IMAGE_WIDTH: NumberSpec = spec("export.watermarkImageWidth", "Width (% of photo)", 2.0, 100.0, 20.0, 1.0);
pub const WM_SIZE: NumberSpec = spec("export.watermarkSize", "Size (% of short edge)", 1.0, 15.0, 3.5, 0.5);
pub const WM_OPACITY: NumberSpec = spec("export.watermarkOpacity", "Opacity (%)", 5.0, 100.0, 70.0, 1.0);
pub const WM_INSET_X: NumberSpec =
    NumberSpec { decimals: 1, ..spec("export.watermarkInsetX", "Horizontal inset (% of short edge)", 0.0, 40.0, 2.5, 0.5) };
pub const WM_INSET_Y: NumberSpec =
    NumberSpec { decimals: 1, ..spec("export.watermarkInsetY", "Vertical inset (% of short edge)", 0.0, 40.0, 2.5, 0.5) };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingsGroupDef {
    pub key: &'static str,
    pub label: &'static str,
}

pub const SETTINGS_GROUPS: [SettingsGroupDef; 23] = [
    SettingsGroupDef { key: "profile", label: "Profile" },
    SettingsGroupDef { key: "treatment", label: "Treatment" },
    SettingsGroupDef { key: "whiteBalance", label: "White Balance" },
    SettingsGroupDef { key: "light", label: "Light" },
    SettingsGroupDef { key: "toneCurve", label: "Tone Curve" },
    SettingsGroupDef { key: "color", label: "Color" },
    SettingsGroupDef { key: "colorMixer", label: "Color Mixer" },
    SettingsGroupDef { key: "colorGrading", label: "Color Grading" },
    SettingsGroupDef { key: "effects", label: "Effects" },
    SettingsGroupDef { key: "vignette", label: "Vignette" },
    SettingsGroupDef { key: "grain", label: "Grain" },
    SettingsGroupDef { key: "detail", label: "Detail" },
    SettingsGroupDef { key: "optics", label: "Optics" },
    SettingsGroupDef { key: "geometry", label: "Geometry" },
    SettingsGroupDef { key: "crop", label: "Crop" },
    SettingsGroupDef { key: "masks", label: "Masking" },
    SettingsGroupDef { key: "spots", label: "Remove" },
    SettingsGroupDef { key: "redEye", label: "Red Eye" },
    SettingsGroupDef { key: "lensBlur", label: "Lens Blur" },
    SettingsGroupDef { key: "channelMixer", label: "Channel Mixer" },
    SettingsGroupDef { key: "calibration", label: "Calibration" },
    SettingsGroupDef { key: "convertNegative", label: "Convert Negative" },
    SettingsGroupDef { key: "negativeMeasurement", label: "Negative Measurement" },
];
