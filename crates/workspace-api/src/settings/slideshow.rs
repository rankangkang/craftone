//! Slideshow settings read models and typed actions: playback, slide layout, overlays, templates,
//! titles and export launch.
//!
//! The engine owns validation, clamping and persistence; the runtime maps these typed values to
//! registered commands. Preview pixels, texture upload, file pickers and rendering stay in the
//! host.

/// Shortest and longest time a slide stays up (seconds).
pub const SLIDE_MIN: f64 = 0.5;
pub const SLIDE_MAX: f64 = 120.0;
/// Longest fade (seconds); a fade is never longer than the slide duration.
pub const FADE_MAX: f64 = 10.0;

/// Largest margin (fraction of the slide's shorter side).
pub const MARGIN_MAX: f64 = 0.45;
/// Widest stroke border (fraction of the slide's shorter side).
pub const STROKE_MAX: f64 = 0.05;
/// Longest layout shadow offset and radius.
pub const LAYOUT_SHADOW_MAX: f64 = 0.1;

/// Smallest text, plate and star size (fraction of the slide's shorter side).
pub const SIZE_MIN: f64 = 0.005;
/// Largest text line height.
pub const TEXT_SIZE_MAX: f64 = 0.3;
/// Largest identity plate height.
pub const PLATE_SIZE_MAX: f64 = 0.5;
/// Largest star.
pub const STAR_SIZE_MAX: f64 = 0.15;
/// Largest overlay offset either way.
pub const OFFSET_MAX: f64 = 1.0;
/// Longest text shadow offset and radius.
pub const OVERLAY_SHADOW_MAX: f64 = 0.05;
/// Most text overlays.
pub const MAX_TEXTS: usize = 16;
/// The id of the session-only "Previous settings" template.
pub const PREVIOUS_TEMPLATE: &str = "previous";
/// Largest slide side the engine composes (used to mirror the guide geometry).
const MAX_SLIDE_SIDE: usize = 8192;

/// One slider edit step, mirroring the shared slider control without depending on egui.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ValueStep {
    Begin(Option<f64>),
    Preview(f64),
    Save(f64),
    End,
}

/// A title screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SlideTitle {
    #[default]
    Intro,
    Ending,
}

impl SlideTitle {
    pub const ALL: [Self; 2] = [Self::Intro, Self::Ending];

    pub fn id(self) -> &'static str {
        match self {
            Self::Intro => "intro",
            Self::Ending => "ending",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|title| title.id().eq_ignore_ascii_case(id.trim()))
    }
}

/// How slideshow playback runs.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaybackSettings {
    pub slide_duration: f64,
    pub fade_duration: f64,
    pub fade_color: Option<[u8; 3]>,
    pub random_order: bool,
    pub repeat: bool,
    pub prepare_previews: bool,
    pub manual: bool,
    pub pan_and_zoom: bool,
    pub pan_and_zoom_amount: f64,
}

impl Default for PlaybackSettings {
    fn default() -> Self {
        Self {
            slide_duration: 4.0,
            fade_duration: 1.0,
            fade_color: None,
            random_order: false,
            repeat: true,
            prepare_previews: true,
            manual: false,
            pan_and_zoom: false,
            pan_and_zoom_amount: 0.5,
        }
    }
}

/// A playback slider's preference key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackKey {
    SlideDuration,
    FadeDuration,
    PanAndZoomAmount,
}

impl PlaybackKey {
    pub fn key(self) -> &'static str {
        match self {
            Self::SlideDuration => "slideDuration",
            Self::FadeDuration => "fadeDuration",
            Self::PanAndZoomAmount => "panAndZoomAmount",
        }
    }
}

/// A typed Playback preference change.
#[derive(Clone, Debug, PartialEq)]
pub enum PlaybackAction {
    SetManual(bool),
    SetFadeColor(Option<[u8; 3]>),
    SetPanAndZoom(bool),
    SetRandomOrder(bool),
    SetRepeat(bool),
    SetPreparePreviews(bool),
    Slider { key: PlaybackKey, step: ValueStep },
}

/// The aspect a slide is previewed at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SlideAspect {
    #[default]
    Screen,
    Wide,
    Standard,
}

impl SlideAspect {
    pub const ALL: [Self; 3] = [Self::Screen, Self::Wide, Self::Standard];

