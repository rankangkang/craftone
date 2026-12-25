//! Command planning, stale-target checks and read-only snapshots for modal dialogs.

use std::path::Path;

use lightcraft_engine::{
    Session,
    catalog::{AlbumId, ColorLabel, Filter, PhotoId, RuleSet, dates},
    cmd::library::recently_deleted_files,
    export::{ExportOptions, Resize, variants::Variant},
    slideshow_export::ExportSettings,
};
use lightcraft_workspace_api::{
    dialogs::{
        common::{
            ALBUM_CYCLE_REASON, ALBUM_EDITING_REASON, AllMetadataSnapshot, CaptureMode, CapturePreview, CaptureTimeDraft, CaptureTimeSnapshot,
            ConfirmRejectedSnapshot, ContactSheetDraft, EmptyRecentlyDeletedSnapshot, KeywordTagDraft, LabelSetSnapshot, LensDatabaseSnapshot,
            LightroomCatalogSnapshot, LightroomImportMode, MetadataRow, NewAlbumDraft, RejectedPhoto, STALE_PASTE_WARNING, STALE_SYNC_WARNING,
        },
        keyword_set::{self as keyword_set_api, NameError},
    },
    edit::{Settings, Transfer},
    files::AlbumEntry,
};
use serde_json::{Value, json};

pub type Command = (String, Value);

/// A planned dialog confirmation.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CommandPlan {
    pub commands: Vec<Command>,
    /// A fixed result when the plan changes no state or replaces the last command's result.
    pub result: Option<Value>,
}

impl CommandPlan {
    pub fn none() -> Self {
        Self::default()
    }

    pub fn one(command: impl Into<String>, params: Value) -> Self {
        Self { commands: vec![(command.into(), params)], result: None }
    }

    pub fn many(commands: impl IntoIterator<Item = Command>) -> Self {
        Self { commands: commands.into_iter().collect(), result: None }
    }

    pub fn with_result(mut self, result: Value) -> Self {
        self.result = Some(result);
        self
    }
}

/// Why a dialog confirmation was refused. Translation and engine/provider errors stay separate.
#[derive(Clone, Debug, PartialEq)]
pub enum ConfirmError {
    /// A message translated by the host.
    Key(&'static str),
    /// An engine or validation error already written for display.
    Raw(String),
    /// A keyword set validation error, formatted by the host.
    KeywordSet(NameError),
}

impl ConfirmError {
    pub fn key(key: &'static str) -> Self {
        Self::Key(key)
    }
}

impl From<String> for ConfirmError {
    fn from(value: String) -> Self {
        Self::Raw(value)
    }
}

impl From<NameError> for ConfirmError {
    fn from(value: NameError) -> Self {
        Self::KeywordSet(value)
    }
}

pub struct TextPromptRequest<'a> {
    pub value: &'a str,
    pub command: &'a str,
    pub params: &'a Value,
    pub key: &'a str,
    pub scope: Option<lightcraft_workspace_api::saved::Stamp>,
}

impl TextPromptRequest<'_> {
    pub fn initial_command(&self) -> Option<&'static str> {
        match self.command {
            "photo.renameCopy" => Some("photo.renameCopy"),
            "album.rename" => Some("album.rename"),
            "folder.rename" => Some("folder.rename"),
            "version.rename" => Some("version.rename"),
            "preset.rename" => Some("preset.rename"),
            "mask.renameEffect" => Some("mask.renameEffect"),
            "preset.renameGroup" => Some("preset.renameGroup"),
            "folder.create" => Some("folder.create"),
            "mask.setEffectGroup" => Some("mask.setEffectGroup"),
            "app.newLibrary" => Some("app.newLibrary"),
            "preset.createGroup" => Some("preset.createGroup"),
            "preset.move" => Some("preset.move"),
            "keyword.saveSet" => Some("keyword.saveSet"),
            "filter.savePreset" => Some("filter.savePreset"),
            "curve.savePreset" => Some("curve.savePreset"),
            "metadata.savePreset" => Some("metadata.savePreset"),
            "photo.tagFromTracklog" => Some("photo.tagFromTracklog"),
            _ => None,
        }
    }
}

