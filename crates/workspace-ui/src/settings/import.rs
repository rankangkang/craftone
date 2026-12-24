//! Settings › Import: raw defaults, metadata, XMP sidecars and auto import.
//!
//! Folder pickers, preset persistence and filesystem watchers stay with the host. The view only
//! draws snapshots and returns typed import actions.

use std::sync::Arc;

use craft::ui::contract::{Bind, Entry, Props as _, Show as _};
use craft::ui::pickers::Select;
use egui::{RichText, Sense, Ui, vec2};
use lightcraft_workspace_api::settings::{ImportAction, ImportSettings, RegionFrame, XmpNaming};

use crate::form::picker;
use crate::labels::Labels;
use crate::text_field::TextField;
use crate::theme::Tokens;

use super::PageChrome;
use super::controls::{self, button, button_width, check, choices, field, heading, hint, path_label, row};

pub const KEYS: &[&str] = &[
    "Raw defaults",
    "Settings new raw photos start from. Changing them doesn't touch photos already in the library.",
    "Raw photos",
    "Raw default",
    "Craftone Default",
    "Use camera-specific defaults",
    "No raw photos yet: cameras appear here once their photos are in the library.",
    "Camera",
    "Same as raw default",
    "Other images (JPEG, PNG, TIFF, HEIC…)",
    "Non-raw photos",
    "Other preset",
    "None",
    "Metadata",
    "Added to photos you import that don't already have it.",
    "Copyright",
    "© 2026 Your Name",
    "Creator",
    "Your Name",
    "Metadata preset",
    "XMP sidecars",
    "Automatically write changes into XMP sidecars",
    "Sidecar names",
    "IMG_1.xmp",
    "IMG_1.CR3.xmp",
    "Face regions in files are drawn on",
    "Detect from the region size",
    "The photo as stored, before it is turned",
    "Applies to photos imported or read from file afterwards. To fix photos already in the library that have an XMP sidecar, or are raw or JPEG files, select them and use Read Metadata from File.",
    "Dropped Files",
    "Import dropped files without review",
    "Cameras and Cards",
    "Show the import review when a camera or card is connected",
    "Auto Import",
    "Photos that arrive in this folder (tethering, a scanner, a sync app) are added as soon as they're complete.",
    "Watched folder",
    "Off",
    "Choose…",
    "Turn Off",
    "Copy into the library (else use the files where they are)",
    "Album",
    "Can't read this folder: {}",
    "{pid} (missing)",
    "In-memory session: these settings last until Craftone quits.",
];

const RAW_DEFAULT: &str = "\u{1}raw";

fn builtin_label<'a>(labels: &'a Labels, label: &'a str, builtin: bool) -> &'a str {
    if builtin { labels.text(label) } else { label }
}

fn preset_select(
    ui: &mut Ui,
    labels: &Labels,
    state: &ImportSettings,
    id: &str,
    label: &str,
    current: Option<&str>,
    none_label: &str,
) -> Option<Option<String>> {
    let text = current.map_or_else(
        || labels.text(none_label).to_owned(),
        |pid| {
            state
                .presets
                .iter()
                .find(|preset| preset.id == pid)
                .map(|preset| builtin_label(labels, &preset.name, preset.builtin).to_owned())
                .unwrap_or_else(|| labels.format("{pid} (missing)", &[("pid", pid.to_owned())]))
        },
    );
    let (rect, _) = ui.allocate_exact_size(vec2(240.0, 24.0), Sense::hover());
    if !controls::live(ui) {
        return None;
    }
    type Cached = (u64, String, Arc<Vec<Entry<Option<String>>>>);
    let none = labels.text(none_label).to_owned();
    let cache = ui.scope_id().with(("settings-preset-entries", id));
    let entries = ui
        .data(|data| data.get_temp::<Cached>(cache))
        .filter(|(key, caption, _)| *key == state.preset_cache_key && *caption == none)
        .map(|(_, _, entries)| entries)
        .unwrap_or_else(|| {
            let mut entries = vec![Entry::new(None, none.clone())];
            let mut group = None;
            for preset in &state.presets {
                if group != Some(preset.group.as_str()) {
                    group = Some(preset.group.as_str());
                    entries.push(Entry::heading(builtin_label(labels, &preset.group, preset.builtin).to_owned()));
                }
                entries.push(Entry::new(Some(preset.id.clone()), builtin_label(labels, &preset.name, preset.builtin).to_owned()));
            }
            let entries = Arc::new(entries);
            ui.data_mut(|data| data.insert_temp(cache, (state.preset_cache_key, none, Arc::clone(&entries))));
            entries
        });
    let shown = Select::new(labels.text(label).to_owned(), Bind::given(current.map(str::to_owned)), entries.as_slice())
        .id_salt(("settings-preset", id))
        .placeholder(text)
        .show_at(ui, rect);
    crate::registry::register_response(format!("combo:{id}"), rect, &shown.response);
    if ui.is_enabled() { shown.events.committed().cloned().filter(|next| next.as_deref() != current) } else { None }
}