    pub fn id(self) -> &'static str {
        match self {
            Self::Screen => "screen",
            Self::Wide => "16:9",
            Self::Standard => "4:3",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|aspect| aspect.id().eq_ignore_ascii_case(id.trim()))
    }

    /// Width / height, given the screen's.
    pub fn ratio(self, screen: f64) -> f64 {
        match self {
            Self::Screen if screen.is_finite() && screen > 0.05 && screen < 20.0 => screen,
            Self::Screen => 1.6,
            Self::Wide => 16.0 / 9.0,
            Self::Standard => 4.0 / 3.0,
        }
    }
}

/// How a slide looks (everything but the photo).
#[derive(Clone, Debug, PartialEq)]
pub struct SlideSettings {
    pub margin_left: f64,
    pub margin_right: f64,
    pub margin_top: f64,
    pub margin_bottom: f64,
    pub link_margins: bool,
    pub show_guides: bool,
    pub aspect: SlideAspect,
    pub zoom_to_fill: bool,
    pub stroke_border: bool,
    pub stroke_color: [u8; 3],
    pub stroke_width: f64,
    pub cast_shadow: bool,
    pub shadow_opacity: f64,
    pub shadow_offset: f64,
    pub shadow_radius: f64,
    pub shadow_angle: f64,
    pub backdrop_color: [u8; 3],
    pub color_wash: bool,
    pub wash_color: [u8; 3],
    pub wash_opacity: f64,
    pub wash_angle: f64,
    pub background_image: Option<u64>,
    pub background_opacity: f64,
}

impl Default for SlideSettings {
    fn default() -> Self {
        Self {
            margin_left: 0.0,
            margin_right: 0.0,
            margin_top: 0.0,
            margin_bottom: 0.0,
            link_margins: true,
            show_guides: true,
            aspect: SlideAspect::Screen,
            zoom_to_fill: false,
            stroke_border: false,
            stroke_color: [255, 255, 255],
            stroke_width: 0.004,
            cast_shadow: false,
            shadow_opacity: 0.4,
            shadow_offset: 0.012,
            shadow_radius: 0.02,
            shadow_angle: -45.0,
            backdrop_color: [0, 0, 0],
            color_wash: false,
            wash_color: [96, 96, 96],
            wash_opacity: 0.6,
            wash_angle: 90.0,
            background_image: None,
            background_opacity: 0.5,
        }
    }
}

fn clamp_or(value: f64, lo: f64, hi: f64, fallback: f64) -> f64 {
    if value.is_finite() { value.clamp(lo, hi) } else { fallback }
}

/// The image cell of a slide, for drawing the layout guides. Mirrors the engine's layout arithmetic.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlideCell {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

/// The slide's image cell in `out_w × out_h` pixels.
pub fn slide_cell(settings: &SlideSettings, out_w: usize, out_h: usize) -> SlideCell {
    let w = out_w.max(1);
    let h = out_h.max(1);
    let long = w.max(h);
    let (w, h) = if long > MAX_SLIDE_SIDE {
        let k = MAX_SLIDE_SIDE as f64 / long as f64;
        (((w as f64 * k).round() as usize).clamp(1, MAX_SLIDE_SIDE), ((h as f64 * k).round() as usize).clamp(1, MAX_SLIDE_SIDE))
    } else {
        (w, h)
    };
    let (wf, hf) = (w as f64, h as f64);
    let short = wf.min(hf);
    let fit = |a: f64, b: f64, room: f64| {
        let (a, b) = ((a * short).round(), (b * short).round());
        if a + b <= room - 1.0 {
            (a, b)
        } else {
            let k = ((room - 1.0).max(0.0)) / (a + b).max(1e-9);
            ((a * k).floor(), (b * k).floor())
        }
    };
    let left = clamp_or(settings.margin_left, 0.0, MARGIN_MAX, 0.0);
    let right = clamp_or(settings.margin_right, 0.0, MARGIN_MAX, 0.0);
    let top = clamp_or(settings.margin_top, 0.0, MARGIN_MAX, 0.0);
    let bottom = clamp_or(settings.margin_bottom, 0.0, MARGIN_MAX, 0.0);
    let (ml, mr) = fit(left, right, wf);
    let (mt, mb) = fit(top, bottom, hf);
    SlideCell { x0: ml, y0: mt, x1: wf - mr, y1: hf - mb }
}

