//! Complete import options inspector. It edits one transferred draft and returns closed intents.
use crate::form::register;
use crate::{
    labels::Labels,
    template::{tag_field_width, tag_help, tag_toggle, unknown_tags_warning},
    theme::Tokens,
};
use controls::{button, choice};
use craft::ui::contract::{Props as _, Show as _};
use egui::{Sense, vec2};
use lightcraft_workspace_api::files::{AlbumEntry, ImportDraft, Number, TemplateHelp};
pub const DEFAULT_FOLDER_TEMPLATE: &str = "{date:%Y}/{date:%Y%m%d}";
pub use lightcraft_workspace_api::files::ImportAction as Action;
pub struct Info<'a> {
    pub source: Option<(&'a str, &'a str)>,
    pub can_copy: bool,
    pub pick_folder: bool,
    pub field_edges: Option<crate::text_field::Edges>,
    pub skip_browsed: bool,
    pub has_deleted: bool,
    pub albums: &'a [AlbumEntry],
    pub presets: &'a [craft::ui::contract::Entry<String>],
    pub metadata: &'a [String],
    pub recipe: &'a [Number<'a>],
    pub folder_error: Option<&'a str>,
    pub unknown_folder: &'a [String],
    pub unknown_rename: &'a [String],
    pub destination_example: Option<&'a str>,
    pub backup_example: Option<&'a str>,
    pub help: &'a TemplateHelp,
}
pub fn note_recipe_value(recipe: &mut std::collections::BTreeMap<String, f64>, id: &str, default: f64, value: f64) {
    if (value - default).abs() < 1e-9 {
        recipe.remove(id);
    } else {
        recipe.insert(id.to_owned(), value);
    }
}
pub fn show(ui: &mut egui::Ui, d: &mut ImportDraft, info: &Info<'_>, labels: &Labels) -> Vec<Action> {
    let mut actions = Vec::new();
    let t = Tokens::get(ui.ctx());
    // options
    if let Some((summary, joined)) = info.source {
        field(ui, labels, "Source", |ui| {
            let r = ui.label(egui::RichText::new(summary).color(t.text_label)).on_hover_text(joined);
            register(ui, "label:importSource", r.rect);
        });
        ui.label(egui::RichText::new(labels.text("Importing scans the source for photos; it doesn't add the folder to Local (use Local → Browse Folder… to work in a folder without importing).")).color(t.text_dim).small());
    }
    field(ui, labels, "Transfer", |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if choice(ui, labels, "importAdd", labels.text("Add in place"), !d.copy)
            .on_hover_text(labels.text("Reference the files where they are"))
            .clicked()
        {
            d.set_transfer(false, false);
        }
        let can_copy = info.can_copy;
        let r = ui.add_enabled_ui(can_copy, |ui| choice(ui, labels, "importCopy", labels.text("Copy"), d.copy && !d.move_files)).inner;
        if r.on_hover_text(labels.text("Copy the files (into the library's Originals/, or a folder you choose)")).clicked() {
            d.set_transfer(true, false);
        }
        let r = ui.add_enabled_ui(can_copy, |ui| choice(ui, labels, "importMove", labels.text("Move"), d.copy && d.move_files)).inner;
        if r.on_hover_text(labels.text("Move the files (into the library's Originals/, or a folder you choose), removing them from the source"))
            .clicked()
        {
            d.set_transfer(true, true);
        }
    });
    let r = ui.label(
        egui::RichText::new(labels.text(match (d.copy, d.move_files) {
            (true, false) => {
                "Copy: the files are copied to the folder below and the library uses the copies; the originals are left as they are."
            }
            (true, true) => {
                "Move: the files are moved to the folder below; each original (and its XMP sidecar) is removed from the source only after its copy is verified. Duplicates and files that fail stay where they are."
            }
            _ => "Add in place: the library references the files where they are; nothing is copied or moved.",
        }))
        .color(if d.copy && d.move_files { t.caution } else { t.text_dim })
        .small(),
    );
    register(ui, "label:importModeHelp", r.rect);
    if d.copy {
        field(ui, labels, if d.move_files { "Move to" } else { "Copy to" }, |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let shown = if d.destination.trim().is_empty() { labels.text("Library Originals").to_string() } else { d.destination.clone() };
            ui.label(egui::RichText::new(shown).color(Tokens::get(ui.ctx()).text_label));
            if info.pick_folder && button(ui, labels, "importDest", labels.text("Choose…"), false).clicked() {
                actions.push(Action::PickDestination);
            }
            if !d.destination.is_empty() && button(ui, labels, "importDestReset", labels.text("Library"), false).clicked() {
                d.destination.clear();
            }
        });
        // an optional second, verified copy of each file, mirroring the destination's folders and names
        field(ui, labels, "Backup to", |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let t = Tokens::get(ui.ctx());
            let none = d.backup.trim().is_empty();
            let shown = if none { labels.text("No backup copy").to_string() } else { d.backup.clone() };
            let r = ui.label(egui::RichText::new(shown).color(if none { t.text_dim } else { t.text_label }));
            register(ui, "label:importBackup", r.rect);
            if info.pick_folder
                && button(ui, labels, "importBackup", labels.text("Choose…"), false)
                    .on_hover_text(
                        labels
                            .text("Also copy each file to this folder (a backup drive or a network share), with the same folders and names as above"),
                    )
                    .clicked()
            {
                actions.push(Action::PickBackup);
            }
            if !none && button(ui, labels, "importBackupClear", labels.text("None"), false).clicked() {
                d.backup.clear();
            }
        });
        field(ui, labels, "Folders", |ui| {
            let opts = [
                ("date", "By day (YYYY/YYYY-MM-DD)"),
                ("month", "By month (YYYY/YYYY-MM)"),
                ("flat", "Into one folder"),
                ("custom", "Custom template…"),
            ];
            let key = if d.organize.is_empty() { "date".to_string() } else { d.organize.clone() };
            if let Some(key) = controls::select(ui, labels, "importOrganize", "Organize into", &key, &opts, true) {
                d.organize = key;
                if d.organize == "custom" && d.folder_template.trim().is_empty() {
                    d.folder_template = DEFAULT_FOLDER_TEMPLATE.into();
                }
            }
        });
        if d.organize == "custom" {
            let folders_id = egui::Id::unique("import-folder-template");
            let tags_open = field(ui, labels, "Template", |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let w = tag_field_width(ui, labels);
                native_template(ui, "field:importFolderTemplate", &mut d.folder_template, folders_id, DEFAULT_FOLDER_TEMPLATE, w, labels);
                native_tags(ui, "importFolders", labels)
            });
            if tags_open {
                native_tag_help(ui, "importFolders", &mut d.folder_template, folders_id, info, labels);
            }
            let t = Tokens::get(ui.ctx());
            match info.folder_error {
                Some(e) => {
                    ui.label(egui::RichText::new(e).color(t.caution));
                }
                None => unknown_tags_warning(ui, info.unknown_folder, labels),
            }
            ui.label(
                egui::RichText::new(
                    labels.text("Each / starts a folder level; tags are filled in per photo (a level with missing metadata is \"unknown\")."),
                )
                .color(t.text_dim)
                .small(),
            );
        }
        if !d.move_files {
            field(ui, labels, "Raw files", |ui| {
                controls::check(ui, labels, "check:importDng", "Copy as DNG", &mut d.dng);
            });
        }
        let rename_id = egui::Id::unique("import-rename");
        let tags_open = field(ui, labels, "Rename", |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let w = tag_field_width(ui, labels);
            native_template(ui, "field:importRename", &mut d.rename, rename_id, labels.text("keep names — or e.g. {date}_{seq:3}"), w, labels);
            native_tags(ui, "importRename", labels)
        });
        if tags_open {
            native_tag_help(ui, "importRename", &mut d.rename, rename_id, info, labels);
        }
        unknown_tags_warning(ui, info.unknown_rename, labels);
        if let Some(example) = info.destination_example {
            let t = Tokens::get(ui.ctx());
            let r = ui.label(egui::RichText::new(labels.format("Example: {example}", &[("example", example.to_owned())])).color(t.text_dim));
            register(ui, "label:importExample", r.rect);
            if let Some(b) = info.backup_example {
                let r = ui.label(egui::RichText::new(labels.format("Backup: {example}", &[("example", b.to_owned())])).color(t.text_dim));
                register(ui, "label:importBackupExample", r.rect);
            }
            ui.label(
                egui::RichText::new(labels.text("Folders and {date} use the capture time; a photo without one uses today's date."))
                    .color(t.text_dim)
                    .small(),
            );
        }
    }
    if info.skip_browsed {
        let t = Tokens::get(ui.ctx());
        ui.label(
            egui::RichText::new(labels.text("Keywords and presets apply to new files only, not to photos already in Local"))
                .color(t.text_dim)
                .small(),
        );
    }
    if info.has_deleted {
        field(ui, labels, "In Recently Deleted", |ui| {
            if let Some(value) = controls::select(
                ui,
                labels,
                "importOnDeleted",
                "Recently deleted files",
                &d.on_deleted,
                &[("restore", "Restore them"), ("fresh", "Import as new"), ("", "Leave them")],
                true,
            ) {
                d.set_on_deleted(&value);
            }
            let t = Tokens::get(ui.ctx());
            ui.label(
                egui::RichText::new(labels.text("Restore keeps their edits; Import as new deletes the old record first.")).color(t.text_dim).small(),
            );
        });
    }
    let albums = info.albums;
    // Catalog changes while the review is open must not leave a hidden, unselectable destination.
    d.album = d.album.filter(|id| albums.iter().any(|a| a.id == *id && !a.folder));
    field(ui, labels, "Album", |ui| {
        ui.vertical(|ui| {
            if controls::measuring(ui) {
                // The retained native picker must not register its real widget or mutate focus.
                ui.allocate_exact_size(vec2(ui.available_width(), ui.spacing().interact_size.y), Sense::hover());
                if d.album.is_none() && !d.new_album.is_empty() {
                    controls::text(ui, labels, "field:importAlbumName", "New album", &mut d.new_album, "", f32::INFINITY);
                }
                return;
            }
            let mut chosen = d.album;
            let mut extra = None;
            let empty = labels.text(if d.new_album.is_empty() { "None" } else { "New album" });
            let response = crate::album_picker::AlbumPicker::new("import-album", &mut chosen, albums)
                .labels(crate::album_picker::Labels {
                    choose: labels.text("Choose an album…"),
                    albums: labels.text("Albums"),
                    search: labels.text("Search albums"),
                    empty: labels.text("No albums yet"),
                    no_match: labels.text("No albums match"),
                    menu: ["Cut", "Copy", "Paste", "Select All"].map(|s| labels.text(s)),
                    edges: info.field_edges,
                })
                .width(ui.available_width())
                .empty_text(empty)
                .show_with_choices(ui, |ui| {
                    // The picker's own choices before its albums: framework rows, the current one selected.
                    for (name, label, new, current) in [
                        ("importAlbum:none", "None", false, d.album.is_none() && d.new_album.is_empty()),
                        ("importAlbum:new", "New album…", true, d.album.is_none() && !d.new_album.is_empty()),
                    ] {
                        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ui.spacing().interact_size.y.max(24.0)), Sense::hover());
                        let row = craft::ui::buttons::Button::new(labels.text(label).to_owned())
                            .id_salt(("import-album-choice", name))
                            .variant(craft::theme::Variant::GHOST)
                            .align(craft::ui::primitives::HAlign::Start)
                            .selected(current)
                            .show_at(ui, rect);
                        crate::registry::register_response(name, rect, &row.response);
                        if row.clicked() {
                            extra = Some(new);
                        }
                    }
                    craft::ui::display::Divider::horizontal().show(ui);
                    extra.is_some()
                });
            if response.changed() {
                d.album = chosen;
                d.new_album.clear();
            }
            if let Some(new) = extra {
                d.album = None;
                if !new {
                    d.new_album.clear();
                } else if d.new_album.is_empty() {
                    d.new_album = labels.text("Imported Photos").into();
                }
            }
            if d.album.is_none() && !d.new_album.is_empty() {
                controls::text(ui, labels, "field:importAlbumName", "New album", &mut d.new_album, "", f32::INFINITY);
            }
        });
    });
    field(ui, labels, "Preset", |ui| {
        // "" is no preset; a preset that has gone shows as None until another is chosen
        let entries = info.presets;
        if let Some(pid) = crate::form::picker(
            ui,
            "combo:importPreset",
            labels.text("Preset"),
            d.preset.clone(),
            entries,
            Some(labels.text("None").to_owned()),
            None,
        ) {
            d.preset = pid;
        }
    });
    if !info.metadata.is_empty() {
        field(ui, labels, "Metadata", |ui| {
            let mut options = vec![("", labels.text("None"))];
            options.extend(info.metadata.iter().map(|m| (m.as_str(), m.as_str())));
            if let Some(value) = controls::select(ui, labels, "importMetadata", "Metadata preset", &d.metadata_preset, &options, false) {
                d.metadata_preset = value;
            }
        });
    }
    field(ui, labels, "Keywords", |ui| {
        controls::text(ui, labels, "field:importKeywords", "Keywords", &mut d.keywords, "comma, separated", f32::INFINITY);
    });
    recipe_section(ui, d, info, labels, &mut actions);
    actions
}