fn camera_entries(ui: &Ui, labels: &Labels, state: &ImportSettings, raw_default: &str) -> Arc<Vec<Entry<Option<String>>>> {
    type Cached = (u64, String, Arc<Vec<Entry<Option<String>>>>);
    let cache = ui.scope_id().with(("settings-camera-entries", raw_default));
    let real = controls::live(ui);
    if real
        && let Some((_, _, entries)) =
            ui.data(|data| data.get_temp::<Cached>(cache)).filter(|(key, raw, _)| *key == state.preset_cache_key && raw == raw_default)
    {
        return entries;
    }
    let mut entries = vec![
        Entry::new(Some(raw_default.to_owned()), labels.text("Same as raw default").to_owned()),
        Entry::new(None, labels.text("Craftone Default").to_owned()),
    ];
    let mut group = None;
    for preset in &state.presets {
        if group != Some(preset.group.as_str()) {
            group = Some(preset.group.as_str());
            entries.push(Entry::heading(builtin_label(labels, &preset.group, preset.builtin).to_owned()));
        }
        entries.push(Entry::new(Some(preset.id.clone()), builtin_label(labels, &preset.name, preset.builtin).to_owned()));
    }
    let entries = Arc::new(entries);
    if real {
        ui.data_mut(|data| data.insert_temp(cache, (state.preset_cache_key, raw_default.to_owned(), Arc::clone(&entries))));
    }
    entries
}

struct DraftField<'a> {
    widget: &'a str,
    draft_key: egui::Id,
    value: &'a str,
    hint_text: &'a str,
    width: f32,
}

fn draft_field(ui: &mut Ui, labels: &Labels, chrome: PageChrome, spec: DraftField<'_>) -> Option<String> {
    let DraftField { widget, draft_key, value, hint_text, width } = spec;
    let mut text = ui.data(|data| data.get_temp::<String>(draft_key)).unwrap_or_else(|| value.to_owned());
    let shown = field(ui, TextField::singleline(widget, &mut text).hint(labels.text(hint_text)).width(width), controls::opts(ui, labels, chrome));
    if !controls::live(ui) || !ui.is_enabled() {
        return None;
    }
    if shown.cancelled() {
        ui.data_mut(|data| data.remove::<String>(draft_key));
        return None;
    }
    if shown.ending.is_some() {
        ui.data_mut(|data| data.remove::<String>(draft_key));
        return Some(text);
    }
    if shown.editing {
        ui.data_mut(|data| data.insert_temp(draft_key, text));
    } else {
        ui.data_mut(|data| data.remove::<String>(draft_key));
    }
    None
}