/// A slide-layout slider's preference key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutSliderKey {
    MarginLeft,
    MarginRight,
    MarginTop,
    MarginBottom,
    StrokeWidth,
    ShadowOpacity,
    ShadowOffset,
    ShadowRadius,
    ShadowAngle,
    WashOpacity,
    WashAngle,
    BackgroundOpacity,
}

impl LayoutSliderKey {
    pub fn key(self) -> &'static str {
        match self {
            Self::MarginLeft => "marginLeft",
            Self::MarginRight => "marginRight",
            Self::MarginTop => "marginTop",
            Self::MarginBottom => "marginBottom",
            Self::StrokeWidth => "strokeWidth",
            Self::ShadowOpacity => "shadowOpacity",
            Self::ShadowOffset => "shadowOffset",
            Self::ShadowRadius => "shadowRadius",
            Self::ShadowAngle => "shadowAngle",
            Self::WashOpacity => "washOpacity",
            Self::WashAngle => "washAngle",
            Self::BackgroundOpacity => "backgroundOpacity",
        }
    }
}

/// A typed slide layout change.
#[derive(Clone, Debug, PartialEq)]
pub enum LayoutAction {
    SetLinkMargins(bool),
    SetShowGuides(bool),
    SetAspect(SlideAspect),
    SetZoomToFill(bool),
    SetStrokeBorder(bool),
    SetStrokeColor([u8; 3]),
    SetStrokeWidth(f64),
    SetCastShadow(bool),
    SetShadowOpacity(f64),
    SetShadowOffset(f64),
    SetShadowRadius(f64),
    SetShadowAngle(f64),
    SetBackdropColor([u8; 3]),
    SetColorWash(bool),
    SetWashColor([u8; 3]),
    SetWashOpacity(f64),
    SetWashAngle(f64),
    SetBackgroundImage(Option<u64>),
    SetBackgroundOpacity(f64),
    /// Commit one layout slider by its preference key.
    Set(LayoutSliderKey, f64),
    Preview(LayoutSliderKey, f64),
    Reset,
}

/// One of the nine overlay anchors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Anchor {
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

impl Anchor {
    pub const ALL: [Self; 9] =
        [Self::TopLeft, Self::Top, Self::TopRight, Self::Left, Self::Center, Self::Right, Self::BottomLeft, Self::Bottom, Self::BottomRight];

    pub fn id(self) -> &'static str {
        match self {
            Self::TopLeft => "topLeft",
            Self::Top => "top",
            Self::TopRight => "topRight",
            Self::Left => "left",
            Self::Center => "center",
            Self::Right => "right",
            Self::BottomLeft => "bottomLeft",
            Self::Bottom => "bottom",
            Self::BottomRight => "bottomRight",
        }
    }
}

/// What an overlay is anchored to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RelativeTo {
    #[default]
    Slide,
    Photo,
}

impl RelativeTo {
    pub fn id(self) -> &'static str {
        match self {
            Self::Slide => "slide",
            Self::Photo => "photo",
        }
    }
}

/// Where an overlay goes: an anchor, an offset and the box that anchor refers to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub anchor: Anchor,
    pub offset_x: f64,
    pub offset_y: f64,
    pub relative_to: RelativeTo,
}

impl Default for Placement {
    fn default() -> Self {
        Self { anchor: Anchor::BottomRight, offset_x: -0.03, offset_y: -0.03, relative_to: RelativeTo::Slide }
    }
}

/// A soft drop shadow under text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextShadow {
    pub on: bool,
    pub opacity: f64,
    pub offset: f64,
    pub radius: f64,
    pub angle: f64,
}

impl Default for TextShadow {
    fn default() -> Self {
        Self { on: false, opacity: 0.6, offset: 0.004, radius: 0.004, angle: -45.0 }
    }
}

/// The identity plate.
#[derive(Clone, Debug, PartialEq)]
pub struct IdentityPlate {
    pub enabled: bool,
    pub text: String,
    pub image: String,
    pub size: f64,
    pub color: [u8; 3],
    pub opacity: f64,
    pub place: Placement,
    pub behind: bool,
}

