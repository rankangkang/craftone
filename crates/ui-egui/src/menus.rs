//! UI-level commands (views, panels, zoom, tools, dialogs) and the menu model shared by the native
//! menu bar, the shortcut handler and the control channel.

use serde::Serialize;
use serde_json::{Value, json};

use crate::LightcraftApp;
use crate::pick::{PickRequest, Picked};
use crate::state::{BeforeAfter, Dialog, RightPanel, ViewMode, Zoom};

#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod archive;
mod files;
fn desktop_picker(app: &LightcraftApp) -> bool {
    cfg!(not(target_arch = "wasm32")) && (app.services.picker.is_some() || app.services.pick_folder.is_some())
}

fn desktop_library(app: &LightcraftApp) -> bool {
    desktop_picker(app) && app.runtime().session().library.as_ref().is_some_and(|l| l.on_disk)
}

mod run;
mod ui_commands;

pub(crate) use files::partial_reveal_text;
pub use files::{confirm_delete, delete_in_album, reveal_label, reveal_path, show_in_folders_enabled};
pub(crate) use run::{export_previous_present, find_missing_done, find_missing_for_control, run_ui_typed};
pub use run::{parse_rgb, run_ui_command};
pub use ui_commands::{LANGUAGE_COMMANDS, UI_COMMANDS, language_from_command, ui_commands};

pub mod menubar;

/// Both menus serialize the same keys the command accepts.
pub(crate) const SORT_OPTIONS: &[(&str, lightcraft_catalog::SortKey)] = {
    use lightcraft_catalog::SortKey;
    &[
        ("Capture Date", SortKey::CaptureDate),
        ("Import Date", SortKey::ImportDate),
        ("Modified Date", SortKey::EditDate),
        ("File Name", SortKey::FileName),
        ("Rating", SortKey::Rating),
        ("Flag", SortKey::Flag),
        ("Color Label", SortKey::ColorLabel),
        ("File Extension", SortKey::Extension),
        ("Original File Modified", SortKey::FileModified),
        ("Aspect Ratio", SortKey::AspectRatio),
        ("File Size", SortKey::FileSize),
        ("Random", SortKey::Random),
    ]
};

/// (id, label, shortcut, menu path)
pub type UiCommand = (&'static str, &'static str, Option<&'static str>, &'static str);

/// Views whose bottom bar has the thumbnail-size slider and that draw tiles of that size.
fn thumb_size_view(app: &LightcraftApp) -> bool {
    matches!(app.ui.view, ViewMode::PhotoGrid | ViewMode::SquareGrid | ViewMode::People)
}