/// Plan a one-field prompt, preserving unchanged folder/group names and refusing a stale group library.
pub fn text_prompt(session: &Session, req: &TextPromptRequest<'_>) -> Result<CommandPlan, ConfirmError> {
    if let Some(scope) = req.scope {
        crate::saved::check_stamp(session, scope)?;
    }
    let kept = req.command == "folder.rename"
        && req.params["path"].as_str().is_some_and(|path| {
            Path::new(path.trim_end_matches(['/', '\\']))
                .file_name()
                .is_some_and(|f| f.to_string_lossy() == req.value || f.to_string_lossy() == req.value.trim())
        });
    let kept_group = req.command == "preset.renameGroup" && req.params["name"].as_str() == Some(req.value);
    if kept || kept_group {
        return Ok(CommandPlan::none());
    }
    let mut params = req.params.clone();
    if req.command == "preset.renameGroup"
        && let Some(map) = params.as_object_mut()
        && let Some(library) = map.remove("library")
        && library.as_u64() != Some(session.library_generation())
    {
        return Err(ConfirmError::key("Another library was opened since you were asked: nothing was renamed"));
    }
    if let Some(object) = params.as_object_mut() {
        object.insert(req.key.to_owned(), json!(req.value.trim()));
    }
    Ok(CommandPlan::one(req.command, params))
}

pub fn new_album(draft: &NewAlbumDraft) -> CommandPlan {
    let mut params =
        json!({"name": draft.name, "folder": draft.folder, "addSelected": !draft.folder && draft.include_selected, "parent": draft.parent});
    if let Some(ids) = draft.ids.as_ref().filter(|_| !draft.folder) {
        params["ids"] = json!(ids);
    }
    CommandPlan::one("album.create", params)
}

pub fn rename_album(id: u64, name: &str) -> CommandPlan {
    CommandPlan::one("album.rename", json!({"id": id, "name": name}))
}

pub fn capture_time(draft: &CaptureTimeDraft) -> CommandPlan {
    let params = match draft.mode() {
        CaptureMode::Set => json!({"time": draft.time, "each": draft.each}),
        CaptureMode::Shift => json!({"shift": draft.shift_seconds()}),
        CaptureMode::Zone => json!({"hours": draft.zone}),
    };
    CommandPlan::one("photo.setCaptureTime", params)
}

pub fn capture_time_snapshot(session: &Session, draft: &CaptureTimeDraft) -> CaptureTimeSnapshot {
    let selected = session.selected().len();
    let preview = session.active().and_then(|id| session.catalog.photo(id)).map(|photo| {
        let name = photo.file_name.clone();
        let current = photo.date().to_string();
        let mode = draft.mode();
        let delta = match mode {
            CaptureMode::Set => dates::normalize_iso(&draft.time).and_then(|time| Some(dates::iso_seconds(&time)? - dates::iso_seconds(&current)?)),
            CaptureMode::Shift => Some(draft.shift_seconds()),
            CaptureMode::Zone => Some((f64::from(draft.zone) * 3600.0).round() as i64),
        };
        let unreadable = dates::shift_iso(&current, 0).is_none();
        let after = match (mode, unreadable && selected == 1) {
            (CaptureMode::Set, true) => dates::normalize_iso(&draft.time),
            _ => delta.and_then(|delta| dates::shift_iso(&current, delta)),
        };
        CapturePreview { name, current, after, unreadable }
    });
    CaptureTimeSnapshot { selected, preview }
}

pub fn label_names(names: &[String], save_as: &str) -> CommandPlan {
    let mut map = serde_json::Map::new();
    for (label, name) in ColorLabel::ALL.iter().zip(names) {
        map.insert(format!("{label:?}").to_lowercase(), if name.trim().is_empty() { Value::Null } else { json!(name.trim()) });
    }
    let mut commands = vec![("label.setNames".to_owned(), json!({"names": map}))];
    if !save_as.trim().is_empty() {
        commands.push(("label.saveSet".to_owned(), json!({"name": save_as.trim()})));
    }
    CommandPlan::many(commands)
}

pub fn label_sets(session: &Session) -> Vec<LabelSetSnapshot> {
    lightcraft_engine::cmd::manage::builtin_label_sets()
        .into_iter()
        .chain(session.label_sets.iter().cloned())
        .map(|set| LabelSetSnapshot { name: set.name, names: set.names })
        .collect()
}