impl Default for IdentityPlate {
    fn default() -> Self {
        Self {
            enabled: false,
            text: "Craftone".into(),
            image: String::new(),
            size: 0.05,
            color: [255, 255, 255],
            opacity: 0.8,
            place: Placement { anchor: Anchor::TopLeft, offset_x: 0.03, offset_y: 0.03, relative_to: RelativeTo::Slide },
            behind: false,
        }
    }
}

/// The photo's star rating as stars.
#[derive(Clone, Debug, PartialEq)]
pub struct RatingStars {
    pub enabled: bool,
    pub color: [u8; 3],
    pub size: f64,
    pub place: Placement,
}

impl Default for RatingStars {
    fn default() -> Self {
        Self {
            enabled: false,
            color: [235, 235, 235],
            size: 0.03,
            place: Placement { anchor: Anchor::TopRight, offset_x: -0.015, offset_y: 0.015, relative_to: RelativeTo::Photo },
        }
    }
}

/// A text overlay template.
#[derive(Clone, Debug, PartialEq)]
pub struct TextOverlay {
    pub text: String,
    pub size: f64,
    pub color: [u8; 3],
    pub opacity: f64,
    pub place: Placement,
    pub shadow: TextShadow,
}

impl Default for TextOverlay {
    fn default() -> Self {
        Self {
            text: "{file}".into(),
            size: 0.03,
            color: [255, 255, 255],
            opacity: 0.9,
            place: Placement { anchor: Anchor::Bottom, offset_x: 0.0, offset_y: -0.02, relative_to: RelativeTo::Slide },
            shadow: TextShadow::default(),
        }
    }
}

/// The export watermark's settings (sizes relative to the photo, as in export).
#[derive(Clone, Debug, PartialEq)]
pub struct Watermark {
    pub text: String,
    pub photo_tags: bool,
    pub vertical: bool,
    pub size: f32,
    pub opacity: f32,
    pub anchor: Anchor,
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
            anchor: Anchor::BottomRight,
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

/// Every overlay of a slide.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OverlaySettings {
    pub identity_plate: IdentityPlate,
    pub rating_stars: RatingStars,
    pub texts: Vec<TextOverlay>,
    pub show_watermark: bool,
    pub watermark: Watermark,
}

/// Identity plate field changes.
#[derive(Clone, Debug, PartialEq)]
pub enum PlateField {
    Enabled(bool),
    Text(String),
    Image(String),
    Size(f64),
    Color([u8; 3]),
    Opacity(f64),
    Anchor(Anchor),
    RelativeTo(RelativeTo),
    OffsetX(f64),
    OffsetY(f64),
    Behind(bool),
}

/// Rating star field changes.
#[derive(Clone, Debug, PartialEq)]
pub enum StarsField {
    Enabled(bool),
    Color([u8; 3]),
    Size(f64),
    Anchor(Anchor),
    RelativeTo(RelativeTo),
    OffsetX(f64),
    OffsetY(f64),
}

/// One text overlay's field changes.
#[derive(Clone, Debug, PartialEq)]
pub enum TextChange {
    Text(String),
    Size(f64),
    Color([u8; 3]),
    Opacity(f64),
    Anchor(Anchor),
    RelativeTo(RelativeTo),
    OffsetX(f64),
    OffsetY(f64),
    Shadow(bool),
    ShadowOpacity(f64),
    ShadowOffset(f64),
    ShadowRadius(f64),
    ShadowAngle(f64),
}

/// Watermark field changes.
#[derive(Clone, Debug, PartialEq)]
pub enum WatermarkField {
    Text(String),
    Size(f64),
    Opacity(f64),
    Anchor(Anchor),
}

/// A typed overlay edit. Text edits carry the row count so the runtime can build the sparse list
/// the `slideshow.overlays` command takes.
#[derive(Clone, Debug, PartialEq)]
pub enum OverlayEdit {
    Plate(PlateField),
    Stars(StarsField),
    Text { index: usize, total: usize, change: TextChange },
    AddText,
    RemoveText(usize),
    ShowWatermark(bool),
    Watermark(WatermarkField),
}

/// A typed Overlay preference or preview change.
#[derive(Clone, Debug, PartialEq)]
pub enum OverlayAction {
    Commit(OverlayEdit),
    Preview(OverlayEdit),
    ChoosePlateImage,
    UseExportWatermark,
}

