//! Engine-free top bar data, layout and typed actions.

use crate::geometry::Rect;

pub const TITLEBAR_REGION: &str = "region:titlebar";
pub const SEARCH_MAX_W: f32 = 640.0;
pub const SEARCH_MIN_W: f32 = 190.0;
pub const SEARCH_H: f32 = 28.0;
pub const NARROW_BAR_W: f32 = 760.0;
pub const NARROW_BREAKPOINT_W: f32 = 760.0;
pub const FILTER_TIP_KEY: &str = "Filter bar — {active} active filter{}";
pub const UNSAVED_TIP_KEY: &str =
    "{n} change{} saved in memory but not written to disk: {e}\nCraftone retries automatically; quitting now would lose {}.";

const LEFT_WINDOWED: f32 = 78.0;
const LEFT_FULLSCREEN: f32 = 16.0;
const LEFT_STANDARD: f32 = 10.0;
const RIGHT_MARGIN: f32 = 12.0;
const CENTER_RIGHT_RESERVE: f32 = 310.0;
const MENU_LEFT_RESERVE: f32 = 140.0;
const MENU_GAP: f32 = 24.0;
const NARROW_START_NATIVE: f32 = 106.0;
const NARROW_START_IN_WINDOW: f32 = 162.0;
const NARROW_END_UNSAVED: f32 = 160.0;
const NARROW_END_SAVED: f32 = 120.0;
const NARROW_SEARCH_MIN_W: f32 = 24.0;
const NARROW_SEARCH_HALF_H: f32 = 14.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AppearanceMode {
    #[default]
    Auto,
    Light,
    Dark,
}