/// The remaining caret-aware native editors are never mounted by speculative layout.
fn native_template(ui: &mut egui::Ui, key: &str, value: &mut String, id: egui::Id, hint: &str, width: f32, labels: &Labels) {
    if controls::measuring(ui) {
        ui.allocate_exact_size(vec2(width, ui.spacing().interact_size.y), Sense::hover());
    } else {
        crate::template::template_field(ui, key, labels.text("Template"), value, id, hint, width);
    }
}

fn native_tags(ui: &mut egui::Ui, key: &str, labels: &Labels) -> bool {
    if controls::measuring(ui) {
        ui.allocate_exact_size(vec2(crate::text_button::size(ui, labels.text("Tags")), 24.0), Sense::hover());
        ui.ctx().data(|data| data.get_temp::<bool>(egui::Id::unique((key, "tags-open")))).unwrap_or(false)
    } else {
        tag_toggle(ui, key, labels)
    }
}

fn native_tag_help(ui: &mut egui::Ui, key: &str, text: &mut String, id: egui::Id, info: &Info<'_>, labels: &Labels) {
    let height_key = egui::Id::unique((key, "native-help-height"));
    if controls::measuring(ui) {
        // Reuse the last visible height. A first speculative pass reserves the bounded scroll
        // section plus its explanatory line and frame; it never mounts native tag buttons.
        let height = ui.ctx().data(|data| data.get_temp::<f32>(height_key)).unwrap_or(212.0);
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    } else {
        let shown = ui.scope(|ui| tag_help(ui, key, text, id, info.help, labels));
        ui.ctx().data_mut(|data| data.insert_temp(height_key, shown.response.rect.height()));
    }
}

