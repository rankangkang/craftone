//! Host adapter for the independent Import Review body: renderer previews, asynchronous source
//! inspection, localized form labels, folder pickers and recipe saving stay host-owned.

use std::collections::HashSet;
use std::sync::Arc;

use craft::ui::contract::Entry;
use egui::TextureId;
use lightcraft_engine::import::ImportCandidate;
use lightcraft_workspace_api::dialogs::import as api;
use lightcraft_workspace_api::files::{AlbumEntry, SaveImportRecipe};
use lightcraft_workspace_runtime::dialogs::import as runtime;
use lightcraft_workspace_runtime::intake;
use lightcraft_workspace_ui::dialogs::import::{self as view, Host, Info};
use serde_json::json;

use crate::dialogs::text::HostText;
use crate::render::Slot;

use super::controls::measuring;
use super::{ImportDialog, LightcraftApp};

#[cfg(test)]
pub(super) use lightcraft_workspace_runtime::intake::{RECIPE_CONTROLS, recipe_items};

#[cfg(test)]
pub(super) fn note_recipe_value(recipe: &mut std::collections::BTreeMap<String, f64>, spec: &lightcraft_develop::controls::ControlSpec, value: f64) {
    lightcraft_workspace_ui::import::note_recipe_value(recipe, spec.id, spec.default, value)
}

/// A cell's tooltip from the pure model.
#[cfg(test)]
pub(super) fn candidate_tip(c: &ImportCandidate) -> String {
    let candidate = runtime::candidate(c);
    api::candidate_tip(&candidate)
}

/// Skipped candidates: (already in the library, identical copies within the source, in Recently
/// Deleted).
#[cfg(test)]
pub(super) fn dup_counts(d: &ImportDialog) -> (usize, usize, usize) {
    let snap = d.snapshot();
    api::dup_counts(snap.iter().copied(), &d.trashed, d.copy)
}

/// The one line that says what the scan left out, for the review's header.
pub(crate) fn scan_note(d: &ImportDialog) -> Option<String> {
    let note = api::scan_note(d.scan_limited, d.unreadable, d.unsupported)?;
    Some(view::scan_note_text(&note, &HostText))
}

/// The import source in a few words: a folder's name, a file's name, or "N files and folders".
pub fn source_summary(sources: &[String]) -> String {
    let summary = intake::inspect_sources(sources);
    view::source_summary_text(&summary, &HostText)
}

/// Where the first selected photo would be copied to (destination, folders, name), for the
/// dialog's example line; `None` without a photo or with an unusable folder template.
pub fn example_destination(app: &LightcraftApp, d: &ImportDialog) -> Option<String> {
    let snap = d.snapshot();
    let selection = d.selection();
    let selected = selection.first_selected(&snap);
    runtime::example_destination(app.runtime().session(), selected, &d.destination, &d.organize, &d.folder_template, &d.rename)
}

/// Where the backup of that photo would go: the same folders and name, in the backup folder.
fn example_backup(app: &LightcraftApp, d: &ImportDialog) -> Option<String> {
    let snap = d.snapshot();
    let selection = d.selection();
    let selected = selection.first_selected(&snap);
    runtime::example_backup(app.runtime().session(), selected, &d.backup, &d.organize, &d.folder_template, &d.rename)
}

/// The import review's preset choices: None (""), then the presets under their group headings.
/// Kept until the presets or the language change, since a library can hold thousands of presets.
fn preset_entries(app: &mut LightcraftApp, ui: &egui::Ui, measuring_now: bool) -> Arc<Vec<Entry<String>>> {
    type Cached = (u64, u64, crate::i18n::Locale, Arc<Vec<Entry<String>>>);
    let presets = app.import_presets();
    let (generation, library) = (presets.generation, presets.library);
    let language = crate::i18n::language();
    let cache = egui::Id::unique("import-preset-entries");
    if let Some((_, _, _, entries)) =
        ui.data(|data| data.get_temp::<Cached>(cache)).filter(|(lib, old, locale, _)| *lib == library && *old == generation && *locale == language)
    {
        return entries;
    }
    let mut entries = vec![Entry::new(String::new(), crate::i18n::tr("None").to_owned())];
    let mut group = None;
    for preset in &presets.entries {
        if group != Some(preset.group.as_str()) {
            group = Some(preset.group.as_str());
            entries.push(Entry::heading(crate::i18n::builtin_label(&preset.group, preset.builtin).to_owned()));
        }
        entries.push(Entry::new(preset.id.clone(), crate::i18n::builtin_label(&preset.name, preset.builtin).to_owned()));
    }
    let entries = Arc::new(entries);
    if !measuring_now {
        ui.data_mut(|data| data.insert_temp(cache, (library, generation, language, Arc::clone(&entries))));
    }
    entries
}

fn album_entries(app: &LightcraftApp, ui: &egui::Ui, measuring_now: bool) -> Arc<Vec<AlbumEntry>> {
    let key = egui::Id::unique("import-album-choices");
    let mut cache = ui.data(|data| data.get_temp::<intake::AlbumChoices>(key)).unwrap_or_default();
    let albums = runtime::albums(app.runtime().session(), &mut cache);
    if !measuring_now {
        ui.data_mut(|data| data.insert_temp(key, cache));
    }
    albums
}

