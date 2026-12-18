//! The fixed Library sources at the top of the left sidebar.
use lightcraft_workspace_api::sidebar::{SideEvent, SideRow, SideSpec, SourceKind, SourceSnapshot};

use crate::labels::Labels;

use super::rows::{SideOutput, side_list};

pub const KEYS: &[&str] = &[
    "Library",
    "All Photos",
    "Recently Added",
    "Picks",
    "Missing Photos",
    "Recently Deleted",
    "Some missing originals were on a temporary KDE mount. Open File → Find Missing Photos… and select the matching folder on a permanent mount of the same share.",
];

/// Presentation inputs for the sources list.
pub struct SourceView<'a> {
    pub show_counts: bool,
    /// Width of the visible sidebar viewport, used to wrap the KDE recovery note.
    pub viewport_width: f32,
    /// Already translated KDE recovery note.
    pub kde_note: &'a str,
}

/// What one sources pass reported.
#[derive(Default)]
pub struct SourceOutput {
    pub side: SideOutput,
    pub activate: Option<SourceKind>,
}

/// Draw the Library sources and the Missing Photos recovery note when it applies.
pub fn sources(ui: &mut egui::Ui, snapshot: &SourceSnapshot, view: SourceView<'_>, labels: &Labels) -> SourceOutput {
    let rows: Vec<SideRow> =
        snapshot.rows.iter().map(|row| SideRow::new(row.kind.id(), row.kind.icon(), labels.text(row.kind.title())).count(row.count)).collect();
    let selected = snapshot.selected.map(SourceKind::id);
    let spec = SideSpec::new("sources", labels.text("Library"), view.show_counts).flat().selected(selected);
    let side = side_list(ui, spec, rows, labels);
    let activate = side.events.iter().find_map(|event| match event {
        SideEvent::Activate(key) => SourceKind::from_id(key),
        _ => None,
    });
    if snapshot.shows_kde_note() {
        ui.scope(|ui| {
            ui.set_max_width(view.viewport_width);
            ui.add(egui::Label::new(view.kde_note).wrap());
        });
    }
    SourceOutput { side, activate }
}