fn recipe_section(ui: &mut egui::Ui, d: &mut ImportDraft, info: &Info<'_>, labels: &Labels, actions: &mut Vec<Action>) {
    let t = Tokens::get(ui.ctx());
    let open_id = egui::Id::unique("import-recipe-open");
    let mut open = ui.ctx().data(|m| m.get_temp::<bool>(open_id)).unwrap_or(false);
    field(ui, labels, "Batch edits", |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if choice(ui, labels, "importRecipeToggle", if open { "Hide adjustments" } else { "Adjust…" }, open).clicked() {
            open = !open;
        }
        let n = d.recipe.len();
        let summary = if n == 0 { labels.text("None").to_string() } else { labels.format("Adjustments: {n}", &[("n", n.to_string())]) };
        ui.label(egui::RichText::new(summary).color(if n == 0 { t.text_dim } else { t.text_label }));
    });
    if !controls::measuring(ui) {
        ui.ctx().data_mut(|m| m.insert_temp(open_id, open));
    }
    if !open {
        return;
    }
    ui.label(
        egui::RichText::new(labels.text(
            "Set on every photo this import adds, after its XMP sidecar and the preset above; photos the library already has are left alone. A slider left at its default changes nothing. Nothing is saved unless you save it as a preset.",
        ))
        .color(t.text_dim)
        .small(),
    );
    for spec in info.recipe {
        let id = spec.id;
        let v = d.recipe.get(id).copied().unwrap_or(spec.default);
        if let Some(nv) = controls::number(ui, labels, spec, v) {
            note_recipe_value(&mut d.recipe, spec.id, spec.default, nv);
        }
    }
    field(ui, labels, "Recipe", |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        controls::text(ui, labels, "field:importRecipeName", "Recipe name", &mut d.recipe_name, "name for a saved preset", 160.0);
        let can = !d.recipe.is_empty() && !d.recipe_name.trim().is_empty();
        let b = ui.add_enabled_ui(can, |ui| button(ui, labels, "importRecipeSave", "Save as Preset", false)).inner;
        if b.clicked() {
            actions.push(Action::SaveRecipe);
        }
    });
}