/// Draw the Import tab and return its typed actions.
pub fn show(ui: &mut Ui, t: &Tokens, labels: &Labels, chrome: PageChrome, state: &mut ImportSettings) -> Vec<ImportAction> {
    let mut actions = Vec::new();

    heading(ui, t, "Raw defaults", labels.text("Raw defaults"));
    hint(ui, t, labels.text("Settings new raw photos start from. Changing them doesn't touch photos already in the library."));
    row(ui, t, labels.text("Raw photos"), |ui| {
        if let Some(next) = preset_select(ui, labels, state, "settingsRawPreset", "Raw default", state.raw_preset.as_deref(), "Craftone Default") {
            state.raw_preset.clone_from(&next);
            actions.push(ImportAction::SetRawPreset(next));
        }
    });
    let mut per = state.per_camera;
    row(ui, t, "", |ui| {
        if check(ui, "settings.perCamera", &mut per, labels.text("Use camera-specific defaults")) {
            state.per_camera = per;
            actions.push(ImportAction::SetPerCamera(per));
        }
    });
    if per {
        if state.cameras.is_empty() {
            hint(ui, t, labels.text("No raw photos yet: cameras appear here once their photos are in the library."));
        }
        egui::ScrollArea::vertical().max_height(150.0).id_salt("settingsCameras").show(ui, |ui| {
            let cameras = state.cameras.clone();
            let defaults = state.camera_defaults.clone();
            for (i, cam) in cameras.iter().enumerate() {
                let entry = defaults.iter().find(|candidate| candidate.camera.eq_ignore_ascii_case(cam));
                row(ui, t, cam, |ui| {
                    let current = match entry {
                        None => Some(RAW_DEFAULT.to_owned()),
                        Some(entry) => entry.preset.clone(),
                    };
                    let missing = current
                        .as_deref()
                        .filter(|pid| *pid != RAW_DEFAULT && !state.presets.iter().any(|preset| preset.id == *pid))
                        .map(str::to_owned);
                    let entries = camera_entries(ui, labels, state, RAW_DEFAULT);
                    let id = format!("settingsCamera-{i}");
                    let picked = picker(ui, &format!("combo:{id}"), labels.text("Camera"), current.clone(), entries.as_slice(), missing, Some(240.0));
                    if let Some(next) = picked {
                        let action = match next.as_deref() {
                            Some(RAW_DEFAULT) => {
                                state.camera_defaults.retain(|candidate| !candidate.camera.eq_ignore_ascii_case(cam));
                                ImportAction::SetCamera { camera: cam.clone(), preset: None, remove: true }
                            }
                            None => {
                                state.camera_defaults.retain(|candidate| !candidate.camera.eq_ignore_ascii_case(cam));
                                state.camera_defaults.push(lightcraft_workspace_api::settings::CameraDefault { camera: cam.clone(), preset: None });
                                ImportAction::SetCamera { camera: cam.clone(), preset: None, remove: false }
                            }
                            Some(pid) => {
                                state.camera_defaults.retain(|candidate| !candidate.camera.eq_ignore_ascii_case(cam));
                                state
                                    .camera_defaults
                                    .push(lightcraft_workspace_api::settings::CameraDefault { camera: cam.clone(), preset: Some(pid.to_owned()) });
                                ImportAction::SetCamera { camera: cam.clone(), preset: Some(pid.to_owned()), remove: false }
                            }
                        };
                        actions.push(action);
                    }
                });
            }
        });
    }

    heading(ui, t, "Other images (JPEG, PNG, TIFF, HEIC…)", labels.text("Other images (JPEG, PNG, TIFF, HEIC…)"));
    row(ui, t, labels.text("Non-raw photos"), |ui| {
        if let Some(next) = preset_select(ui, labels, state, "settingsOtherPreset", "Other preset", state.other_preset.as_deref(), "None") {
            state.other_preset.clone_from(&next);
            actions.push(ImportAction::SetOtherPreset(next));
        }
    });

    heading(ui, t, "Metadata", labels.text("Metadata"));
    hint(ui, t, labels.text("Added to photos you import that don't already have it."));
    for (key, label, hint_text, value) in
        [("copyright", "Copyright", "© 2026 Your Name", state.copyright.clone()), ("creator", "Creator", "Your Name", state.creator.clone())]
    {
        row(ui, t, labels.text(label), |ui| {
            let widget = format!("field:settings.{key}");
            let draft_key = egui::Id::unique(("settingsMeta", key));
            if let Some(draft) = draft_field(ui, labels, chrome, DraftField { widget: &widget, draft_key, value: &value, hint_text, width: 240.0 })
                && draft.trim() != value
            {
                let trimmed = draft.trim().to_owned();
                match key {
                    "copyright" => {
                        state.copyright.clone_from(&trimmed);
                        actions.push(ImportAction::SetCopyright(trimmed));
                    }
                    _ => {
                        state.creator.clone_from(&trimmed);
                        actions.push(ImportAction::SetCreator(trimmed));
                    }
                }
            }
        });
    }
    if !state.metadata_presets.is_empty() {
        row(ui, t, labels.text("Metadata preset"), |ui| {
            let cur = state.metadata_preset.clone().unwrap_or_default();
            let mut entries = vec![Entry::new(String::new(), labels.text("None").to_owned())];
            entries.extend(state.metadata_presets.iter().map(|name| Entry::new(name.clone(), name.clone())));
            if let Some(pick) = picker(ui, "combo:settingsMetaPreset", labels.text("Metadata preset"), cur.clone(), &entries, Some(cur), Some(240.0))
            {
                state.metadata_preset = (!pick.is_empty()).then_some(pick.clone());
                actions.push(ImportAction::SetMetadataPreset((!pick.is_empty()).then_some(pick)));
            }
        });
    }

    heading(ui, t, "XMP sidecars", labels.text("XMP sidecars"));
    let mut auto_write = state.xmp.auto_write;
    if check(ui, "settings.autoWriteXmp", &mut auto_write, labels.text("Automatically write changes into XMP sidecars")) {
        state.xmp.auto_write = auto_write;
        actions.push(ImportAction::SetAutoWriteXmp(auto_write));
    }
    row(ui, t, labels.text("Sidecar names"), |ui| {
        let options = [(XmpNaming::Stem, labels.text("IMG_1.xmp")), (XmpNaming::Full, labels.text("IMG_1.CR3.xmp"))];
        let mut naming = state.xmp.naming;
        if choices(ui, "settingsXmpNaming", &options, &mut naming, chrome.workspace) {
            state.xmp.naming = naming;
            actions.push(ImportAction::SetXmpNaming(naming));
        }
    });
    row(ui, t, labels.text("Face regions in files are drawn on"), |ui| {
        let entries = [
            Entry::new(RegionFrame::Detect, labels.text("Detect from the region size").to_owned()),
            Entry::new(RegionFrame::Stored, labels.text("The photo as stored, before it is turned").to_owned()),
        ];
        if let Some(frame) = picker(
            ui,
            "combo:settingsRegionFrame",
            labels.text("Face regions in files are drawn on"),
            state.xmp.region_frame,
            &entries,
            None,
            Some(300.0),
        ) {
            state.xmp.region_frame = frame;
            actions.push(ImportAction::SetRegionFrame(frame));
        }
    });
    hint(
        ui,
        t,
        labels.text(
            "Applies to photos imported or read from file afterwards. To fix photos already in the library that have an XMP sidecar, or are raw or JPEG files, select them and use Read Metadata from File.",
        ),
    );

    if !cfg!(target_arch = "wasm32") {
        heading(ui, t, "Dropped Files", labels.text("Dropped Files"));
        let mut dropped = state.import_dropped_directly;
        if check(ui, "settings.importDropped", &mut dropped, labels.text("Import dropped files without review")) {
            state.import_dropped_directly = dropped;
            actions.push(ImportAction::SetImportDropped(dropped));
        }
        heading(ui, t, "Cameras and Cards", labels.text("Cameras and Cards"));
        let mut on_card = state.show_on_card;
        if check(ui, "settings.importOnCard", &mut on_card, labels.text("Show the import review when a camera or card is connected")) {
            state.show_on_card = on_card;
            actions.push(ImportAction::SetShowOnCard(on_card));
        }
        heading(ui, t, "Auto Import", labels.text("Auto Import"));
        hint(ui, t, labels.text("Photos that arrive in this folder (tethering, a scanner, a sync app) are added as soon as they're complete."));
        row(ui, t, labels.text("Watched folder"), |ui| {
            match &state.auto_folder {
                Some(folder) => path_label(
                    ui,
                    "settingsAutoFolder",
                    folder,
                    egui::TextStyle::Body.resolve(ui.style()),
                    t.text,
                    button_width(ui, labels.text("Choose…")) + button_width(ui, labels.text("Turn Off")),
                ),
                None => {
                    ui.label(RichText::new(labels.text("Off")).color(t.text));
                }
            }
            if button(ui, "settingsAutoFolder", labels.text("Choose…"), state.can_pick_folder) {
                actions.push(ImportAction::ChooseAutoImportFolder);
            }
            if state.auto_folder.is_some() && button(ui, "settingsAutoOff", labels.text("Turn Off"), true) {
                state.auto_folder = None;
                state.auto_import_error = None;
                actions.push(ImportAction::TurnOffAutoImport);
            }
        });
        if let Some(error) = &state.auto_import_error {
            row(ui, t, "", |ui| {
                let line = labels.format("Can't read this folder: {}", &[("", error.reason.clone())]);
                ui.label(RichText::new(line).size(11.0).color(t.caution));
            });
        }
        if state.auto_folder.is_some() {
            row(ui, t, "", |ui| {
                let mut copy = state.auto_copy;
                if check(ui, "settingsAutoCopy", &mut copy, labels.text("Copy into the library (else use the files where they are)")) {
                    state.auto_copy = copy;
                    actions.push(ImportAction::SetAutoCopy(copy));
                }
            });
            row(ui, t, labels.text("Album"), |ui| {
                let mem = egui::Id::unique(("auto-album", state.draft_scope));
                let saved = state.auto_album.clone().unwrap_or_default();
                let mut name = ui.data(|data| data.get_temp::<String>(mem)).unwrap_or_else(|| saved.clone());
                let shown = field(
                    ui,
                    TextField::singleline("field:settingsAutoAlbum", &mut name).hint(labels.text("None")).width(180.0),
                    controls::opts(ui, labels, chrome),
                );
                if controls::live(ui) && ui.is_enabled() {
                    if shown.committed() && name.trim() != saved {
                        let trimmed = name.trim().to_owned();
                        state.auto_album = (!trimmed.is_empty()).then_some(trimmed.clone());
                        actions.push(ImportAction::SetAutoAlbum(trimmed));
                    }
                    ui.data_mut(|data| data.insert_temp(mem, name));
                }
            });
        }
    }
    if !state.library_open {
        hint(ui, t, labels.text("In-memory session: these settings last until Craftone quits."));
    }
    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_cover_the_import_sections() {
        for key in ["Raw defaults", "Metadata", "XMP sidecars", "Auto Import"] {
            assert!(KEYS.contains(&key), "{key}");
        }
    }
}
