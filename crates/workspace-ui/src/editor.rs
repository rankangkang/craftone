//! Curve, Color Mixer and Color Grading entry rows with optional side-panel docking.
use egui::{Align, Layout, Ui, vec2};
use lightcraft_workspace_api::editor::{Action, Editor, Row};

use crate::{form::measuring, icon_button, icons::Icon, labels::Labels, sections};

pub const KEYS: &[&str] = &["B&W Mixer", "Color Grading", "Color Mixer", "Curve", "Open in side panel"];

fn icon(editor: Editor) -> Icon {
    match editor {
        Editor::Curve => Icon::Curve,
        Editor::Mixer => Icon::Radial,
        Editor::Grading => Icon::Presets,
    }
}

fn title(editor: Editor, bw: bool) -> &'static str {
    if editor == Editor::Mixer && bw { "B&W Mixer" } else { editor.title() }
}

/// Draw one editor entry row and return its typed intent. Opening a flyout reveals its content.
pub fn show(ui: &mut Ui, row: &Row, text: &Labels, workspace_style: bool) -> Option<Action> {
    let key = row.editor.key();
    let label = text.text(title(row.editor, row.bw));
    let icon = icon(row.editor);
    ui.push_id(("editor-row", row.photo, key), |ui| {
        let open = row.open && !row.side;
        let mut action = None;
        let hit = if row.dockable {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let width = (ui.available_width() - 32.0).max(1.0);
                let hit = ui
                    .allocate_ui_with_layout(vec2(width, 29.0), Layout::top_down(Align::Min), |ui| {
                        sections::flyout_row(ui, key, label, icon, open, workspace_style)
                    })
                    .inner;
                let dock = icon_button::show(
                    ui,
                    &format!("dock-{key}"),
                    Icon::Sidebar,
                    vec2(32.0, 29.0),
                    row.side,
                    ui.is_enabled(),
                    text.text("Open in side panel"),
                );
                if dock.clicked() && !measuring(ui) && ui.is_enabled() {
                    action = Some(Action::ToggleDock { photo: row.photo, editor: row.editor });
                }
                (hit, dock.clicked())
            })
            .inner
        } else {
            (sections::flyout_row(ui, key, label, icon, open, workspace_style), false)
        };
        let (row_hit, docked) = hit;
        if !docked && row_hit.clicked() && !measuring(ui) && ui.is_enabled() {
            if !row.open || row.side {
                let mut target = row_hit.rect;
                target.max.y += ui.clip_rect().height().min(430.0) - target.height();
                ui.scroll_to_rect(target, Some(Align::Min));
            }
            action = Some(Action::Toggle { photo: row.photo, editor: row.editor });
        }
        if measuring(ui) { None } else { action }
    })
    .inner
}