pub fn field<R>(ui: &mut egui::Ui, labels: &Labels, label: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let t = Tokens::get(ui.ctx());
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(vec2(78.0, 24.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_width(78.0);
            ui.label(egui::RichText::new(labels.text(label)).color(t.text_label));
        });
        add(ui)
    })
    .inner
}

mod controls {
    pub(super) use crate::form::{ButtonHit, measuring};
    use crate::{form, labels::Labels};
    pub(super) fn choice(ui: &mut egui::Ui, labels: &Labels, id: &str, label: &str, on: bool) -> ButtonHit {
        form::choice(ui, id, labels.text(label), on)
    }
    pub(super) fn button(ui: &mut egui::Ui, labels: &Labels, id: &str, label: &str, on: bool) -> ButtonHit {
        form::button(ui, id, labels.text(label), on)
    }
    pub(super) fn check(ui: &mut egui::Ui, labels: &Labels, id: &str, label: &str, value: &mut bool) {
        form::check(ui, id, labels.text(label), value)
    }
    pub(super) fn text(ui: &mut egui::Ui, labels: &Labels, id: &str, label: &str, value: &mut String, hint: &str, width: f32) {
        form::text(ui, id, labels.text(label), value, labels.text(hint), width)
    }
    pub(super) fn select(
        ui: &mut egui::Ui,
        labels: &Labels,
        id: &str,
        label: &str,
        value: &str,
        options: &[(&str, &str)],
        localize: bool,
    ) -> Option<String> {
        let translated: Vec<_> = options.iter().map(|(id, label)| (*id, if localize { labels.text(label) } else { label })).collect();
        form::select(ui, id, labels.text(label), value, &translated)
    }

