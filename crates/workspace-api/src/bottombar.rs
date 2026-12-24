//! Engine-free bottom bar data, responsive layout and typed actions.

use crate::geometry::Rect;

pub const PILL_W: f32 = 208.0;
pub const COPY_MIN_W: f32 = 136.0;
pub const COPY_GAP: f32 = 10.0;
pub const GEAR_GAP: f32 = 4.0;
pub const GEAR_W: f32 = 30.0;
pub const LEFT_FULL_W: f32 = 270.0;
pub const COMPACT_ZOOM_W: f32 = 360.0;
pub const RIGHT_GROUP_W: f32 = 360.0;
pub const THUMB_SIZE_MIN: f32 = 90.0;
pub const THUMB_SIZE_MAX: f32 = 480.0;
pub const THUMB_SIZE_STEP: f32 = 30.0;
pub const MAX_ZOOM: f32 = 1600.0;
pub const CLICK_ZOOMS: [u32; 5] = [100, 200, 300, 400, 800];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ViewMode {
    #[default]
    PhotoGrid,
    SquareGrid,
    Detail,
    Compare,
    Survey,
    Reference,
    People,
    Map,
}

impl ViewMode {
    pub const fn id(self) -> &'static str {
        match self {
            Self::PhotoGrid => "photoGrid",
            Self::SquareGrid => "squareGrid",
            Self::Detail => "detail",
            Self::Compare => "compare",
            Self::Survey => "survey",
            Self::Reference => "reference",
            Self::People => "people",
            Self::Map => "map",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::PhotoGrid => "Photo Grid (G)",
            Self::SquareGrid => "Square Grid (G toggles)",
            Self::Detail => "Detail (D)",
            Self::Compare => "Compare (Shift+C)",
            Self::Survey => "Survey (N)",
            Self::Reference => "Reference",
            Self::People => "People",
            Self::Map => "Map (Ctrl+Alt+3)",
        }
    }

    pub const fn icon(self) -> ViewIcon {
        match self {
            Self::PhotoGrid => ViewIcon::GridPhoto,
            Self::SquareGrid => ViewIcon::GridSquare,
            Self::Detail => ViewIcon::Single,
            Self::Compare => ViewIcon::Compare,
            Self::Survey => ViewIcon::Survey,
            Self::Reference | Self::People => ViewIcon::Subject,
            Self::Map => ViewIcon::MapPin,
        }
    }

    pub const fn is_culling(self) -> bool {
        matches!(self, Self::Compare | Self::Survey)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ViewIcon {
    GridPhoto,
    GridSquare,
    Single,
    Compare,
    Survey,
    Subject,
    MapPin,
    More,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewButton {
    pub mode: ViewMode,
    pub id: &'static str,
    pub label: &'static str,
    pub icon: ViewIcon,
}

pub const VIEW_MODES: [ViewButton; 7] = [
    ViewButton { mode: ViewMode::PhotoGrid, id: "photoGrid", label: "Photo Grid (G)", icon: ViewIcon::GridPhoto },
    ViewButton { mode: ViewMode::SquareGrid, id: "squareGrid", label: "Square Grid (G toggles)", icon: ViewIcon::GridSquare },
    ViewButton { mode: ViewMode::Detail, id: "detail", label: "Detail (D)", icon: ViewIcon::Single },
    ViewButton { mode: ViewMode::Compare, id: "compare", label: "Compare (Shift+C)", icon: ViewIcon::Compare },
    ViewButton { mode: ViewMode::Survey, id: "survey", label: "Survey (N)", icon: ViewIcon::Survey },
    ViewButton { mode: ViewMode::People, id: "people", label: "People", icon: ViewIcon::Subject },
    ViewButton { mode: ViewMode::Map, id: "map", label: "Map (Ctrl+Alt+3)", icon: ViewIcon::MapPin },
];

pub fn compact_view_button(view: ViewMode) -> ViewIcon {
    VIEW_MODES.iter().find(|button| button.mode == view).map_or(ViewIcon::More, |button| button.icon)
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Zoom {
    #[default]
    Fit,
    Fill,
    Percent(f32),
}

impl Zoom {
    pub fn label(self) -> String {
        match self {
            Self::Fit => "Fit".into(),
            Self::Fill => "Fill".into(),
            Self::Percent(percent) => format!("{percent:.0}%"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoomOption {
    pub label: &'static str,
    pub zoom: Zoom,
}

pub const ZOOM_MENU: [ZoomOption; 8] = [
    ZoomOption { label: "Fit", zoom: Zoom::Fit },
    ZoomOption { label: "Fill", zoom: Zoom::Fill },
    ZoomOption { label: "50%", zoom: Zoom::Percent(50.0) },
    ZoomOption { label: "100%", zoom: Zoom::Percent(100.0) },
    ZoomOption { label: "200%", zoom: Zoom::Percent(200.0) },
    ZoomOption { label: "400%", zoom: Zoom::Percent(400.0) },
    ZoomOption { label: "800%", zoom: Zoom::Percent(800.0) },
    ZoomOption { label: "1600%", zoom: Zoom::Percent(1600.0) },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SortKey {
    CaptureDate,
    ImportDate,
    EditDate,
    FileName,
    Rating,
    Flag,
    ColorLabel,
    Extension,
    FileModified,
    AspectRatio,
    FileSize,
    Random,
}

impl SortKey {
    pub const ALL: [Self; 12] = [
        Self::CaptureDate,
        Self::ImportDate,
        Self::EditDate,
        Self::FileName,
        Self::Rating,
        Self::Flag,
        Self::ColorLabel,
        Self::Extension,
        Self::FileModified,
        Self::AspectRatio,
        Self::FileSize,
        Self::Random,
    ];

    pub const CLASSIC: [Self; 8] =
        [Self::CaptureDate, Self::ImportDate, Self::EditDate, Self::FileName, Self::Rating, Self::Flag, Self::FileSize, Self::Random];

    pub const fn id(self) -> &'static str {
        match self {
            Self::CaptureDate => "captureDate",
            Self::ImportDate => "importDate",
            Self::EditDate => "editDate",
            Self::FileName => "fileName",
            Self::Rating => "rating",
            Self::Flag => "flag",
            Self::ColorLabel => "colorLabel",
            Self::Extension => "extension",
            Self::FileModified => "fileModified",
            Self::AspectRatio => "aspectRatio",
            Self::FileSize => "fileSize",
            Self::Random => "random",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::CaptureDate => "Capture Date",
            Self::ImportDate => "Import Date",
            Self::EditDate => "Modified Date",
            Self::FileName => "File Name",
            Self::Rating => "Rating",
            Self::Flag => "Flag",
            Self::ColorLabel => "Color Label",
            Self::Extension => "File Extension",
            Self::FileModified => "Original File Modified",
            Self::AspectRatio => "Aspect Ratio",
            Self::FileSize => "File Size",
            Self::Random => "Random",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GroupBy {
    Auto,
    Day,
    Month,
    Year,
    None,
}

impl GroupBy {
    pub const MENU: [Self; 5] = [Self::Auto, Self::Day, Self::Month, Self::Year, Self::None];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Day => "day",
            Self::Month => "month",
            Self::Year => "year",
            Self::None => "none",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Automatic",
            Self::Day => "Day",
            Self::Month => "Month",
            Self::Year => "Year",
            Self::None => "None",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Flag {
    #[default]
    None,
    Pick,
    Reject,
}

impl Flag {
    pub const fn id(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Pick => "pick",
            Self::Reject => "reject",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "Unflagged",
            Self::Pick => "Pick",
            Self::Reject => "Reject",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Marks {
    pub rating: u8,
    pub flag: Flag,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SortState {
    pub key: SortKey,
    pub ascending: bool,
    pub group: GroupBy,
    pub hold_view: bool,
}

impl SortState {
    pub fn direction_enabled(self) -> bool {
        self.key != SortKey::Random
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RightControls {
    pub auto_advance: bool,
    pub before_after: bool,
    pub face_boxes: bool,
    pub filmstrip: bool,
    pub zoom: bool,
    pub click_zoom: bool,
    pub thumbnails: bool,
}

pub fn right_controls(view: ViewMode) -> RightControls {
    let auto_advance = view.is_culling();
    match view {
        ViewMode::Survey => RightControls { auto_advance, ..RightControls::default() },
        ViewMode::Map => RightControls { auto_advance, filmstrip: true, ..RightControls::default() },
        ViewMode::Detail | ViewMode::Compare => RightControls {
            auto_advance,
            before_after: true,
            face_boxes: view == ViewMode::Detail,
            filmstrip: true,
            zoom: true,
            click_zoom: true,
            thumbnails: false,
        },
        ViewMode::PhotoGrid | ViewMode::SquareGrid | ViewMode::Reference | ViewMode::People => {
            RightControls { auto_advance, thumbnails: true, ..RightControls::default() }
        }
    }
}

pub fn compact_zoom(full_width: f32) -> bool {
    full_width < COMPACT_ZOOM_W
}

pub fn right_region(full: Rect) -> Rect {
    Rect::new((full.max_x - RIGHT_GROUP_W).max(full.min_x), full.min_y, full.max_x, full.max_y)
}

pub fn left_region(full: Rect, right_start: f32) -> Rect {
    Rect::new(full.min_x, full.min_y, (right_start - 12.0).max(full.min_x), full.max_y)
}

pub fn copy_button_width(label_width: f32) -> f32 {
    (label_width + 24.0).max(COPY_MIN_W)
}

pub fn clamp_thumb_size(size: f32) -> f32 {
    if size.is_finite() { size.clamp(THUMB_SIZE_MIN, THUMB_SIZE_MAX) } else { THUMB_SIZE_MIN }
}

pub fn valid_click_zoom(percent: u32) -> bool {
    CLICK_ZOOMS.contains(&percent)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CentreLayout {
    pub pill: Rect,
    pub with_copy: bool,
    pub copy: Option<Rect>,
    pub gear: Option<Rect>,
}

pub fn centre_layout(full: Rect, from: f32, to: f32, copy_width: f32) -> Option<CentreLayout> {
    let room = to - from;
    if room < PILL_W {
        return None;
    }
    let centre_width = PILL_W + COPY_GAP + copy_width + GEAR_GAP + GEAR_W;
    let with_copy = room >= centre_width;
    let width = if with_copy { centre_width } else { PILL_W };
    let left = (full.center_x() - 60.0 - PILL_W / 2.0).clamp(from, to - width);
    let pill = Rect::new(left, full.center_y() - 15.0, left + PILL_W, full.center_y() + 15.0);
    let (copy, gear) = if with_copy {
        let copy_rect = Rect::new(pill.max_x + COPY_GAP, pill.min_y, pill.max_x + COPY_GAP + copy_width, pill.max_y);
        let gear_rect = Rect::new(copy_rect.max_x + GEAR_GAP, pill.min_y, copy_rect.max_x + GEAR_GAP + GEAR_W, pill.max_y);
        (Some(copy_rect), Some(gear_rect))
    } else {
        (None, None)
    };
    Some(CentreLayout { pill, with_copy, copy, gear })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub library: u64,
    pub view: ViewMode,
    pub sort: SortState,
    pub active: Option<Marks>,
    pub has_clipboard: bool,
    pub zoom: Zoom,
    pub click_zoom: u32,
    pub thumb_size: f32,
    pub auto_advance: bool,
    pub filmstrip: bool,
    pub before_after: bool,
    pub face_boxes: bool,
    pub active_target: bool,
    pub flag_owner: u64,
    pub transfer_owner: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    View(ViewMode),
    SortKey(SortKey),
    SortDirection(bool),
    SortGroup(GroupBy),
    Reshuffle,
    Refresh,
    Rate(u8),
    Flag(Flag),
    Transfer,
    CopySettings,
    AutoAdvance,
    Filmstrip,
    BeforeAfter,
    FaceBoxes,
    Zoom(Zoom),
    ClickZoom(u32),
    ThumbSize(f32),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pill_and_copy_controls_appear_only_when_the_side_groups_leave_room() {
        let full = Rect::new(0.0, 0.0, 1000.0, 48.0);
        assert!(centre_layout(full, 10.0, 10.0 + PILL_W - 1.0, COPY_MIN_W).is_none());
        let pill_only = centre_layout(full, 10.0, 10.0 + PILL_W, COPY_MIN_W);
        assert!(pill_only.is_some_and(|p| !p.with_copy && p.copy.is_none()));
        let exact = centre_layout(full, 10.0, 10.0 + PILL_W + COPY_GAP + COPY_MIN_W + GEAR_GAP + GEAR_W, COPY_MIN_W);
        assert!(exact.is_some_and(|p| p.with_copy));
    }

    #[test]
    fn centre_controls_never_cross_the_side_groups() {
        let full = Rect::new(0.0, 0.0, 1000.0, 48.0);
        let layout = centre_layout(full, 200.0, 600.0, COPY_MIN_W);
        let layout = layout.unwrap_or(CentreLayout { pill: Rect::ZERO, with_copy: false, copy: None, gear: None });
        assert!(layout.pill.min_x >= 200.0 && layout.pill.max_x <= 600.0);
        assert!(layout.gear.is_some_and(|g| g.max_x <= 600.0));
    }

    #[test]
    fn zoom_menu_climbs_to_the_ceiling_and_click_zoom_values_are_closed() {
        let percents = ZOOM_MENU.iter().filter_map(|option| match option.zoom {
            Zoom::Percent(p) => Some(p),
            _ => None,
        });
        let mut last = 0.0;
        for percent in percents {
            assert!(percent > last && percent <= MAX_ZOOM);
            last = percent;
        }
        assert_eq!(last, MAX_ZOOM);
        assert_eq!(CLICK_ZOOMS, [100, 200, 300, 400, 800]);
        assert!(valid_click_zoom(400));
        assert!(!valid_click_zoom(500));
    }

    #[test]
    fn right_controls_follow_the_active_view() {
        assert!(right_controls(ViewMode::Survey).auto_advance);
        assert!(!right_controls(ViewMode::Survey).zoom);
        assert!(right_controls(ViewMode::Map).filmstrip);
        assert!(!right_controls(ViewMode::Map).thumbnails);
        let detail = right_controls(ViewMode::Detail);
        assert!(detail.before_after && detail.face_boxes && detail.filmstrip && detail.zoom && detail.click_zoom);
        assert!(right_controls(ViewMode::PhotoGrid).thumbnails);
    }
}
