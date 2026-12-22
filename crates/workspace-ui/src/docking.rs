//! Reusable geometry and layout planning over the framework's docking model.
//!
//! The host owns persisted panel identities, permissions, atomic validation, window assembly and
//! panel bodies; these helpers only read layouts and propose widths, merges or split edits.

use craft::behavior::Axis;
use craft::behavior::dock::{Action, DockEdge, DockPlacement, DockSide, Layout, Location, Node, SplitSize};
use craft::ui::docking::DockConfig;
use egui::Rect;

// Room the dock takes beyond its columns' minimum widths: a column's card inset and the gap
// between a dock and the photo.
const COLUMN_CHROME: f32 = 16.0;
/// Gap between a dock and the photo.
const DOCK_GAP: f32 = 8.0;

/// One docked column as fitting sees it: its first panel, stored width and minimum width.
#[derive(Clone, Copy, Debug, PartialEq)]
struct DockedColumn<P> {
    first: P,
    width: f32,
    min: f32,
}

/// The docked columns that have a width of their own, and how many docks hold them.
fn docked_columns<P: Copy>(layout: &Layout<P>, minimum: impl Fn(P) -> f32) -> (Vec<DockedColumn<P>>, usize) {
    let mut docked = Vec::new();
    let mut docks = 0;
    let mut nodes: Vec<_> = layout.root.iter().collect();
    while let Some(node) = nodes.pop() {
        match node {
            Node::Split { first, second, .. } => nodes.extend([&**first, &**second]),
            Node::Dock { columns, .. } => {
                let before = docked.len();
                for column in columns {
                    let panels = || column.groups.iter().flat_map(|group| group.panels.iter().copied());
                    if let (Some(width), Some(first)) = (column.width, panels().next()) {
                        let min = panels().map(&minimum).fold(0.0, f32::max);
                        docked.push(DockedColumn { first, width, min });
                    }
                }
                docks += usize::from(docked.len() > before);
            }
            _ => {}
        }
    }
    (docked, docks)
}

/// Resize actions narrowing docked columns in proportion to their width above minimum, leaving
/// the photo `photo_min` of `room`. Empty when everything already fits.
pub fn narrow_plan<P: Copy>(layout: &Layout<P>, room: f32, photo_min: f32, minimum: impl Fn(P) -> f32) -> Vec<(P, f32)> {
    let (docked, _) = docked_columns(layout, minimum);
    let excess = docked.iter().map(|column| column.width).sum::<f32>() + photo_min - room;
    let give: f32 = docked.iter().map(|column| (column.width - column.min).max(0.0)).sum();
    // (`>` rather than `>=` so a NaN width or room leaves the layout as it is)
    if !(room.is_finite() && excess > 0.0 && give > 0.0) {
        return Vec::new();
    }
    let share = (excess / give).min(1.0);
    docked.into_iter().map(|column| (column.first, column.width - (column.width - column.min).max(0.0) * share)).collect()
}

/// Whether the docked columns at their minimum widths leave the photo its minimum in `room`.
/// A non-numeric room counts as fitting.
pub fn fits_at_minimum<P: Copy>(layout: &Layout<P>, room: f32, photo_min: f32, minimum: impl Fn(P) -> f32) -> bool {
    let (docked, docks) = docked_columns(layout, minimum);
    let columns: f32 = docked.iter().map(|column| column.min + COLUMN_CHROME).sum();
    room.is_nan() || columns + docks as f32 * DOCK_GAP + photo_min <= room
}

/// A dock's photo-side column merged into the outer column.
#[derive(Clone, Debug, PartialEq)]
pub struct ColumnMerge<P> {
    pub target: P,
    pub moving: Vec<P>,
    pub active: P,
}

/// Merge one dock's photo-side column into the column outside it, keeping the tab the user last
/// chose when it joined the merged group. `None` when no dock has two columns.
pub fn merge_plan<P: Copy + Eq>(layout: &Layout<P>, front: Option<P>) -> Option<ColumnMerge<P>> {
    let mut nodes: Vec<_> = layout.root.iter().collect();
    while let Some(node) = nodes.pop() {
        match node {
            Node::Split { first, second, .. } => nodes.extend([&**first, &**second]),
            Node::Dock { columns, .. } => {
                let [.., outer, inner] = columns.as_slice() else { continue };
                let Some(group) = outer.groups.first() else { continue };
                let Some(target) = group.panels.first().copied() else { continue };
                let moving: Vec<P> = inner.groups.iter().flat_map(|group| group.panels.iter().copied()).collect();
                let active = front.filter(|panel| moving.contains(panel)).or_else(|| group.active_panel().copied()).unwrap_or(target);
                return Some(ColumnMerge { target, moving, active });
            }
            _ => {}
        }
    }
    None
}