    pub(super) fn number(ui: &mut egui::Ui, labels: &Labels, spec: &lightcraft_workspace_api::files::Number<'_>, value: f64) -> Option<f64> {
        let spec = lightcraft_workspace_api::files::Number { label: labels.text(spec.label), ..*spec };
        form::number(ui, &spec, value)
    }
}
pub const KEYS: &[&str] = &[
    "",
    "\n",
    "Add in place",
    "Add in place: the library references the files where they are; nothing is copied or moved.",
    "Adjustments: {n}",
    "Adjust…",
    "Album",
    "Also copy each file to this folder (a backup drive or a network share), with the same folders and names as above",
    "Backup to",
    "Backup: {example}",
    "Batch edits",
    "By day (YYYY/YYYY-MM-DD)",
    "By month (YYYY/YYYY-MM)",
    "Choose…",
    "Copy",
    "Copy as DNG",
    "Copy the files (into the library's Originals/, or a folder you choose)",
    "Copy to",
    "Copy: the files are copied to the folder below and the library uses the copies; the originals are left as they are.",
    "Custom template…",
    "Each / starts a folder level; tags are filled in per photo (a level with missing metadata is \"unknown\").",
    "Example: {example}",
    "Folders",
    "Folders and {date} use the capture time; a photo without one uses today's date.",
    "Hide adjustments",
    "Import as new",
    "Imported Photos",
    "Importing scans the source for photos; it doesn't add the folder to Local (use Local → Browse Folder… to work in a folder without importing).",
    "In Recently Deleted",
    "Into one folder",
    "Keywords",
    "Keywords and presets apply to new files only, not to photos already in Local",
    "Leave them",
    "Library",
    "Library Originals",
    "Metadata",
    "Metadata preset",
    "Move",
    "Move the files (into the library's Originals/, or a folder you choose), removing them from the source",
    "Move to",
    "Move: the files are moved to the folder below; each original (and its XMP sidecar) is removed from the source only after its copy is verified. Duplicates and files that fail stay where they are.",
    "New album",
    "New album…",
    "No backup copy",
    "None",
    "Organize into",
    "Preset",
    "Raw files",
    "Recently deleted files",
    "Recipe",
    "Recipe name",
    "Reference the files where they are",
    "Rename",
    "Restore keeps their edits; Import as new deletes the old record first.",
    "Restore them",
    "Save as Preset",
    "Saved as a preset",
    "Set on every photo this import adds, after its XMP sidecar and the preset above; photos the library already has are left alone. A slider left at its default changes nothing. Nothing is saved unless you save it as a preset.",
    "Source",
    "Tags",
    "Template",
    "Transfer",
    "check:importDng",
    "color.saturation",
    "color.vibrance",
    "combo:importPreset",
    "comma, separated",
    "custom",
    "date",
    "detail.sharpenAmount",
    "effects.clarity",
    "effects.dehaze",
    "effects.texture",
    "field:importAlbumName",
    "field:importFolderTemplate",
    "field:importKeywords",
    "field:importRecipeName",
    "field:importRename",
    "flat",
    "fresh",
    "grain.amount",
    "import-album",
    "import-album-choice",
    "import-folder-template",
    "import-recipe-open",
    "import-rename",
    "import-source",
    "importAdd",
    "importAlbum:new",
    "importAlbum:none",
    "importBackup",
    "importBackupClear",
    "importCopy",
    "importDest",
    "importDestReset",
    "importFolders",
    "importMetadata",
    "importMove",
    "importOnDeleted",
    "importOrganize",
    "importRecipeSave",
    "importRecipeToggle",
    "importRename",
    "keep names — or e.g. {date}_{seq:3}",
    "label:importBackup",
    "label:importBackupExample",
    "label:importExample",
    "label:importModeHelp",
    "label:importSource",
    "light.blacks",
    "light.contrast",
    "light.exposure",
    "light.highlights",
    "light.shadows",
    "light.whites",
    "month",
    "name",
    "name for a saved preset",
    "native-help-height",
    "preset.saveRecipe",
    "recipe",
    "restore",
    "s",
    "tags-open",
    "vignette.amount",
    "{} item{}",
];
