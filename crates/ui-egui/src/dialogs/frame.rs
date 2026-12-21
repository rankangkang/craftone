//! Host adapter for the shared dialog frame: geometry, backdrop clicks, prompts and confirm style.

use super::{Dialog, LightcraftApp};
pub use lightcraft_workspace_api::dialogs::shell::{ConfirmStyle, DIALOG_CHROME_GUESS, DIALOG_MIN_BODY};
pub use lightcraft_workspace_ui::dialogs::shell::{clicked_backdrop, escaped_field, list_height};
pub(crate) use lightcraft_workspace_ui::form::field_escape_closes;

/// Open a one-field dialog that runs `command` with `params` + `{key: typed value}`.
pub fn prompt(app: &mut LightcraftApp, title: &str, hint: &str, value: &str, command: &str, params: serde_json::Value, key: &str) {
    let scope = if command == "version.rename" {
        app.runtime().active_photo_id().map(|id| lightcraft_workspace_runtime::saved::stamp(app.runtime().session(), id))
    } else {
        None
    };
    app.ui.dialog = Some(Dialog::TextPrompt {
        title: title.into(),
        hint: hint.into(),
        value: value.into(),
        command: command.into(),
        params,
        key: key.into(),
        scope,
    });
}

/// Dialogs that Return confirms with nothing focused (those with text fields confirm from the
/// field: `dialog_field`).
pub(super) fn return_confirms(dlg: &Dialog) -> bool {
    matches!(dlg, Dialog::CopySettings { .. } | Dialog::PasteSettings { .. })
}

/// A dialog's one text field: opening focus, selection, refusal refocus and Escape handling.
pub(super) fn dialog_field(ui: &mut egui::Ui, widget: &str, text: &mut String, hint: &str) -> bool {
    let ctx = ui.ctx().clone();
    let options = crate::text_field::options(&ctx);
    lightcraft_workspace_ui::dialogs::shell::dialog_field(ui, widget, text, crate::i18n::tr(hint), options)
}

/// How a dialog's confirm button looks: [`ConfirmStyle::Primary`] when it makes or brings in
/// something, plain when it deletes or removes, or when the dialog only shows something.
pub fn confirm_style(dlg: &Dialog) -> ConfirmStyle {
    match dlg {
        Dialog::ConfirmRejected { .. }
        | Dialog::ConfirmDelete { .. }
        | Dialog::EmptyRecentlyDeleted { .. }
        | Dialog::DeleteKeyword { .. }
        | Dialog::DeleteEffects { .. }
        | Dialog::DeletePresetGroup { .. }
        | Dialog::RemoveFolder { .. } => ConfirmStyle::Plain,
        _ if only_shows(dlg) => ConfirmStyle::Plain,
        _ => ConfirmStyle::Primary,
    }
}

/// A dialog that only shows something: one Close, nothing to confirm or cancel. (Synchronize
/// Folder is one when its folder turned out up to date.)
pub(super) fn only_shows(dlg: &Dialog) -> bool {
    matches!(
        dlg,
        Dialog::About
            | Dialog::Shortcuts
            | Dialog::Settings { .. }
            | Dialog::SystemInfo { .. }
            | Dialog::AllMetadata { .. }
            | Dialog::WhatsNew
            | Dialog::Welcome { .. }
            | Dialog::ManageEffects { .. }
            | Dialog::ViewOptions
            | Dialog::MergeResult { .. }
    ) || matches!(dlg, Dialog::SynchronizeFolder { counts: Some(c), .. } if c.up_to_date())
}
