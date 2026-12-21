//! Engine-free right tool strip state, geometry and typed actions.

use crate::geometry::Rect;

pub const BUTTON_H: f32 = 40.0;
pub const GAP: f32 = 6.0;
pub const SEPARATOR_H: f32 = 1.0;
pub const PANEL_MARGIN_Y: f32 = 8.0;
/// Nine buttons, two separators and ten gaps.
pub const TOP_H: f32 = 9.0 * BUTTON_H + 2.0 * SEPARATOR_H + 10.0 * GAP;
/// Two buttons and one gap.
pub const BOTTOM_H: f32 = 2.0 * BUTTON_H + GAP;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RightPanel {
    #[default]
    None,
    Edit,
    Crop,
    Remove,
    Masking,
    RedEye,
    Versions,
    Activity,
    Keywords,
    Info,
    Profiles,
    Bursts,
    Negative,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    Presets,
    Edit,
    Crop,
    Remove,
    Masking,
    RedEye,
    Versions,
    Activity,
    Keywords,
    Info,
}

impl Target {
    pub const fn id(self) -> &'static str {
        match self {
            Self::Presets => "presets",
            Self::Edit => "edit",
            Self::Crop => "crop",
            Self::Remove => "remove",
            Self::Masking => "masking",
            Self::RedEye => "redeye",
            Self::Versions => "versions",
            Self::Activity => "activity",
            Self::Keywords => "keywords",
            Self::Info => "info",
        }
    }

    pub const fn right_panel(self) -> Option<RightPanel> {
        match self {
            Self::Presets => None,
            Self::Edit => Some(RightPanel::Edit),
            Self::Crop => Some(RightPanel::Crop),
            Self::Remove => Some(RightPanel::Remove),
            Self::Masking => Some(RightPanel::Masking),
            Self::RedEye => Some(RightPanel::RedEye),
            Self::Versions => Some(RightPanel::Versions),
            Self::Activity => Some(RightPanel::Activity),
            Self::Keywords => Some(RightPanel::Keywords),
            Self::Info => Some(RightPanel::Info),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StripIcon {
    Presets,
    Sliders,
    Crop,
    Eraser,
    Mask,
    Eye,
    Versions,
    Activity,
    More,
    Tag,
    Info,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DockPanel {
    Presets,
    Tools,
}

impl DockPanel {
    pub const fn id(self) -> &'static str {
        match self {
            Self::Presets => "presets",
            Self::Tools => "tools",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Presets => "Presets",
            Self::Tools => "Tools",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonTarget {
    Panel(Target),
    About,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StripButton {
    pub id: &'static str,
    pub icon: StripIcon,
    pub tip: &'static str,
    pub active: bool,
    pub enabled: bool,
    pub target: ButtonTarget,
    pub menu: Option<DockPanel>,
    pub separator_after: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub library: u64,
    pub has_photo: bool,
    pub right: RightPanel,
    pub presets: bool,
    pub locked: bool,
}

impl Snapshot {
    fn tools_open(self) -> bool {
        self.right != RightPanel::None
    }

    pub fn top_buttons(self) -> [StripButton; 9] {
        let presets_on = self.presets;
        let edit_on = matches!(self.right, RightPanel::Edit | RightPanel::Profiles);
        let more = self.has_photo;
        [
            StripButton {
                id: "presets",
                icon: StripIcon::Presets,
                tip: "Presets (Shift+P)",
                active: presets_on,
                enabled: more || presets_on,
                target: ButtonTarget::Panel(Target::Presets),
                menu: Some(DockPanel::Presets),
                separator_after: false,
            },
            StripButton {
                id: "edit",
                icon: StripIcon::Sliders,
                tip: "Edit (E)",
                active: edit_on,
                enabled: more || edit_on,
                target: ButtonTarget::Panel(Target::Edit),
                menu: Some(DockPanel::Tools),
                separator_after: true,
            },
            tools_button("crop", StripIcon::Crop, "Crop & Rotate (C)", Target::Crop, self.right == RightPanel::Crop, more),
            tools_button("remove", StripIcon::Eraser, "Remove (H)", Target::Remove, self.right == RightPanel::Remove, more),
            tools_button("masking", StripIcon::Mask, "Masking (M)", Target::Masking, self.right == RightPanel::Masking, more),
            StripButton {
                id: "redeye",
                icon: StripIcon::Eye,
                tip: "Red Eye",
                active: self.right == RightPanel::RedEye,
                enabled: more || self.right == RightPanel::RedEye,
                target: ButtonTarget::Panel(Target::RedEye),
                menu: Some(DockPanel::Tools),
                separator_after: true,
            },
            StripButton {
                id: "versions",
                icon: StripIcon::Versions,
                tip: "Versions (Shift+V)",
                active: self.right == RightPanel::Versions,
                enabled: more || self.right == RightPanel::Versions,
                target: ButtonTarget::Panel(Target::Versions),
                menu: Some(DockPanel::Tools),
                separator_after: false,
            },
            StripButton {
                id: "activity",
                icon: StripIcon::Activity,
                tip: "History & Activity (Y)",
                active: self.right == RightPanel::Activity,
                enabled: true,
                target: ButtonTarget::Panel(Target::Activity),
                menu: Some(DockPanel::Tools),
                separator_after: false,
            },
            StripButton {
                id: "more",
                icon: StripIcon::More,
                tip: "More",
                active: false,
                enabled: true,
                target: ButtonTarget::About,
                menu: None,
                separator_after: false,
            },
        ]
    }

    pub fn bottom_buttons(self) -> [StripButton; 2] {
        let more = self.has_photo;
        [
            StripButton {
                id: "keywords",
                icon: StripIcon::Tag,
                tip: "Keywords (K)",
                active: self.right == RightPanel::Keywords,
                enabled: more || self.right == RightPanel::Keywords,
                target: ButtonTarget::Panel(Target::Keywords),
                menu: Some(DockPanel::Tools),
                separator_after: false,
            },
            StripButton {
                id: "info",
                icon: StripIcon::Info,
                tip: "Info (I)",
                active: self.right == RightPanel::Info,
                enabled: more || self.right == RightPanel::Info,
                target: ButtonTarget::Panel(Target::Info),
                menu: Some(DockPanel::Tools),
                separator_after: false,
            },
        ]
    }

    pub fn target_enabled(self, target: Target) -> bool {
        self.top_buttons().into_iter().chain(self.bottom_buttons()).any(|button| button.enabled && button.target == ButtonTarget::Panel(target))
    }

    pub fn dock_menu(self, panel: DockPanel) -> DockMenu {
        let (open, target_open, target) = match panel {
            DockPanel::Presets => (self.presets, self.tools_open(), DockPanel::Tools),
            DockPanel::Tools => (self.tools_open(), self.presets, DockPanel::Presets),
        };
        DockMenu { panel, target, open, can_close: open && !self.locked, target_open }
    }
}

fn tools_button(id: &'static str, icon: StripIcon, tip: &'static str, target: Target, active: bool, more: bool) -> StripButton {
    StripButton {
        id,
        icon,
        tip,
        active,
        enabled: more || active,
        target: ButtonTarget::Panel(target),
        menu: Some(DockPanel::Tools),
        separator_after: false,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DockMenu {
    pub panel: DockPanel,
    pub target: DockPanel,
    pub open: bool,
    pub can_close: bool,
    pub target_open: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockOperation {
    Close,
    Move,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DockAction {
    pub panel: DockPanel,
    pub operation: DockOperation,
    pub target: Option<DockPanel>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Open(Target),
    About,
    Dock(DockAction),
}

pub fn scrolls(available_height: f32) -> bool {
    TOP_H + GAP + BOTTOM_H > available_height
}

/// How much of `outer_width` a fixed-width panel with centered content leaves unavailable to
/// its neighbour when the child overflows. `margin_x` is the frame's total horizontal margin.
pub fn centered_reservation(outer_width: f32, child_width: f32, margin_x: f32) -> f32 {
    let content_width = (outer_width - margin_x).max(0.0);
    let centered_overflow = (child_width - content_width).max(0.0) / 2.0;
    (outer_width - centered_overflow).max(0.0)
}

/// The original presentation footprint, fixed to the outside edge in both directions.
pub fn presentation_rect(mut slot: Rect, width: f32, rtl: bool) -> Rect {
    if rtl {
        slot.max_x = slot.min_x + width;
    } else {
        slot.min_x = slot.max_x - width;
    }
    slot
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_threshold_keeps_both_groups_when_they_fit_and_scrolls_when_short() {
        assert_eq!(TOP_H, 422.0);
        assert_eq!(BOTTOM_H, 86.0);
        assert!(!scrolls(TOP_H + GAP + BOTTOM_H));
        assert!(scrolls(TOP_H + GAP + BOTTOM_H - 0.5));
    }

    #[test]
    fn reservation_matches_panel_overflow_and_presentation_stays_anchored() {
        assert_eq!(centered_reservation(48.0, 32.0, 2.0), 48.0);
        let expected = 48.0 - (48.0 - (48.0 - 2.0)) / 2.0;
        assert_eq!(centered_reservation(48.0, 48.0, 2.0), expected);
        let slot = Rect::new(100.0, 0.0, 148.0, 500.0);
        assert_eq!(presentation_rect(slot, 48.0, false), slot);
        assert_eq!(presentation_rect(slot, 48.0, true), Rect::new(100.0, 0.0, 148.0, 500.0));
        let narrow = Rect::new(100.0, 0.0, 140.0, 500.0);
        assert_eq!(presentation_rect(narrow, 48.0, false), Rect::new(92.0, 0.0, 140.0, 500.0));
        assert_eq!(presentation_rect(narrow, 48.0, true), Rect::new(100.0, 0.0, 148.0, 500.0));
    }

    #[test]
    fn buttons_follow_photo_and_panel_state() {
        let empty = Snapshot { library: 1, has_photo: false, right: RightPanel::None, presets: false, locked: false };
        let top = empty.top_buttons();
        assert!(!top[0].enabled && !top[1].enabled && top[7].enabled && top[8].enabled);
        assert_eq!(top[5].target, ButtonTarget::Panel(Target::RedEye));
        assert!(top[1].separator_after && top[5].separator_after);
        let open = Snapshot { has_photo: false, right: RightPanel::Edit, presets: true, ..empty };
        let top = open.top_buttons();
        assert!(top[0].active && top[1].active && top[1].enabled);
        assert!(open.bottom_buttons().iter().all(|button| !button.enabled));
        assert!(open.target_enabled(Target::Edit));
        assert!(!open.target_enabled(Target::Info));
    }

    #[test]
    fn dock_menu_reflects_open_panels_and_lock() {
        let state = Snapshot { library: 1, has_photo: true, right: RightPanel::Edit, presets: true, locked: true };
        let presets = state.dock_menu(DockPanel::Presets);
        assert!(presets.open && presets.target_open && !presets.can_close);
        let tools = state.dock_menu(DockPanel::Tools);
        assert_eq!(tools.target, DockPanel::Presets);
    }
}