pub fn rename(template: &str, start: u32) -> CommandPlan {
    CommandPlan::one("photo.rename", json!({"template": template, "start": start}))
}

pub fn rename_keyword(from: &str, to: &str) -> CommandPlan {
    CommandPlan::one("keyword.rename", json!({"from": from, "to": to}))
}

pub fn rename_person(from: &str, to: &str, merge: bool) -> CommandPlan {
    CommandPlan::one("faces.renamePerson", json!({"from": from, "to": to.trim(), "merge": merge}))
}

/// A post-success keyword selection follow in the host's Keyword List.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeywordFollow {
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KeywordTagPlan {
    pub plan: CommandPlan,
    pub follow: Option<KeywordFollow>,
    pub reveal: bool,
}

pub fn keyword_tag(draft: &KeywordTagDraft, reveal: bool) -> KeywordTagPlan {
    let synonyms: Vec<&str> = draft.synonyms.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
    let mut params = json!({
        "synonyms": synonyms,
        "includeOnExport": draft.include_on_export,
        "exportContaining": draft.export_containing,
        "exportSynonyms": draft.export_synonyms,
        "person": draft.person,
    });
    match &draft.editing {
        Some(keyword) => {
            params["keyword"] = json!(keyword);
            params["name"] = json!(draft.name);
            let to = match keyword.rsplit_once('|') {
                Some((parent, _)) => format!("{parent}|{}", draft.name.trim()),
                None => draft.name.trim().to_owned(),
            };
            KeywordTagPlan {
                plan: CommandPlan::one("keyword.edit", params),
                follow: Some(KeywordFollow { from: keyword.clone(), to }),
                reveal: false,
            }
        }
        None => {
            params["name"] = json!(draft.name);
            params["parent"] = if draft.inside { json!(draft.parent) } else { Value::Null };
            params["addToSelected"] = json!(draft.add_to_selected);
            KeywordTagPlan { plan: CommandPlan::one("keyword.create", params), follow: None, reveal }
        }
    }
}

pub fn delete_keyword(keyword: &str) -> CommandPlan {
    CommandPlan::one("keyword.delete", json!({"keyword": keyword}))
}

pub fn keyword_set(session: &Session, replaces: Option<&str>, name: &str, slots: &[String], as_new: bool) -> Result<CommandPlan, ConfirmError> {
    let draft = keyword_set_api::Draft::new(name, slots, as_new);
    let (command, params) = crate::dialogs::keyword_set::save_command(session, &draft, replaces)?;
    Ok(CommandPlan::one(command, params))
}

pub struct MoveKeywordPlan {
    pub plan: CommandPlan,
    pub follow: KeywordFollow,
}

pub fn move_keyword(keyword: &str, parent: Option<&str>) -> MoveKeywordPlan {
    let leaf = keyword.rsplit('|').next().unwrap_or(keyword);
    let to = parent.map_or_else(|| leaf.to_owned(), |parent| format!("{parent}|{leaf}"));
    MoveKeywordPlan {
        plan: CommandPlan::one("keyword.move", json!({"keyword": keyword, "parent": parent, "merge": true})),
        follow: KeywordFollow { from: keyword.to_owned(), to },
    }
}

pub fn merge_keywords(from: &[String], into: &str) -> CommandPlan {
    CommandPlan::one("keyword.merge", json!({"from": from, "into": into}))
}

pub fn auto_stack(gap: f32) -> CommandPlan {
    CommandPlan::one("stack.auto", json!({"gap": gap}))
}

pub fn cull(reject_below: f32, pick_best: bool, stack_groups: bool, burst_gap: f32, similarity: f32, reset_bursts: bool) -> CommandPlan {
    let mut params = crate::dialogs::cull::cull_params(reject_below, pick_best, burst_gap, similarity);
    params["stackGroups"] = json!(stack_groups);
    params["resetBursts"] = json!(reset_bursts);
    CommandPlan::one("photo.analyze", params)
}

fn no_match_filter(session: &Session, id: Option<u64>) -> Option<Filter> {
    id.and_then(|id| session.catalog.album(AlbumId(id))).and_then(|album| album.smart.as_deref()).filter(|filter| filter.only_none).cloned()
}