/// Whether the document panel is docked alone in a tab group of its own.
pub fn document_alone<P: Copy + Eq>(layout: &Layout<P>, canvas: P) -> bool {
    let mut nodes: Vec<_> = layout.root.iter().collect();
    let mut alone = false;
    while let Some(node) = nodes.pop() {
        match node {
            Node::Split { first, second, .. } => nodes.extend([&**first, &**second]),
            Node::Tabs { panels, .. } => alone |= panels.as_slice() == [canvas],
            _ => {}
        }
    }
    alone
}

/// Whether a hidden panel's recorded location would restore it over the document view.
pub fn hidden_restores_over_document<P: PartialEq>(hidden: &[(P, Location<P>)], canvas: &P) -> bool {
    hidden.iter().any(|(_, location)| {
        location.anchor.as_ref() == Some(canvas) && matches!(location.placement, DockPlacement::Tab { .. } | DockPlacement::Split(DockSide::Center))
    })
}

/// Width published to legacy width controls from a panel's docked, floating or split location.
pub fn published_width<P>(location: &Location<P>) -> Option<f32> {
    let column = location.group.as_ref().and_then(|group| group.column);
    match (&location.floating, column, &location.placement, location.size) {
        (Some(rect), ..) => Some(rect.width()),
        (None, Some(column), ..) => column.width,
        (None, None, DockPlacement::Split(DockSide::Start), Some(SplitSize::FixedFirst(width)))
        | (None, None, DockPlacement::Split(DockSide::End), Some(SplitSize::FixedSecond(width))) => Some(width),
        _ => None,
    }
}

/// The last horizontal split action that sizes the branch containing `panel`, matching the
/// established width-control traversal.
pub fn split_resize_for_panel<P: Copy + Eq>(layout: &Layout<P>, panel: P, width: f32) -> Option<Action<P>> {
    let mut change = None;
    let mut nodes: Vec<(&Node<P>, Vec<bool>)> = layout.root.as_ref().map(|node| vec![(node, Vec::new())]).unwrap_or_default();
    while let Some((node, path)) = nodes.pop() {
        if let Node::Split { axis, first, second, .. } = node {
            let contains = |node: &Node<P>| match node {
                Node::Tabs { panels, .. } => panels.contains(&panel),
                Node::Stack { entries, .. } => entries.iter().any(|entry| entry.panel == panel),
                _ => false,
            };
            if *axis == Axis::X {
                if contains(first) {
                    change = Some(Action::resize_split(path.clone(), SplitSize::FixedFirst(width)));
                }
                if contains(second) {
                    change = Some(Action::resize_split(path.clone(), SplitSize::FixedSecond(width)));
                }
            }
            let mut second_path = path.clone();
            second_path.push(true);
            let mut first_path = path;
            first_path.push(false);
            nodes.push((second, second_path));
            nodes.push((first, first_path));
        }
    }
    change
}

/// The columns of the dock on `side`, from the window edge inwards: width and the panels of
/// each group. A column without a width of its own reads as NaN.
pub fn side_columns<P: Clone>(layout: &Layout<P>, side: DockEdge) -> Vec<(f32, Vec<Vec<P>>)> {
    let mut nodes: Vec<_> = layout.root.iter().collect();
    while let Some(node) = nodes.pop() {
        match node {
            Node::Split { first, second, .. } => nodes.extend([&**first, &**second]),
            Node::Dock { side: dock, columns, .. } if *dock == side => {
                return columns
                    .iter()
                    .map(|column| (column.width.unwrap_or(f32::NAN), column.groups.iter().map(|group| group.panels.clone()).collect()))
                    .collect();
            }
            _ => {}
        }
    }
    Vec::new()
}

/// `rect` with its width replaced, keeping its position and height.
pub fn rect_with_width(rect: Rect, width: f32) -> Rect {
    Rect::from_min_size(rect.min, egui::vec2(width, rect.height()))
}

