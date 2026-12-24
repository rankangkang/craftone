//! Resolved print image in screen points, before clipping to the cell.
pub struct Image {
    pub size: [f32; 2],
    pub rotated: bool,
}

/// Folder order and original template indices are stable within this view.
#[derive(Debug)]
pub struct Templates {
    pub library: u64,
    pub folders: Vec<Option<String>>,
    pub rows: Vec<Vec<Template>>,
}
#[derive(Debug)]
pub struct Template {
    pub index: usize,
    pub name: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Folder<'a> {
    Keep,
    User,
    Named(&'a str),
}
#[derive(Clone, Copy, Debug)]
pub enum TemplateAction<'a> {
    Save { name: &'a str, folder: Folder<'a> },
    Apply(&'a str),
    Delete(&'a str),
    Move { name: &'a str, folder: Option<&'a str> },
    Import { path: &'a str, folder: Option<&'a str> },
    Export { name: &'a str, path: &'a str },
    CreateFolder(&'a str),
    RenameFolder { from: &'a str, to: &'a str },
    DeleteFolder(&'a str),
}

/// An owned browser intent. Native file selection is resolved by the platform host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TemplateIntent {
    Save { name: String, folder: Option<Option<String>> },
    Import { folder: Option<String> },
    Export { name: String },
    Apply(String),
    Delete(String),
    Move { name: String, folder: Option<String> },
    CreateFolder(String),
    RenameFolder { from: String, to: String },
    DeleteFolder(String),
}
pub struct TemplateRequest {
    pub library: u64,
    pub action: TemplateIntent,
}

/// Facts returned by the registered template command, without protocol JSON.
pub struct TemplateResult {
    pub name: Option<String>,
    pub path: Option<String>,
    pub moved: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}
impl Rect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(self) -> f64 {
        self.x + self.w
    }
    pub fn bottom(self) -> f64 {
        self.y + self.h
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Unit {
    #[default]
    Inches,
    Centimeters,
    Millimeters,
    Points,
}
impl Unit {
    pub fn per_inch(self) -> f64 {
        match self {
            Self::Inches => 1.,
            Self::Centimeters => 2.54,
            Self::Millimeters => 25.4,
            Self::Points => 72.,
        }
    }
    pub fn from_inches(self, v: f64) -> f64 {
        v * self.per_inch()
    }
    pub fn to_inches(self, v: f64) -> f64 {
        v / self.per_inch()
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Inches => "in",
            Self::Centimeters => "cm",
            Self::Millimeters => "mm",
            Self::Points => "pt",
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    #[default]
    SingleImage,
    ContactSheet,
    PicturePackage,
    CustomPackage,
}
impl Style {
    pub fn is_package(self) -> bool {
        matches!(self, Self::PicturePackage | Self::CustomPackage)
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Orientation {
    #[default]
    Portrait,
    Landscape,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Snap {
    Off,
    #[default]
    Cells,
    Grid,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stack {
    ToBack,
    Backward,
    Forward,
    ToFront,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ManagedSpace {
    #[default]
    Srgb,
    AdobeRgb,
}
impl ManagedSpace {
    pub fn id(self) -> &'static str {
        match self {
            Self::Srgb => "srgb",
            Self::AdobeRgb => "adobeRgb",
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub enum Profile {
    Managed { space: ManagedSpace },
    Icc { label: String },
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Intent {
    #[default]
    Perceptual,
    Relative,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sharpen {
    Off,
    Low,
    #[default]
    Standard,
    High,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Media {
    Matte,
    #[default]
    Glossy,
}
#[derive(Clone, Debug)]
pub struct ColorView {
    pub profile: Profile,
    pub intent: Intent,
    pub black_point_compensation: bool,
    pub brightness: f32,
    pub contrast: f32,
    pub sharpen: Sharpen,
    pub media: Media,
    pub sixteen_bit: bool,
}
#[derive(Clone, Debug)]
pub struct JobView {
    pub ppi: f32,
    pub color: ColorView,
}
#[derive(Clone, Copy, Debug)]
pub struct Margins {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
}
#[derive(Clone, Debug)]
pub struct PageSetupView {
    pub paper: String,
    pub custom_width: f64,
    pub custom_height: f64,
    pub orientation: Orientation,
    pub margins: Margins,
}
#[derive(Clone, Copy, Debug)]
pub struct GridView {
    pub columns: usize,
    pub rows: usize,
    pub spacing_x: f64,
    pub spacing_y: f64,
    pub keep_square: bool,
}
#[derive(Clone, Debug)]
pub struct Cell {
    pub id: u32,
    pub page: u32,
    pub rect: Rect,
    pub photo: Option<crate::PhotoRef>,
}
#[derive(Clone, Debug)]
pub struct LayoutView {
    pub style: Style,
    pub page: PageSetupView,
    pub grid: GridView,
    pub spacing: f64,
    pub cells: Vec<Cell>,
}
impl LayoutView {
    pub fn cell(&self, id: u32) -> Option<&Cell> {
        self.cells.iter().find(|c| c.id == id)
    }
    pub fn cells_on_page(&self, page: u32) -> impl Iterator<Item = &Cell> {
        self.cells.iter().filter(move |c| c.page == page)
    }
}
#[derive(Clone, Copy, Debug)]
pub struct ImageView {
    pub zoom_to_fill: bool,
    pub rotate_to_fit: bool,
    pub border_enabled: bool,
    pub border_width: f64,
    pub border_color: [u8; 3],
    pub stroke_enabled: bool,
    pub stroke_width_pt: f64,
    pub stroke_color: [u8; 3],
}
#[derive(Clone, Copy, Debug)]
pub struct PageView {
    pub background: [u8; 3],
    pub page_numbers: bool,
    pub page_info: bool,
    pub crop_marks: bool,
}
#[derive(Clone, Copy, Debug)]
pub struct GuidesView {
    pub show_rulers: bool,
    pub units: Unit,
    pub snap: Snap,
    pub grid_size: f64,
    pub show_margins: bool,
    pub show_bleed: bool,
    pub show_page_grid: bool,
    pub show_cells: bool,
    pub show_dimensions: bool,
}
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_grid: usize,
    pub min_page: f64,
    pub max_page: f64,
    pub min_cell: f64,
    pub max_margin: f64,
    pub crop_mark: f64,
    pub crop_gap: f64,
    pub page_text_pt: f64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub library: u64,
    pub document: u64,
}
#[derive(Debug)]
pub struct View {
    pub key: Key,
    pub layout: LayoutView,
    pub image: ImageView,
    pub page: PageView,
    pub guides: GuidesView,
    pub job: JobView,
    pub photos: usize,
    pub pages: usize,
    pub first: Option<crate::PhotoRef>,
    pub active: Option<crate::PhotoRef>,
    pub page_size: Option<[f64; 2]>,
    pub printable: Option<Rect>,
    pub paper_choice: String,
    pub papers: Vec<&'static str>,
    pub grid: Vec<(Rect, Option<crate::PhotoRef>)>,
    pub overlaps: bool,
    pub page_options: bool,
    pub mark_ink: [u8; 3],
    pub page_info: String,
    pub limits: Limits,
}
#[derive(Clone, Copy, Debug)]
pub enum Flag {
    ZoomFill,
    RotateFit,
    Border,
    Stroke,
    PageNumbers,
    PageInfo,
    CropMarks,
    KeepSquare,
    Rulers,
    Margins,
    Bleed,
    PageGrid,
    Cells,
    Dimensions,
    Bpc,
    SixteenBit,
}
#[derive(Clone, Copy, Debug)]
pub enum Number {
    BorderWidth,
    StrokeWidth,
    SpacingX,
    SpacingY,
    Gap,
    GridSize,
    CustomWidth,
    CustomHeight,
    MarginLeft,
    MarginRight,
    MarginTop,
    MarginBottom,
    Ppi,
    Brightness,
    Contrast,
}
#[derive(Clone, Copy, Debug)]
pub enum Rgb {
    Border,
    Stroke,
    Background,
}
#[derive(Clone, Debug)]
pub enum Change {
    Flag(Flag, bool),
    Number(Number, f64),
    Rgb(Rgb, [u8; 3]),
    Style(Style),
    Grid { columns: usize, rows: usize },
    Unit(Unit),
    Snap(Snap),
    Paper(String),
    Orientation(Orientation),
    Managed(ManagedSpace),
    ProfileFile(String),
    Intent(Intent),
    Sharpen(Sharpen),
    Media(Media),
}
#[derive(Clone, Debug)]
pub enum Operation {
    Change(Change),
    AddCell { width: f64, height: f64 },
    AutoLayout,
    NewPage,
    Clear,
    Move { id: u32, x: f64, y: f64, snap: Option<f64> },
    Resize { id: u32, width: f64, height: f64, snap: Option<f64> },
    Stack { id: u32, order: Stack },
    Delete(u32),
    Photo { id: u32, photo: Option<crate::PhotoRef> },
    PickProfile,
    Template(TemplateIntent),
}
pub struct Request {
    pub key: Key,
    pub operation: Operation,
}
#[derive(Default)]
pub struct ResultInfo {
    pub cell: Option<u32>,
    pub page: Option<usize>,
}
pub struct ImageQuery {
    pub key: Key,
    pub photo: Option<crate::PhotoRef>,
    pub size: [f32; 2],
}

impl Stack {
    pub fn id(self) -> &'static str {
        match self {
            Self::ToBack => "toBack",
            Self::Backward => "backward",
            Self::Forward => "forward",
            Self::ToFront => "toFront",
        }
    }
}