pub fn ui_enabled(app: &LightcraftApp, id: &str) -> bool {
    match id {
        "workspace.topBar" | "workspace.bottomBar" => app.ui.presentation().workspace_controls,
        "workspace.syncSelection" => app.runtime().session().selection.ids.len() > 1,
        "workspace.filmstrip" => crate::workspace::mode(&app.ui) == Some(crate::workspace::Mode::Develop),
        "workspace.develop" | "workspace.editActive" | "workspace.loupe" => app.runtime().active_photo_id().is_some(),
        "library.selectOnlyActive" => app.runtime().active_photo_id().is_some(),
        "view.thumbSizeUp" | "view.thumbSizeDown" => thumb_size_view(app),
        "dialog.contactSheet" | "app.contactSheet" | "dialog.print" | "app.print" => {
            !cfg!(target_arch = "wasm32") && app.runtime().active_photo_id().is_some() && app.export.is_none()
        }
        "dialog.slideshowExport" | "app.slideshowExport" => {
            !cfg!(target_arch = "wasm32") && !app.runtime().session().slideshow_export.as_ref().is_some_and(|r| r.running())
        }
        "photo.showInMap" | "photo.convertNegative" => app.runtime().active_photo_id().is_some(),
        "map.copyCoordinates" => app
            .runtime()
            .active_photo_id()
            .and_then(|id| app.runtime().session().catalog.photo(id))
            .is_some_and(|ph| lightcraft_catalog::rules::valid_gps(ph.meta.gps).is_some()),
        // the selection, or the active photo when nothing is selected (what the command falls back to)
        "map.pasteCoordinates" => {
            app.ui.map.copied_gps.is_some() && (!app.runtime().session().selection.ids.is_empty() || app.runtime().active_photo_id().is_some())
        }
        "panel.map" | "map.navigator" | "map.filterBar" | "map.legend" | "map.lock" => true,
        s if s.starts_with("panel.") || s.starts_with("tool.") || s.starts_with("section.") => {
            app.runtime().active_photo_id().is_some() || s == "panel.close"
        }
        "dialog.exportHistory" => {
            app.runtime().session().library.as_ref().is_some_and(|l| l.on_disk)
                && app.export.is_none()
                && !app.runtime().session().activity.any_of(&["multiExport"])
        }
        "dialog.exportVariants" => {
            app.runtime().active_photo_id().is_some() && app.export.is_none() && !app.runtime().session().activity.any_of(&["multiExport"])
        }
        "app.export" | "dialog.export" | "dialog.createPreset" | "dialog.rename" | "dialog.captureTime" | "dialog.copySettings" => {
            app.runtime().active_photo_id().is_some()
        }
        "photo.tagFromTracklog" => app.runtime().active_photo_id().is_some() && app.services.pick_tracklog.is_some(),
        "photo.editInPhotoCraft" | "photo.editInExternal" => app.runtime().active_photo_id().is_some() && app.services.open_with.is_some(),
        "app.exportPrevious" => app.runtime().active_photo_id().is_some() && app.runtime().session().last_export.is_some(),
        "dialog.pasteSettings" => app.runtime().active_photo_id().is_some() && app.runtime().session().clipboard.is_some(),
        "photo.openOriginalInExternal" => {
            // only a file type LightCraft reads can be handed over (#2135); the extension alone
            // decides, so no disk or share is touched while a menu is drawn
            app.services.open_with.is_some()
                && app.runtime().active_photo_id().and_then(|id| app.runtime().session().catalog.photo(id)).is_some_and(|p| match &p.source {
                    lightcraft_engine::catalog::Source::File { path } => lightcraft_engine::open_path::is_media(std::path::Path::new(path)),
                    _ => false,
                })
        }
        "app.showInFinder" => {
            (app.services.reveal.is_some() || app.services.reveal_many.is_some())
                && app.caches.menu_selection.facts(app.runtime().session(), app.selection_seen.1).file
        }
        "app.showInFolders" => show_in_folders_enabled(app, None),
        "app.openSamModelFolder" => app.runtime().session().segmenter.dir.is_some() && app.services.open_with.is_some(),
        "file.exportPresets" => app.runtime().session().presets.iter().any(|p| !p.builtin),
        "file.exportMaskEffects" => !app.runtime().session().mask_effects.is_empty(),
        "dialog.saveMaskEffect" => app.runtime().active_photo_id().is_some() && app.runtime().session().active_mask.is_some(),
        "view.maskEffects" => app.mask_preview_photo().is_some(),
        "file.exportCurvePresets" => !app.runtime().session().curve_presets.is_empty(),
        "view.compare" => app.runtime().session().catalog.len() > 1,
        "dialog.removeRejected" => app.runtime().session().source != lightcraft_engine::LibrarySource::RecentlyDeleted,
        "view.compareStack" => app.runtime().active_photo_id().is_some_and(|id| app.runtime().session().catalog.stack_of(id).is_some()),
        "compare.previousStack" => crate::panels::compare::tour(app).is_some_and(|t| t.group.previous),
        "compare.nextStack" => crate::panels::compare::tour(app).is_some_and(|t| t.group.next),
        "compare.finishStack" => crate::panels::compare::tour(app).is_some(),
        "dialog.cameraCheck" => {
            !lightcraft_workspace_runtime::menu::targets(app.runtime().session()).is_empty()
                && app.ui.camera_report.is_none()
                && !app.runtime().session().activity.any_of(&["cameraCheck"])
        }
        "view.fullScreenPreview" | "view.infoOverlay" | "view.navigator" => app.runtime().active_photo_id().is_some() || app.ui.fullscreen,
        "app.openLibrary" | "app.newLibrary" => app.services.pick_folder.is_some() && crate::panels::settings::can_switch_library(app).is_ok(),
        "file.addFolder" => app.services.pick_folder.is_some() && !crate::lightroom_import::is_running(app),
        "file.archiveLibrary" => desktop_library(app) && !app.runtime().session().activity.any_of(&["archive"]),
        "file.backupLibrary" => {
            app.services.backup_library.is_some() || (desktop_library(app) && !app.runtime().session().activity.any_of(&["archive"]))
        }
        // a host with no catalog dialog has it off, as its empty library leaves the button out; the
        // browser build can't read a catalog at all, whatever picker its host offers (#3655)
        "file.importLightroom" => !cfg!(target_arch = "wasm32") && (app.services.pick_lightroom_catalog.is_some() || app.services.picker.is_some()),
        "app.openLogFolder" => app.services.reveal.is_some() && app.services.log_file.is_some(),
        "file.restoreLibrary" => {
            app.services.restore_library.is_some() || (desktop_picker(app) && !app.runtime().session().activity.any_of(&["archive"]))
        }
        "app.clearRecentLibraries" => !app.ui.settings.recent_libraries.is_empty(),
        "compare.swap" | "compare.makeSelect" | "compare.set" | "compare.topBottom" => app.ui.view == ViewMode::Compare,
        "slideshow.togglePause" | "slideshow.next" | "slideshow.previous" | "slideshow.end" => app.ui.slideshow.is_some(),
        s if s.starts_with("dialog.merge") || (s.starts_with("merge.") && s.ends_with("Last")) => {
            app.runtime().session().selection.ids.len() >= 2 && app.merge.final_task.is_none()
        }
        _ => true,
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct MenuEntry {
    pub id: String,
    pub label: String,
    pub menu: Vec<String>,
    pub shortcut: Option<String>,
    pub enabled: bool,
}

/// The flattened menu model (UI commands + engine commands with menu paths).
pub fn menu_entries(app: &LightcraftApp) -> Vec<MenuEntry> {
    let mut v: Vec<MenuEntry> = ui_commands()
        .filter(|c| !c.3.is_empty())
        .map(|(id, label, sc, m)| MenuEntry {
            id: id.to_string(),
            label: label.to_string(),
            menu: m.split('>').map(str::to_string).collect(),
            shortcut: crate::shortcuts::binding(&app.ui.settings.keymap, id, *sc).map(str::to_string),
            enabled: ui_enabled(app, id),
        })
        .collect();
    for c in lightcraft_engine::command_specs() {
        if !c.menu.is_empty() {
            v.push(MenuEntry {
                id: c.id.into(),
                label: c.label.into(),
                menu: c.menu.iter().map(|s| s.to_string()).collect(),
                shortcut: crate::shortcuts::shortcut_of(&app.ui.settings.keymap, c.id).map(str::to_string),
                enabled: app.caches.menu_selection.enabled(app.runtime().session(), app.selection_seen.1, c),
            });
        }
    }
    v
}
