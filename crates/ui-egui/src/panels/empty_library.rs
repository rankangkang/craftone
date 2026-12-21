//! A library with no photos yet: what the grid and the Detail view show instead of a dead end,
//! with Import Photos… and Import Lightroom Catalog… as buttons, and the view it opens on.

use egui::Rect;
use lightcraft_workspace_api::empty_library::{self as model, Hint, Intent};
use serde_json::json;

use super::workspace_text::HostText;
use crate::LightcraftApp;
use crate::shortcuts::Keymap;
use crate::state::ViewMode;

/// The library holds no photos: none, or only ones in Recently Deleted or browsed under Local.
pub fn is_empty(session: &lightcraft_engine::Session) -> bool {
    lightcraft_workspace_runtime::empty_library::is_empty(session)
}

/// What is shown is the empty library: not a folder browsed under Local nor Recently Deleted,
/// whose photos aren't in the library but are on screen.
pub fn shown(session: &lightcraft_engine::Session) -> bool {
    lightcraft_workspace_runtime::empty_library::shown(session)
}

/// At launch, an empty library opens on a grid with the sidebar, where the way in is (Detail had
/// only "Choose a photo in the grid" to say). Square Grid stays as it is; a library with photos
/// opens as left. The desktop host calls this before it notes what its settings file holds, so
/// the switch isn't saved for its own sake.
pub fn open_on_empty_library(app: &mut LightcraftApp) {
    if is_empty(&app.session) {
        if app.ui.view != ViewMode::SquareGrid {
            app.ui.view = ViewMode::PhotoGrid;
        }
        app.ui.left_panel = true;
    }
}

/// The line under the buttons: dropping works anywhere in the window, and the shortcut is the
/// one Import Photos… is bound to now, written as menus write it.
pub fn hint(keymap: &Keymap, mac: bool) -> String {
    let hint = empty_hint(keymap, mac);
    model::assemble_hint(crate::i18n::tr(hint.drop_key), hint.shortcut.as_deref())
}

/// The grid's second line when a view with no photos is not the empty library (an empty album, say):
/// the way in is File → Import Photos…, with the shortcut that command is bound to now, written as
/// menus write it. With no shortcut the sentence leaves it out.
pub fn no_photos_body(keymap: &Keymap, mac: bool) -> String {
    match crate::shortcuts::shortcut_of(keymap, "file.addPhotos") {
        Some(sc) => {
            crate::i18n::tr_format!("Import photos with File → Import Photos… ({}), or drop them here", crate::menubar::shortcut_text(sc, mac))
        }
        None => crate::i18n::tr("Import photos with File → Import Photos…, or drop them here").to_string(),
    }
}

fn empty_hint(keymap: &Keymap, mac: bool) -> Hint {
    let shortcut = crate::shortcuts::shortcut_of(keymap, "file.addPhotos").map(|sc| crate::menubar::shortcut_text(sc, mac));
    // the browser build reads dropped files, not folders
    if cfg!(target_arch = "wasm32") { Hint::browser(shortcut) } else { Hint::desktop(shortcut) }
}

/// The empty library's message and buttons, centred in `rect`. A click runs the command as its
/// menu item does; a refusal shows as a toast.
pub fn show(app: &mut LightcraftApp, ui: &mut egui::Ui, rect: Rect) {
    let mac = ui.ctx().os() == egui::os::OperatingSystem::Mac;
    let snapshot = lightcraft_workspace_runtime::empty_library::snapshot(
        !cfg!(target_arch = "wasm32"),
        Some(empty_hint(&app.ui.settings.keymap, mac)),
        crate::workspace::in_workspace(ui.ctx()),
    );
    if let Some(Intent::Run(action)) = lightcraft_workspace_ui::empty_library::show(ui, rect, &snapshot, &HostText)
        && let Err(e) = app.run(action.command(), json!({}))
    {
        app.toast_error(ui.ctx(), e);
    }
}