pub fn smart_rules(
    session: &Session,
    id: Option<u64>,
    name: &str,
    rules: &RuleSet,
    parent: Option<u64>,
    allow_matching: bool,
) -> Result<CommandPlan, ConfirmError> {
    let name = if name.trim().is_empty() { "Smart Album" } else { name.trim() };
    if let Some(id) = id
        && no_match_filter(session, Some(id)).is_some()
    {
        if allow_matching {
            return Ok(CommandPlan::one("album.setRules", json!({"id": id, "name": name, "rules": {"onlyNone": false}})));
        }
        let mut commands = Vec::new();
        if session.catalog.album(AlbumId(id)).is_some_and(|album| album.name != name) {
            commands.push(("album.rename".to_owned(), json!({"id": id, "name": name})));
        }
        return Ok(CommandPlan::many(commands).with_result(json!({"count": 0})));
    }
    if no_match_filter(session, id).is_none()
        && let Some(problem) = rules.check_for(&session.catalog, id.map(AlbumId)).first()
    {
        return Err(ConfirmError::Raw(problem.to_string()));
    }
    Ok(match id {
        Some(id) => CommandPlan::one("album.setRules", json!({"id": id, "name": name, "replace": true, "rules": {"ruleSet": rules}})),
        None => CommandPlan::one("album.createSmart", json!({"name": name, "rules": {"ruleSet": rules}, "parent": parent})),
    })
}

pub fn new_smart_album(name: &str, parent: Option<u64>) -> CommandPlan {
    CommandPlan::one("album.createSmart", json!({"name": if name.trim().is_empty() { "Smart Album" } else { name }, "parent": parent}))
}

pub fn create_preset(name: &str, group: &str, groups: &[String]) -> CommandPlan {
    CommandPlan::one(
        "preset.create",
        json!({
            "name": if name.trim().is_empty() { "My Preset" } else { name },
            "group": if group.trim().is_empty() { "User Presets" } else { group },
            "groups": groups,
        }),
    )
}

pub fn contact_sheet(options: &lightcraft_engine::contact_sheet::Options) -> CommandPlan {
    CommandPlan::one("app.contactSheet", json!(options))
}

pub fn contact_sheet_draft(options: &lightcraft_engine::contact_sheet::Options) -> ContactSheetDraft {
    ContactSheetDraft {
        paper: options.paper.clone(),
        landscape: options.landscape,
        columns: options.columns,
        rows: options.rows,
        captions: options.captions,
    }
}

pub fn contact_sheet_options(draft: &ContactSheetDraft) -> lightcraft_engine::contact_sheet::Options {
    lightcraft_engine::contact_sheet::Options {
        paper: draft.paper.clone(),
        landscape: draft.landscape,
        columns: draft.columns.clamp(1, 8),
        rows: draft.rows.clamp(1, 10),
        captions: draft.captions,
    }
}

pub fn slideshow_export(settings: &ExportSettings) -> CommandPlan {
    CommandPlan::one("app.slideshowExport", json!(settings))
}

pub fn print() -> CommandPlan {
    CommandPlan::one("app.print", json!({}))
}

pub fn settings_transfer(action: Transfer, groups: &[String], replace: bool) -> CommandPlan {
    let (command, params) = crate::edit::settings(Settings { action, groups, replace, preview: false });
    CommandPlan::one(command, params)
}

pub fn export_variants(dir: &str, variants: &[Variant]) -> CommandPlan {
    CommandPlan::one("app.export", json!({"dir": dir, "variants": variants, "background": true}))
}

pub fn export(
    options: &ExportOptions,
    full_size: bool,
    resize: &Resize,
    limit_kb: u32,
    dir: &str,
    photos: Option<(u64, &[u64])>,
    library_generation: u64,
) -> Result<CommandPlan, ConfirmError> {
    let mut params = crate::dialogs::export::dialog_params(options, full_size, resize, limit_kb);
    if let Some((library, photos)) = photos {
        if library != library_generation {
            return Err(ConfirmError::key("Another library was opened before the photos could be exported"));
        }
        params["ids"] = json!(photos);
    }
    params["dir"] = json!(dir);
    params["background"] = json!(true);
    Ok(CommandPlan::one("app.export", params))
}

