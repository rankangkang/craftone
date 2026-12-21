//! Thin adapter between the Edit panel session and the independent editor entry rows.
use std::sync::Arc;

use lightcraft_catalog::PhotoId;
use lightcraft_workspace_api::editor::{Action, Editor};
use lightcraft_workspace_runtime::{editor as runtime, photos};
use lightcraft_workspace_ui::{editor as view, labels::Labels};

use crate::LightcraftApp;

fn words(ctx: &egui::Context) -> Arc<Labels> {
    super::basic::words(ctx, "workspace-editor-words", view::KEYS.iter().copied())
}

/// Draw one editor row. Returns whether its content should be shown inline this frame (it was open,
/// and not docked, before this pass's click).
pub(super) fn row(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId, editor: Editor) -> bool {
    let key = editor.key();
    let photo = photos::key(app.runtime().session(), id);
    let open = app.ui.flyout_open(key);
    let side = app.ui.workflow.as_ref().is_some_and(|w| w.auxiliary == Some(key));
    let dockable = crate::workspace::auxiliary::available(app, ui.ctx());
    let state = runtime::State { open, side, dockable };
    let Some(model) = runtime::read(app.runtime().session(), photo, editor, state) else { return false };
    let text = words(ui.ctx());
    let workspace_style = app.ui.presentation().workspace_controls;
    if let Some(action) = view::show(ui, &model, &text, workspace_style) {
        let result = runtime::command(app.runtime().session(), &action);
        if let Err(error) = result {
            app.ui.status = error;
        } else {
            match action {
                Action::Toggle { .. } => {
                    if side {
                        crate::workspace::auxiliary::close(app);
                    }
                    app.ui.toggle_flyout(key);
                }
                Action::ToggleDock { .. } => crate::workspace::auxiliary::toggle(app, key),
            }
        }
    }
    open && !side
}