/// How the photo workspace's dock behaves: empty-edge drops make a dock, the photo takes no tabs,
/// and floating panels stay in the app window.
pub fn dock_config() -> DockConfig {
    DockConfig::default().side_edge_zones(false).new_dock_zones(true).close_others_item(true).native_windows(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use craft::behavior::dock::{Column, Group};

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum P {
        Library,
        Tools,
        Presets,
        Canvas,
    }

    fn column(panel: P, width: f32) -> Column<P> {
        Column::new(vec![Group::new(vec![panel], 0)]).with_width(width)
    }

    fn layout() -> Layout<P> {
        let start = Node::dock(DockEdge::Start, vec![column(P::Library, 300.0)]);
        let end = Node::dock(DockEdge::End, vec![column(P::Tools, 300.0)]);
        let root = Node::split(
            Axis::X,
            SplitSize::FixedFirst(300.0),
            start,
            Node::split(Axis::X, SplitSize::FixedSecond(300.0), Node::tabs(vec![P::Canvas], 0), end),
        );
        Layout::new(Some(root), Vec::new())
    }

    #[test]
    fn narrow_plan_reduces_columns_toward_their_minimum_and_fit_tracks_the_photo_room() {
        let layout = layout();
        let minimum = |panel| match panel {
            P::Library => 200.0,
            P::Tools => 200.0,
            P::Presets => 250.0,
            P::Canvas => 360.0,
        };
        let room = 800.0;
        let plan = narrow_plan(&layout, room, 360.0, minimum);
        assert_eq!(plan.len(), 2);
        assert!(plan.iter().all(|(_, width)| (200.0..300.0).contains(width)), "{plan:?}");
        let (docked, _) = docked_columns(&layout, minimum);
        assert!(plan.iter().map(|(_, width)| width).sum::<f32>() < docked.iter().map(|column| column.width).sum::<f32>());
        assert!(!fits_at_minimum(&layout, room, 360.0, minimum));
        assert!(fits_at_minimum(&layout, 820.0, 360.0, minimum));
        assert!(fits_at_minimum(&layout, f32::NAN, 360.0, minimum));
    }

    #[test]
    fn merge_plan_merges_the_innermost_column_and_keeps_the_chosen_front_tab() {
        let start = Node::dock(DockEdge::Start, vec![column(P::Library, 200.0)]);
        let end = Node::dock(DockEdge::End, vec![column(P::Tools, 240.0), column(P::Presets, 300.0)]);
        let root = Node::split(
            Axis::X,
            SplitSize::FixedFirst(200.0),
            start,
            Node::split(Axis::X, SplitSize::FixedSecond(540.0), Node::tabs(vec![P::Canvas], 0), end),
        );
        let layout = Layout::new(Some(root), Vec::new());
        let plan = merge_plan(&layout, Some(P::Presets)).expect("two columns merge");
        assert_eq!(plan.target, P::Tools);
        assert_eq!(plan.moving, [P::Presets]);
        assert_eq!(plan.active, P::Presets);
        assert_eq!(merge_plan(&layout, None).map(|plan| plan.active), Some(P::Tools));
        let single = Layout::new(Some(Node::dock(DockEdge::End, vec![column(P::Tools, 240.0)])), Vec::new());
        assert_eq!(merge_plan(&single, None), None);
    }

    #[test]
    fn split_resize_edits_the_horizontal_branch_containing_the_panel() {
        let layout = Layout::new(
            Some(Node::split(Axis::X, SplitSize::FixedFirst(100.0), Node::tabs(vec![P::Tools], 0), Node::tabs(vec![P::Canvas], 0))),
            Vec::new(),
        );
        let action = split_resize_for_panel(&layout, P::Canvas, 280.0).expect("horizontal split");
        assert!(matches!(
            action,
            Action::ResizeSplit { ref path, size: SplitSize::FixedSecond(280.0), .. } if path.is_empty()
        ));
        assert!(split_resize_for_panel(&layout, P::Library, 280.0).is_none());
    }

    #[test]
    fn document_and_hidden_checks_refuse_sharing_the_photo_view() {
        let shared = Layout::new(Some(Node::tabs(vec![P::Canvas, P::Tools], 0)), Vec::new());
        assert!(!document_alone(&shared, P::Canvas));
        let alone = Layout::new(Some(Node::tabs(vec![P::Canvas], 0)), Vec::new());
        assert!(document_alone(&alone, P::Canvas));
        let tab_over = Location::new(Some(P::Canvas), DockPlacement::tab(None));
        assert!(hidden_restores_over_document(&[(P::Tools, tab_over)], &P::Canvas));
        let beside = Location::new(Some(P::Canvas), DockPlacement::group(false, None));
        assert!(!hidden_restores_over_document(&[(P::Tools, beside)], &P::Canvas));
    }

    #[test]
    fn published_width_ignores_vertical_splits_and_sibling_widths() {
        let mut location: Location<P> = Location::new(None, DockPlacement::Split(DockSide::Top));
        location.size = Some(SplitSize::FixedFirst(180.0));
        assert_eq!(published_width(&location), None);
        location.placement = DockPlacement::Split(DockSide::Start);
        assert_eq!(published_width(&location), Some(180.0));
        location.floating = Some(Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(390.0, 450.0)));
        assert_eq!(published_width(&location), Some(390.0));
    }
}