pub fn lightroom_result(first: u64) -> Result<CommandPlan, ConfirmError> {
    let mut filter = serde_json::to_value(Filter::default()).map_err(|error| ConfirmError::Raw(error.to_string()))?;
    filter["only"] = json!([]);
    filter["labels"] = json!([]);
    filter["virtualCopy"] = Value::Null;
    filter["unlabeled"] = json!(false);
    filter["flags"] = json!([]);
    filter["ruleSet"] = Value::Null;
    Ok(CommandPlan {
        commands: vec![
            ("library.source".to_owned(), json!({"kind": "all"})),
            ("library.filter".to_owned(), filter),
            ("library.select".to_owned(), json!({"ids": [first]})),
        ],
        result: Some(Value::Null),
    })
}

pub fn confirm_rejected(review: &Value) -> CommandPlan {
    CommandPlan::one("library.removeRejected", json!({"token": review["token"], "ids": review["ids"], "confirm": true}))
}

pub fn confirm_delete() -> CommandPlan {
    CommandPlan::one("photo.delete", json!({}))
}

pub fn empty_recently_deleted(
    session: &Session,
    ids: &[u64],
    paths: &[String],
    library: u64,
    path_copy_pending: bool,
) -> Result<CommandPlan, ConfirmError> {
    if path_copy_pending {
        return Err(ConfirmError::key("Waiting for clipboard access…"));
    }
    if library != session.library_generation() {
        return Err(ConfirmError::key("Another library was opened since you were asked: nothing was removed"));
    }
    let (now, unused) = recently_deleted_files(&session.catalog);
    let mut now: Vec<u64> = now.into_iter().map(|photo| photo.0).collect();
    let mut asked = ids.to_vec();
    now.sort_unstable();
    asked.sort_unstable();
    if now != asked || unused.as_slice() != paths {
        return Err(ConfirmError::key(
            "Recently Deleted changed since you were asked: nothing was removed. Choose Empty Recently Deleted again to see what it holds now.",
        ));
    }
    Ok(CommandPlan::one("library.emptyRecentlyDeleted", json!({})))
}

pub fn move_photos_check(session: &Session, library: u64) -> Result<(), ConfirmError> {
    if library != session.library_generation() {
        Err(ConfirmError::key("Another library was opened since the photos were dropped: nothing was moved"))
    } else {
        Ok(())
    }
}

pub fn lightroom_catalog(catalog: Option<&str>) -> CommandPlan {
    CommandPlan::one("file.importLightroom", catalog.map_or_else(|| json!({}), |path| json!({"path": path})))
}

pub fn delete_effects(names: &[String]) -> CommandPlan {
    CommandPlan::one("mask.deleteEffect", json!({"names": names}))
}

pub fn delete_preset_group(session: &Session, name: &str, ids: &[String], library: u64) -> Result<CommandPlan, ConfirmError> {
    if library != session.library_generation() {
        return Err(ConfirmError::key("Another library was opened since you were asked: nothing was deleted"));
    }
    Ok(CommandPlan::one("preset.deleteGroup", json!({"name": name, "expect": ids})))
}

pub fn remove_folder(path: &str, disk: bool) -> CommandPlan {
    CommandPlan::one("library.removeFolder", json!({"path": path, "disk": disk}))
}

/// The selected-transfer mismatch warning, as a translation key.
pub fn sync_warning(session: &Session, library: u64, source: PhotoId, selection: &[PhotoId]) -> Option<&'static str> {
    (!crate::edit::sync_matches(session, library, source, selection)).then_some(STALE_SYNC_WARNING)
}

pub fn paste_warning(session: &Session, library: u64, clipboard: u64, selection: &[PhotoId]) -> Option<&'static str> {
    (!crate::edit::paste_matches(session, library, clipboard, selection)).then_some(STALE_PASTE_WARNING)
}

/// The smart album rule picker's entries, with the album being edited and backward loops blocked.
pub fn album_entries(cat: &lightcraft_engine::catalog::Catalog, editing: Option<u64>) -> Vec<AlbumEntry> {
    let editing = editing.map(AlbumId);
    let mut entries = crate::intake::album_entries(cat);
    for entry in &mut entries {
        if entry.folder {
            continue;
        }
        entry.blocked = match editing {
            Some(target) if AlbumId(entry.id) == target => Some(ALBUM_EDITING_REASON.to_owned()),
            Some(target) if cat.album_reaches(AlbumId(entry.id), target) => Some(ALBUM_CYCLE_REASON.to_owned()),
            _ => None,
        };
    }
    entries
}