/// Host capabilities for the Overlays section; file pickers and the export watermark stay outside
/// the view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OverlayHost {
    pub can_pick_image: bool,
    pub has_export_watermark: bool,
}

/// How a title screen looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TitleContent {
    None,
    #[default]
    IdentityPlate,
    Text,
}

impl TitleContent {
    pub const ALL: [Self; 3] = [Self::None, Self::IdentityPlate, Self::Text];

    pub fn id(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::IdentityPlate => "identityPlate",
            Self::Text => "text",
        }
    }
}

/// One intro or ending screen.
#[derive(Clone, Debug, PartialEq)]
pub struct TitleScreen {
    pub enabled: bool,
    pub color: [u8; 3],
    pub content: TitleContent,
    pub text: String,
    pub override_color: bool,
    pub text_color: [u8; 3],
    pub scale: f64,
    pub duration: Option<f64>,
}

impl Default for TitleScreen {
    fn default() -> Self {
        Self {
            enabled: false,
            color: [0, 0, 0],
            content: TitleContent::IdentityPlate,
            text: String::new(),
            override_color: false,
            text_color: [255, 255, 255],
            scale: 0.1,
            duration: None,
        }
    }
}

/// The intro and ending screens.
#[derive(Clone, Debug, PartialEq)]
pub struct TitleSettings {
    pub intro: TitleScreen,
    pub ending: TitleScreen,
}

impl Default for TitleSettings {
    fn default() -> Self {
        Self {
            intro: TitleScreen { text: "Welcome".into(), ..TitleScreen::default() },
            ending: TitleScreen { text: "The End".into(), ..TitleScreen::default() },
        }
    }
}

impl TitleSettings {
    pub fn screen(&self, title: SlideTitle) -> &TitleScreen {
        match title {
            SlideTitle::Intro => &self.intro,
            SlideTitle::Ending => &self.ending,
        }
    }
}

/// A typed title screen change.
#[derive(Clone, Debug, PartialEq)]
pub enum TitleAction {
    SetEnabled(SlideTitle, bool),
    SetColor(SlideTitle, [u8; 3]),
    SetContent(SlideTitle, TitleContent),
    SetText(SlideTitle, String),
    SetScale { title: SlideTitle, value: f64, preview: bool },
    SetOverrideColor(SlideTitle, bool),
    SetTextColor(SlideTitle, [u8; 3]),
    SetOwnDuration { title: SlideTitle, own: bool, slide_duration: f64 },
    SetDuration { title: SlideTitle, value: f64, preview: bool },
}

/// Everything a slideshow template stores.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SlideshowLook {
    pub playback: PlaybackSettings,
    pub layout: SlideSettings,
    pub overlays: OverlaySettings,
    pub titles: TitleSettings,
}

/// One row of the Template Browser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateEntry {
    pub id: String,
    pub name: String,
    pub description: String,
    pub builtin: bool,
    pub current: bool,
}

/// The Template Browser listing and host capabilities.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TemplateListing {
    pub templates: Vec<TemplateEntry>,
    pub previous: Option<TemplateEntry>,
    pub problems: Vec<String>,
    pub has_dir: bool,
    pub can_import: bool,
    pub can_export: bool,
}

/// A hovered built-in or user template's preview data.
#[derive(Clone, Debug, PartialEq)]
pub struct TemplatePreview {
    /// The already-localized display name.
    pub name: String,
    pub description: String,
    pub look: SlideshowLook,
}

/// A typed Template Browser action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TemplateAction {
    Apply(String),
    Update(String),
    Rename { id: String, name: String },
    Delete(String),
    Export(String),
    Import,
    Save(String),
}

/// The slideshow export launcher formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlideshowExportFormat {
    Pdf,
    Jpeg,
    Video,
}

impl SlideshowExportFormat {
    pub fn id(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Jpeg => "jpeg",
            Self::Video => "video",
        }
    }

    pub fn command_id(self) -> &'static str {
        match self {
            Self::Pdf => "slideshowExportPdf",
            Self::Jpeg => "slideshowExportJpeg",
            Self::Video => "slideshowExportVideo",
        }
    }
}