struct PreviewHost<'a, 'b> {
    app: &'a mut LightcraftApp,
    candidates: &'b [ImportCandidate],
}

impl Host for PreviewHost<'_, '_> {
    fn thumbnail(&mut self, index: usize, edge: usize) -> Option<(TextureId, [usize; 2])> {
        let candidate = self.candidates.get(index)?;
        let slot = u32::try_from(index).ok()?;
        let (runtime, renderer) = self.app.split_runtime_renderer();
        renderer.import_preview(runtime.session_mut(), candidate, slot, edge);
        self.app.renderer.textures.get(&Slot::Import(slot)).map(|tex| (tex.id(), tex.size))
    }

    fn retain_thumbnails(&mut self, visible: &HashSet<u32>) {
        self.app.renderer.retain_imports(visible);
    }
}

fn pick_folder(app: &mut LightcraftApp, target: &mut String, library: u64) {
    if app.current_library_id() != library {
        return;
    }
    if let Some(path) = app.services.pick_folder.as_mut().and_then(|pick| pick())
        && app.current_library_id() == library
    {
        *target = path;
    }
}

/// The dialog body: options, then the candidate grid.
pub fn body(app: &mut LightcraftApp, ui: &mut egui::Ui, d: &mut ImportDialog) {
    let measuring_now = measuring(ui);
    let library = app.current_library_id();
    let live_library = runtime::in_library(app.runtime().session(), d.library);
    let joined = d.sources.join("\n");
    let source_summary = if !measuring_now && live_library && !d.sources.is_empty() {
        crate::panels::left::fs_cached(ui, "import-source", &joined, f64::INFINITY, |s| {
            intake::inspect_sources(&s.split('\n').map(str::to_string).collect::<Vec<_>>())
        })
    } else {
        None
    };
    let presets = preset_entries(app, ui, measuring_now);
    let albums = album_entries(app, ui, measuring_now);
    let metadata = runtime::metadata_presets(app.runtime().session());
    let folder_error = intake::folder_error(&d.folder_template);
    let unknown_folder = intake::unknown_tokens(&d.folder_template);
    let unknown_rename = intake::unknown_tokens(&d.rename);
    let destination = d.copy.then(|| example_destination(app, d)).flatten();
    let backup = destination.as_ref().and_then(|_| example_backup(app, d));
    let field_edges = crate::text_field::options(ui.ctx()).edges;
    let can_copy = app.runtime().session().library.as_ref().is_some_and(|l| l.on_disk) || app.services.pick_folder.is_some();
    let pick_folder_available = app.services.pick_folder.is_some();
    let workspace = app.ui.workflow.is_some();
    let thumb_size = app.ui.import_thumb_size;
    let labels = if measuring_now { super::tags::labels_now() } else { super::tags::labels(ui.ctx()) };
    let text = HostText;

    let (selection, draft, intents) = {
        let snap = d.snapshot();
        let mut review = api::Review {
            candidates: &snap,
            selection: d.selection(),
            draft: d.draft(),
            scan_limited: d.scan_limited,
            unreadable: d.unreadable,
            unsupported: d.unsupported,
        };
        let info = Info {
            workspace,
            thumb_size,
            live_library,
            source_summary: source_summary.as_ref(),
            sources_len: d.sources.len(),
            source_joined: &joined,
            can_copy,
            pick_folder: pick_folder_available,
            field_edges,
            albums: albums.as_slice(),
            presets: presets.as_slice(),
            metadata: &metadata,
            recipe: runtime::recipe_options(),
            folder_error: folder_error.as_deref(),
            unknown_folder: &unknown_folder,
            unknown_rename: &unknown_rename,
            destination_example: destination.as_deref(),
            backup_example: backup.as_deref(),
            help: runtime::template_help(),
        };
        let mut host = PreviewHost { app: &mut *app, candidates: &d.candidates };
        let intents = view::body(ui, &mut review, &info, &labels, &text, &mut host);
        (review.selection, review.draft, intents)
    };
    if !measuring_now {
        d.commit_selection(selection);
        d.commit_draft(&draft);
    }
    if measuring_now {
        return;
    }
    for intent in intents {
        match intent {
            api::Intent::SetThumbSize(size) => {
                let _ = app.run("view.importThumbSize", json!({"size": size}));
            }
            api::Intent::PickDestination => pick_folder(app, &mut d.destination, library),
            api::Intent::PickBackup => pick_folder(app, &mut d.backup, library),
            api::Intent::SaveRecipe => {
                if app.current_library_id() != library {
                    break;
                }
                let command = intake::recipe_command(app.runtime().session(), SaveImportRecipe { library, name: &d.recipe_name, recipe: &d.recipe });
                match command.and_then(|(id, params)| app.run(id, params)) {
                    Ok(_) => app.toast(ui.ctx(), crate::i18n::tr("Saved as a preset")),
                    Err(e) => app.toast_error(ui.ctx(), e),
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "recipe_controls_flow_tests.rs"]
mod recipe_controls_flow_tests;