/// Build All Metadata's read-only snapshot from the engine result.
pub fn all_metadata_snapshot(title: &str, rows: &Value, search: &str) -> AllMetadataSnapshot {
    let exif = rows["exif"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|row| MetadataRow {
            group: row["group"].as_str().unwrap_or_default().to_owned(),
            name: row["name"].as_str().unwrap_or_default().to_owned(),
            value: row["value"].as_str().unwrap_or_default().to_owned(),
            mixed: row["mixed"] == true,
        })
        .collect();
    let xmp = rows["xmp"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|row| MetadataRow {
            group: "XMP".into(),
            name: row["name"].as_str().unwrap_or_default().to_owned(),
            value: row["value"].as_str().unwrap_or_default().to_owned(),
            mixed: row["mixed"] == true,
        })
        .collect();
    let note = rows["note"].as_str().unwrap_or("No metadata found").to_owned();
    let selected_count = rows["photoCount"].as_u64().unwrap_or_default() as usize;
    AllMetadataSnapshot { title: title.to_owned(), exif, xmp, note, search: search.to_owned(), selected_count }
}

pub fn lens_database_snapshot() -> LensDatabaseSnapshot {
    LensDatabaseSnapshot { size_mb: lightcraft_engine::lensfun_download::download_megabytes() }
}

pub fn lightroom_catalog_snapshot(folder: &str, catalog: Option<&str>, mode: LightroomImportMode, on_disk: bool) -> LightroomCatalogSnapshot {
    LightroomCatalogSnapshot {
        folder: folder.to_owned(),
        catalog: catalog.map(str::to_owned),
        asks_destination: mode == LightroomImportMode::Ask && on_disk,
    }
}

pub fn manage_effects_snapshot(session: &Session, export_enabled: bool) -> lightcraft_workspace_api::mask_effects::ManageEffectsModel {
    crate::mask_effects::read_manage(session, export_enabled)
}

/// Parse the rejected-photo review JSON into its confirmation snapshot.
pub fn rejected_snapshot(review: &Value) -> ConfirmRejectedSnapshot {
    let photos = review["photos"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|row| RejectedPhoto {
            file_name: row["fileName"].as_str().unwrap_or_default().to_owned(),
            copy_name: row["copyName"].as_str().map(str::to_owned),
            collapsed: row["collapsed"] == true,
        })
        .collect();
    ConfirmRejectedSnapshot {
        count: review["count"].as_u64().unwrap_or_default() as usize,
        hidden: review["hidden"].as_u64().unwrap_or_default() as usize,
        photos,
    }
}

pub fn empty_deleted_snapshot(ids: usize, files: usize, paths: &[String]) -> EmptyRecentlyDeletedSnapshot {
    EmptyRecentlyDeletedSnapshot { photos: ids, files, paths: paths.to_vec() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_metadata_snapshot_carries_mixed_rows_and_photo_count() {
        let rows = json!({
            "exif": [
                {"group": "Camera", "tag": 272, "name": "Model", "value": "X100", "mixed": false},
                {"group": "Exposure", "tag": 34855, "name": "ISO", "value": "", "mixed": true}
            ],
            "xmp": [
                {"name": "dc:title", "value": "Dawn", "mixed": false},
                {"name": "dc:description", "value": "", "mixed": true}
            ],
            "photoCount": 3,
            "unreadableCount": 1
        });
        let snapshot = all_metadata_snapshot("All Metadata", &rows, "");
        assert_eq!(snapshot.selected_count, 3);
        assert_eq!(snapshot.exif.iter().map(|row| row.mixed).collect::<Vec<_>>(), [false, true]);
        assert_eq!(snapshot.xmp.iter().map(|row| row.mixed).collect::<Vec<_>>(), [false, true]);
        assert_eq!(snapshot.groups("Mixed").iter().map(|group| group.name.as_str()).collect::<Vec<_>>(), ["Exposure", "XMP"]);
        assert!(snapshot.is_mixed("Exposure", "ISO"));
        assert!(snapshot.is_mixed("XMP", "dc:description"));

        let single = all_metadata_snapshot("All Metadata", &json!({}), "");
        assert_eq!(single.selected_count, 0);
        assert!(!single.is_mixed("Camera", "Model"));
    }
}