impl AppearanceMode {
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Auto => "Sync with System",
            Self::Light => "Light Mode",
            Self::Dark => "Dark Mode",
        }
    }

    pub const fn icon(self) -> AppearanceIcon {
        match self {
            Self::Auto => AppearanceIcon::Monitor,
            Self::Light => AppearanceIcon::Sun,
            Self::Dark => AppearanceIcon::Moon,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppearanceIcon {
    Monitor,
    Sun,
    Moon,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RightIcon {
    Discord,
    Cloud,
    Help,
    Share,
    Import,
    Bell,
}

impl RightIcon {
    pub const ALL: [Self; 6] = [Self::Discord, Self::Cloud, Self::Help, Self::Share, Self::Import, Self::Bell];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Discord => "discord",
            Self::Cloud => "cloud",
            Self::Help => "help",
            Self::Share => "share",
            Self::Import => "import",
            Self::Bell => "bell",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsaved {
    pub count: usize,
    pub error: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchModel {
    pub library: u64,
    pub text: String,
    pub focus: bool,
    pub carrying: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FilterModel {
    pub active: bool,
    pub count: usize,
    pub bar: bool,
}

impl FilterModel {
    pub fn filtering(self) -> bool {
        self.active || self.bar
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutState {
    pub integrated_titlebar: bool,
    pub fullscreen: bool,
    pub workspace_controls: bool,
    pub native_menu: bool,
    pub unsaved: bool,
    pub menu_width: f32,
}

impl LayoutState {
    pub fn margins(self) -> (f32, f32) {
        let left = match (self.integrated_titlebar, self.fullscreen) {
            (true, false) => LEFT_WINDOWED,
            (true, true) => LEFT_FULLSCREEN,
            (false, _) => LEFT_STANDARD,
        };
        (left, RIGHT_MARGIN)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub left_margin: f32,
    pub right_margin: f32,
    /// The whole bar, including the margins the panel leaves outside `full`.
    pub bar: Rect,
    pub search: Rect,
    pub narrow: bool,
}

/// Pure top bar geometry. `full` is the panel content rectangle after its horizontal margins.
pub fn layout(full: Rect, state: LayoutState) -> Layout {
    let (left, right) = state.margins();
    let bar = Rect::new(full.min_x - left, full.min_y, full.max_x + right, full.max_y);
    let mut search_width = SEARCH_MAX_W.min(2.0 * (full.max_x - CENTER_RIGHT_RESERVE - bar.center_x())).max(SEARCH_MIN_W);
    if !state.native_menu {
        let menus_right = full.min_x + MENU_LEFT_RESERVE + state.menu_width.max(0.0) + MENU_GAP;
        search_width = search_width.min(2.0 * (bar.center_x() - menus_right)).max(SEARCH_MIN_W);
    }
    let narrow = state.workspace_controls && bar.width() < NARROW_BAR_W;
    let search = if narrow {
        let start = full.min_x + if state.native_menu { NARROW_START_NATIVE } else { NARROW_START_IN_WINDOW };
        let end = full.max_x - if state.unsaved { NARROW_END_UNSAVED } else { NARROW_END_SAVED };
        Rect::new(start.min(end - NARROW_SEARCH_MIN_W), full.center_y() - NARROW_SEARCH_HALF_H, end, full.center_y() + NARROW_SEARCH_HALF_H)
    } else {
        Rect::from_center_size(bar.center_x(), full.center_y(), search_width, SEARCH_H)
    };
    Layout { left_margin: left, right_margin: right, bar, search, narrow }
}

pub fn right_icon_visible(icon: RightIcon, workspace_controls: bool, content_width: f32, unsaved: bool) -> bool {
    if icon == RightIcon::Cloud {
        return unsaved;
    }
    if workspace_controls && matches!(icon, RightIcon::Import | RightIcon::Share) {
        return false;
    }
    !(content_width < NARROW_BREAKPOINT_W && matches!(icon, RightIcon::Discord | RightIcon::Help))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub search: SearchModel,
    pub filters: FilterModel,
    pub layout: LayoutState,
    pub left_panel: bool,
    pub appearance: AppearanceMode,
    pub favorite_themes: Vec<String>,
    pub selected_theme: String,
    pub import_shortcut: Option<String>,
    pub unsaved: Option<Unsaved>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Search { library: u64, text: String },
    ToggleLeftPanel,
    Back,
    ToggleFilterBar,
    CycleAppearance,
    OpenAppearanceSettings,
    SelectTheme { id: String },
    Discord,
    KeyboardShortcuts,
    Export,
    ImportPhotos,
    Activity,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centred_search_keeps_its_cap_and_scales_with_the_window() {
        let state = LayoutState {
            integrated_titlebar: false,
            fullscreen: false,
            workspace_controls: false,
            native_menu: true,
            unsaved: false,
            menu_width: 0.0,
        };
        let wide = layout(Rect::new(0.0, 0.0, 1600.0, 42.0), state);
        assert_eq!(wide.search.width(), SEARCH_MAX_W);
        assert_eq!(wide.search.center_x(), wide.bar.center_x());
        assert_eq!(wide.bar.width(), 1622.0);
        let narrow = layout(Rect::new(0.0, 0.0, 900.0, 42.0), state);
        assert!((narrow.search.width() - 2.0 * (900.0 - 310.0 - narrow.bar.center_x())).abs() < 0.01);
        assert!(narrow.search.width() >= SEARCH_MIN_W);
    }

    #[test]
    fn in_window_menus_and_narrow_workspace_controls_fall_back_without_overlap() {
        let state = LayoutState {
            integrated_titlebar: true,
            fullscreen: false,
            workspace_controls: true,
            native_menu: false,
            unsaved: true,
            menu_width: 160.0,
        };
        let full = Rect::new(78.0, 0.0, 698.0, 42.0);
        let l = layout(full, state);
        assert_eq!(l.left_margin, LEFT_WINDOWED);
        assert_eq!(l.bar.width(), 710.0);
        assert!(l.narrow);
        assert_eq!(l.search.min_x, full.min_x + NARROW_START_IN_WINDOW);
        assert_eq!(l.search.max_x, full.max_x - NARROW_END_UNSAVED);
        assert_eq!(l.search.height(), SEARCH_H);
    }

    #[test]
    fn right_action_visibility_preserves_the_warning_and_workspace_rules() {
        assert!(right_icon_visible(RightIcon::Cloud, true, 400.0, true));
        assert!(!right_icon_visible(RightIcon::Cloud, true, 400.0, false));
        assert!(!right_icon_visible(RightIcon::Import, true, 1000.0, false));
        assert!(!right_icon_visible(RightIcon::Share, true, 1000.0, false));
        assert!(!right_icon_visible(RightIcon::Discord, false, 700.0, false));
        assert!(!right_icon_visible(RightIcon::Help, false, 700.0, false));
        assert!(right_icon_visible(RightIcon::Bell, false, 700.0, false));
    }
}
