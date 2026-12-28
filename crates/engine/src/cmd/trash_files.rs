//! Move original photo files to the system Trash, with a preview and one undo step.
//!
//! `photo.trashFilesPreview` classifies the selected photos without changing anything. A file
//! still referenced by another active photo or virtual copy is never moved; when every copy of a
//! shared original is targeted, that physical file is moved once and all its records leave the
//! catalog in one undo step.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lightcraft_catalog::{CatalogError, Photo, PhotoId, Source};
use serde_json::{Value, json};

use super::{CommandSpec, always, bad, cmd, has_selection};
use crate::trash::{Bin, BinError, TrashHere};
use crate::{EngineError, Result, Session, TrashFileMove, TrashFilePlace, files_word};

const PREVIEW: &str = "photo.trashFilesPreview";
const TRASH: &str = "photo.trashFiles";

/// Normalize a catalog or sidecar path for shared-original checking.
///
/// Existing files resolve through [`std::fs::canonicalize`], and on Unix through `(dev, ino)`, so
/// symlink aliases of the same underlying file count as one shared original.
#[cfg(target_arch = "wasm32")]
pub(crate) fn trash_path_key(path: &str) -> String {
    path.to_string()
}

/// Path spelling used when the file is not on disk (or canonicalize failed).
#[cfg(not(target_arch = "wasm32"))]
fn spelled_path_key(path: &str) -> String {
    use std::borrow::Cow;
    let mut key = Cow::Borrowed(Path::new(path));
    if (key.is_relative() || path.contains(".."))
        && let Ok(absolute) = crate::import::browse_spelling(&key)
    {
        key = Cow::Owned(absolute);
    }
    if cfg!(any(windows, target_os = "macos"))
        && let Some(name) = key.to_str()
    {
        let folded = if name.is_ascii() { name.to_ascii_uppercase() } else { crate::export::fold_key(name) };
        return folded;
    }
    key.to_string_lossy().into_owned()
}

/// Normalize a catalog or sidecar path for shared-original checking.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn trash_path_key(path: &str) -> String {
    if let Ok(canonical) = std::fs::canonicalize(path) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if let Ok(meta) = std::fs::metadata(&canonical) {
                return format!("ino:{}:{}", meta.dev(), meta.ino());
            }
        }
        return spelled_path_key(&canonical.to_string_lossy());
    }
    spelled_path_key(path)
}

fn bool_param(p: &Value, key: &str, default: bool, command: &str) -> Result<bool> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(value)) => Ok(*value),
        Some(_) => Err(bad(command, format!("`{key}` must be true or false"))),
    }
}

fn resolve_targets(s: &Session, p: &Value, command: &str) -> Result<Vec<PhotoId>> {
    let raw = s.targets(p)?;
    if let Some(why) = crate::trash::too_many(raw.len()) {
        return Err(bad(command, why));
    }
    let mut seen = HashSet::new();
    let mut ids = Vec::new();
    for id in raw {
        if !seen.insert(id) {
            continue;
        }
        if s.catalog.photo(id).is_none() {
            return Err(bad(command, format!("no such photo {}", id.0)));
        }
        ids.push(id);
    }
    Ok(ids)
}

fn trash_here_label(hint: TrashHere) -> &'static str {
    match hint {
        TrashHere::Yes => "yes",
        TrashHere::No => "no",
        TrashHere::Unknown => "unknown",
    }
}

fn display_name(photo: &Photo) -> String {
    photo.copy_name.as_deref().filter(|name| !name.is_empty()).unwrap_or(&photo.file_name).to_string()
}

fn folder_of(path: &str) -> String {
    Path::new(path).parent().filter(|folder| !folder.as_os_str().is_empty()).unwrap_or(Path::new(".")).to_string_lossy().into_owned()
}

#[derive(Clone, Debug)]
struct OtherCopy {
    id: PhotoId,
    name: String,
    file_name: String,
    copy_name: Option<String>,
}

fn other_copy(photo: &Photo) -> OtherCopy {
    OtherCopy { id: photo.id, name: display_name(photo), file_name: photo.file_name.clone(), copy_name: photo.copy_name.clone() }
}

#[derive(Clone, Debug)]
struct SharedPhoto {
    id: PhotoId,
    name: String,
    file_name: String,
    path: String,
    other_copies: Vec<OtherCopy>,
}

#[derive(Clone, Debug)]
struct NoFilePhoto {
    id: PhotoId,
    name: String,
    file_name: String,
    reason: &'static str,
    path: Option<String>,
}

#[derive(Clone, Debug)]
struct EligiblePhoto {
    id: PhotoId,
    name: String,
    file_name: String,
    path: String,
    sidecars: Vec<PathBuf>,
    folder: String,
    trash_here: &'static str,
}

struct Plan {
    eligible: Vec<EligiblePhoto>,
    shared: Vec<SharedPhoto>,
    no_file: Vec<NoFilePhoto>,
    trash_available: bool,
    trash_here: BTreeMap<String, &'static str>,
}

struct ReferenceData {
    owners: HashMap<String, Vec<OtherCopy>>,
    target_lookups: HashMap<PhotoId, crate::sidecar::SidecarLookup>,
    other_sidecars: HashSet<String>,
}

fn reference_data(s: &Session, target_set: &HashSet<PhotoId>) -> ReferenceData {
    let mut owners: HashMap<String, Vec<OtherCopy>> = HashMap::new();
    let target_ids: Vec<PhotoId> = s.catalog.photos().filter(|p| target_set.contains(&p.id)).map(|p| p.id).collect();
    let mut remaining = Vec::new();
    for photo in s.catalog.photos() {
        // Recently Deleted copies still point at the original on disk and must keep it from being
        // trashed while another copy of that file is moved.
        if target_set.contains(&photo.id) {
            continue;
        }
        remaining.push(photo.id);
        if let Source::File { path } = &photo.source {
            owners.entry(trash_path_key(path)).or_default().push(other_copy(photo));
        }
    }
    for copies in owners.values_mut() {
        copies.sort_by_key(|copy| copy.id.0);
        copies.dedup_by_key(|copy| copy.id.0);
    }
    let lookups = s.sidecar_lookups(&target_ids);
    let target_lookups = target_ids.into_iter().zip(lookups).collect();
    let mut other_sidecars = HashSet::new();
    for id in remaining {
        let Some(photo) = s.catalog.photo(id) else { continue };
        let Source::File { path } = &photo.source else { continue };
        // Even a file that does not own its shared stem sidecar now could start using it
        // when the owner leaves, so keep every stem a remaining photo could claim.
        for candidate in crate::sidecar::sidecar_candidates(path, s.xmp.naming) {
            other_sidecars.insert(trash_path_key(&candidate.to_string_lossy()));
        }
    }
    ReferenceData { owners, target_lookups, other_sidecars }
}

fn sidecars_for(original: &str, lookup: Option<&crate::sidecar::SidecarLookup>, other_sidecars: &HashSet<String>) -> Vec<PathBuf> {
    let Some(lookup) = lookup else { return Vec::new() };
    let mut seen = HashSet::new();
    let mut sidecars = Vec::new();
    for candidate in lookup.candidates(original) {
        if !candidate.is_file() {
            continue;
        }
        let key = trash_path_key(&candidate.to_string_lossy());
        if other_sidecars.contains(&key) || !seen.insert(key) {
            continue;
        }
        sidecars.push(candidate);
    }
    sidecars
}

fn classify_targets(
    s: &Session,
    ids: &[PhotoId],
    refs: &ReferenceData,
    include_sidecars: bool,
    command: &str,
) -> Result<(Vec<EligiblePhoto>, Vec<SharedPhoto>, Vec<NoFilePhoto>, BTreeSet<String>)> {
    let (mut eligible, mut shared, mut no_file, mut folders) = (Vec::new(), Vec::new(), Vec::new(), BTreeSet::new());
    for &id in ids {
        let photo = s.catalog.photo(id).ok_or_else(|| bad(command, format!("no such photo {}", id.0)))?;
        let Source::File { path } = &photo.source else {
            no_file.push(NoFilePhoto { id, name: display_name(photo), file_name: photo.file_name.clone(), reason: "demo", path: None });
            continue;
        };
        let folder = folder_of(path);
        folders.insert(folder.clone());
        if !Path::new(path).is_file() {
            no_file.push(NoFilePhoto {
                id,
                name: display_name(photo),
                file_name: photo.file_name.clone(),
                reason: "missing",
                path: Some(path.clone()),
            });
            continue;
        }
        let key = trash_path_key(path);
        if let Some(other_copies) = refs.owners.get(&key).filter(|copies| !copies.is_empty()) {
            shared.push(SharedPhoto {
                id,
                name: display_name(photo),
                file_name: photo.file_name.clone(),
                path: path.clone(),
                other_copies: other_copies.clone(),
            });
            continue;
        }
        let sidecars = if include_sidecars { sidecars_for(path, refs.target_lookups.get(&id), &refs.other_sidecars) } else { Vec::new() };
        eligible.push(EligiblePhoto {
            id,
            name: display_name(photo),
            file_name: photo.file_name.clone(),
            path: path.clone(),
            sidecars,
            folder,
            trash_here: "unknown",
        });
    }
    Ok((eligible, shared, no_file, folders))
}

fn build_plan(s: &Session, ids: &[PhotoId], include_sidecars: bool, command: &str) -> Result<Plan> {
    let target_set: HashSet<PhotoId> = ids.iter().copied().collect();
    let refs = reference_data(s, &target_set);
    let (mut eligible, shared, no_file, folders) = classify_targets(s, ids, &refs, include_sidecars, command)?;
    let trash_here: BTreeMap<String, &'static str> =
        folders.iter().map(|folder| (folder.clone(), trash_here_label(s.trash_bin.trash_here(Path::new(folder))))).collect();
    for photo in &mut eligible {
        photo.trash_here = trash_here.get(&photo.folder).copied().unwrap_or("unknown");
    }
    Ok(Plan { eligible, shared, no_file, trash_available: s.trash_bin.works_here(), trash_here })
}

fn other_copy_json(copy: &OtherCopy) -> Value {
    let mut value = json!({"id": copy.id.0, "name": copy.name, "fileName": copy.file_name});
    if let Some(copy_name) = &copy.copy_name {
        value["copyName"] = json!(copy_name);
    }
    value
}

fn shared_json(photo: &SharedPhoto) -> Value {
    json!({
        "id": photo.id.0,
        "name": photo.name,
        "fileName": photo.file_name,
        "path": photo.path,
        "otherCopies": photo.other_copies.iter().map(other_copy_json).collect::<Vec<_>>(),
    })
}

fn no_file_json(photo: &NoFilePhoto) -> Value {
    let mut value = json!({
        "id": photo.id.0,
        "name": photo.name,
        "fileName": photo.file_name,
        "reason": photo.reason,
    });
    if let Some(path) = &photo.path {
        value["path"] = json!(path);
    }
    value
}

fn eligible_json(photo: &EligiblePhoto) -> Value {
    json!({
        "id": photo.id.0,
        "name": photo.name,
        "fileName": photo.file_name,
        "path": photo.path,
        "folder": photo.folder,
        "sidecars": photo.sidecars.iter().map(|path| path.to_string_lossy().into_owned()).collect::<Vec<_>>(),
        "trashHere": photo.trash_here,
    })
}

impl Plan {
    fn preview_json(&self) -> Value {
        json!({
            "eligible": self.eligible.iter().map(eligible_json).collect::<Vec<_>>(),
            "sharedWithOtherCopies": self.shared.iter().map(shared_json).collect::<Vec<_>>(),
            "noFile": self.no_file.iter().map(no_file_json).collect::<Vec<_>>(),
            "trashAvailable": self.trash_available,
            "trashHere": self.trash_here,
        })
    }
}

#[derive(Clone)]
struct EligibleGroup {
    path: String,
    ids: Vec<PhotoId>,
    sidecars: Vec<PathBuf>,
    sidecar_keys: HashSet<String>,
}

fn eligible_groups(plan: &Plan) -> Vec<EligibleGroup> {
    let mut groups: Vec<EligibleGroup> = Vec::new();
    let mut by_key: HashMap<String, usize> = HashMap::new();
    for photo in &plan.eligible {
        let key = trash_path_key(&photo.path);
        let index = if let Some(index) = by_key.get(&key) {
            *index
        } else {
            let index = groups.len();
            groups.push(EligibleGroup { path: photo.path.clone(), ids: Vec::new(), sidecars: Vec::new(), sidecar_keys: HashSet::new() });
            by_key.insert(key, index);
            index
        };
        groups[index].ids.push(photo.id);
        for sidecar in &photo.sidecars {
            if groups[index].sidecar_keys.insert(trash_path_key(&sidecar.to_string_lossy())) {
                groups[index].sidecars.push(sidecar.clone());
            }
        }
    }
    groups
}

enum MoveOutcome {
    Trashed(Option<PathBuf>),
    Erased,
    NoTrash,
    Failed(String),
}

fn move_one(bin: &dyn Bin, path: &Path, erase_if_no_trash: bool) -> MoveOutcome {
    match bin.trash(path) {
        Ok(at) => MoveOutcome::Trashed(at),
        Err(BinError::NoTrash) if erase_if_no_trash => match bin.erase(path) {
            Ok(()) => MoveOutcome::Erased,
            Err(e) => MoveOutcome::Failed(e.to_string()),
        },
        Err(BinError::NoTrash) => MoveOutcome::NoTrash,
        Err(BinError::Failed(why)) => MoveOutcome::Failed(why),
    }
}

struct FileReport {
    trashed: usize,
    erased: usize,
    removed_ids: Vec<PhotoId>,
    record_files: Vec<TrashFileMove>,
    no_trash: Vec<Value>,
    failed: Vec<Value>,
    sidecar_seen: HashSet<String>,
}

impl FileReport {
    fn new() -> Self {
        Self {
            trashed: 0,
            erased: 0,
            removed_ids: Vec::new(),
            record_files: Vec::new(),
            no_trash: Vec::new(),
            failed: Vec::new(),
            sidecar_seen: HashSet::new(),
        }
    }
}

fn photo_name(s: &Session, id: PhotoId) -> String {
    s.catalog.photo(id).map(|photo| display_name(photo)).unwrap_or_else(|| id.0.to_string())
}

fn no_trash_json(s: &Session, id: PhotoId, path: &Path, sidecar: bool) -> Value {
    let mut value = json!({"id": id.0, "name": photo_name(s, id), "path": path.to_string_lossy()});
    if sidecar {
        value["sidecar"] = json!(true);
    }
    value
}

fn failed_json(s: &Session, id: PhotoId, path: &Path, why: &str, sidecar: bool) -> Value {
    let mut value = json!({"id": id.0, "name": photo_name(s, id), "path": path.to_string_lossy(), "error": why});
    if sidecar {
        value["sidecar"] = json!(true);
    }
    value
}

fn record_outcome(report: &mut FileReport, s: &Session, outcome: MoveOutcome, path: &Path, ids: &[PhotoId], sidecar: bool) -> bool {
    match outcome {
        MoveOutcome::Trashed(at) => {
            report.trashed += 1;
            let place = at.map_or(TrashFilePlace::SomewhereInTrash, TrashFilePlace::InTrash);
            report.record_files.push(TrashFileMove { original: path.to_path_buf(), place });
            true
        }
        MoveOutcome::Erased => {
            report.erased += 1;
            report.record_files.push(TrashFileMove { original: path.to_path_buf(), place: TrashFilePlace::Erased });
            true
        }
        MoveOutcome::NoTrash => {
            for &id in ids {
                report.no_trash.push(no_trash_json(s, id, path, sidecar));
            }
            false
        }
        MoveOutcome::Failed(why) => {
            for &id in ids {
                report.failed.push(failed_json(s, id, path, &why, sidecar));
            }
            false
        }
    }
}

/// After a sidecar could not be trashed, put this group's files back so the catalog record stays.
fn put_back_group(bin: &dyn Bin, report: &mut FileReport, from: usize) {
    let moved = report.record_files.split_off(from);
    for file in moved {
        match &file.place {
            TrashFilePlace::InTrash(at) => {
                if bin.put_back(at, &file.original).is_ok() {
                    report.trashed = report.trashed.saturating_sub(1);
                } else {
                    report.record_files.push(file);
                }
            }
            TrashFilePlace::Erased => {
                report.erased = report.erased.saturating_sub(1);
                report.record_files.push(file);
            }
            _ => report.record_files.push(file),
        }
    }
}

fn rollback_note(bin: &dyn Bin, files: &[TrashFileMove]) -> String {
    let (mut failed, mut unknown, mut erased, mut first_error) = (0usize, 0usize, 0usize, None);
    for file in files {
        match &file.place {
            TrashFilePlace::InTrash(at) => {
                if let Err(e) = bin.put_back(at, &file.original) {
                    failed += 1;
                    first_error.get_or_insert(e.to_string());
                }
            }
            TrashFilePlace::SomewhereInTrash => unknown += 1,
            TrashFilePlace::Erased => erased += 1,
            TrashFilePlace::InPlace(_) => {}
        }
    }
    let mut notes = Vec::new();
    if failed > 0 {
        notes.push(format!(
            "{} could not be put back from the Trash ({})",
            files_word(failed),
            first_error.unwrap_or_else(|| "unknown error".into())
        ));
    }
    if unknown > 0 {
        notes.push(format!("{} in the Trash at an unknown location", files_word(unknown)));
    }
    if erased > 0 {
        notes.push(format!("{} already erased", files_word(erased)));
    }
    if notes.is_empty() { String::new() } else { format!("; {}", notes.join("; ")) }
}

fn removed_label(removed: usize, trashed: usize, erased: usize) -> String {
    let whose = if removed == 1 { "Photo's".to_string() } else { format!("{removed} Photos'") };
    if trashed == 0 && erased > 0 { format!("Erase {whose} Files") } else { format!("Move {whose} Files to Trash") }
}

fn preview(s: &mut Session, p: &Value) -> Result<Value> {
    let ids = resolve_targets(s, p, PREVIEW)?;
    let include_sidecars = bool_param(p, "includeSidecars", true, PREVIEW)?;
    Ok(build_plan(s, &ids, include_sidecars, PREVIEW)?.preview_json())
}

fn trash(s: &mut Session, p: &Value) -> Result<Value> {
    let ids = resolve_targets(s, p, TRASH)?;
    let include_sidecars = bool_param(p, "includeSidecars", true, TRASH)?;
    let erase_if_no_trash = bool_param(p, "eraseIfNoTrash", false, TRASH)?;
    let dry_run = bool_param(p, "dryRun", false, TRASH)?;
    if dry_run {
        return Ok(build_plan(s, &ids, include_sidecars, TRASH)?.preview_json());
    }
    if !s.trash_bin.works_here() && !erase_if_no_trash {
        return Err(bad(TRASH, "moving files to the Trash is not available here: nothing was changed"));
    }
    if ids.is_empty() {
        return Err(bad(TRASH, "no photos to move to the Trash"));
    }
    let plan = build_plan(s, &ids, include_sidecars, TRASH)?;
    let groups = eligible_groups(&plan);
    let eligible_ids: HashSet<PhotoId> = plan.eligible.iter().map(|photo| photo.id).collect();
    if !groups.is_empty() && s.interaction.as_ref().is_some_and(|interaction| eligible_ids.contains(&interaction.photo)) {
        s.end_interaction()?;
    }
    let bin: Arc<dyn Bin> = Arc::clone(&s.trash_bin);
    let mut report = FileReport::new();
    for group in groups {
        let path = Path::new(&group.path);
        let moved_from = report.record_files.len();
        let outcome = move_one(bin.as_ref(), path, erase_if_no_trash);
        if !record_outcome(&mut report, s, outcome, path, &group.ids, false) {
            continue;
        }
        let mut sidecars_ok = true;
        for sidecar in &group.sidecars {
            if !report.sidecar_seen.insert(trash_path_key(&sidecar.to_string_lossy())) {
                continue;
            }
            let outcome = move_one(bin.as_ref(), sidecar, erase_if_no_trash);
            if !record_outcome(&mut report, s, outcome, sidecar, &group.ids, true) {
                sidecars_ok = false;
            }
        }
        if !sidecars_ok {
            put_back_group(bin.as_ref(), &mut report, moved_from);
            continue;
        }
        report.removed_ids.extend(group.ids);
    }
    let removed_records = report.removed_ids.len();
    let undoable =
        removed_records > 0 && report.erased == 0 && report.record_files.iter().all(|file| matches!(file.place, TrashFilePlace::InTrash(_)));
    if removed_records > 0 {
        let label = removed_label(removed_records, report.trashed, report.erased);
        let before = s.visible_cloned();
        let op = s.catalog.delete_photos_permanently_ops(&report.removed_ids);
        match s.commit(&label, op) {
            Ok(()) => {
                s.remember_trash_step(report.record_files);
                super::library::select_after_deletion(s, &before);
            }
            Err(EngineError::Catalog(CatalogError::PartlyApplied { cause, remaining })) => {
                s.remember_trash_step(report.record_files);
                return Err(EngineError::Catalog(CatalogError::PartlyApplied {
                    cause: Box::new(CatalogError::Invalid(format!("{cause}; files were already moved to the Trash"))),
                    remaining,
                }));
            }
            Err(err) => {
                let rollback = rollback_note(bin.as_ref(), &report.record_files);
                return Err(EngineError::Other(format!("{err}{rollback}")));
            }
        }
    }
    Ok(json!({
        "trashed": report.trashed,
        "erased": report.erased,
        "removedRecords": removed_records,
        "sharedWithOtherCopies": plan.shared.iter().map(shared_json).collect::<Vec<_>>(),
        "noTrash": report.no_trash,
        "missing": plan.no_file.iter().map(no_file_json).collect::<Vec<_>>(),
        "failed": report.failed,
        "undoable": undoable,
    }))
}

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            read "photo.trashFilesPreview",
            "Preview Moving Files to Trash",
            [],
            None,
            "{ids?: [u64], includeSidecars?: bool (default true)} -> {eligible, sharedWithOtherCopies, noFile, trashAvailable, trashHere} — classifies the target photos without changing files or catalog",
            always,
            preview
        ),
        CommandSpec {
            explicit_targets: true,
            ..cmd!(
                "photo.trashFiles",
                "Move Files to Trash",
                ["Photo"],
                None,
                "{ids?: [u64], includeSidecars?: bool (default true), eraseIfNoTrash?: bool (default false), dryRun?: bool (default false)} -> {trashed, erased, removedRecords, sharedWithOtherCopies, noTrash, missing, failed, undoable} — moves original files and unshared XMP sidecars to the system Trash and removes the targeted records as one undo step; shared originals are never moved",
                has_selection,
                trash
            )
        },
    ]
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};

    use lightcraft_catalog::{Op, Photo, PhotoId, Source};
    use serde_json::json;

    use super::{Bin, BinError, Session, TrashHere};

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(tag: &str) -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            loop {
                let serial = NEXT.fetch_add(1, Ordering::Relaxed);
                let dir = std::env::temp_dir().join(format!("lc-engine-trash-{tag}-{}-{serial}", std::process::id()));
                match std::fs::create_dir(&dir) {
                    Ok(()) => return Self(dir),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(e) => panic!("could not create test directory {}: {e}", dir.display()),
                }
            }
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    struct MockBin {
        trash_dir: PathBuf,
        works: bool,
        no_trash: bool,
        fail_trash: bool,
        fail_put_back: bool,
        fail_sidecar_trash: bool,
        hint: TrashHere,
        next: AtomicU64,
        calls: Mutex<Vec<String>>,
    }

    impl MockBin {
        fn new(root: &Path) -> Arc<Self> {
            Arc::new(Self {
                trash_dir: root.join("mock-trash"),
                works: true,
                no_trash: false,
                fail_trash: false,
                fail_put_back: false,
                fail_sidecar_trash: false,
                hint: TrashHere::Yes,
                next: AtomicU64::new(0),
                calls: Mutex::new(Vec::new()),
            })
        }

        fn call(&self, text: String) {
            self.calls.lock().unwrap().push(text);
        }

        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }

        fn trash_calls(&self) -> usize {
            self.calls().iter().filter(|call| call.starts_with("trash ")).count()
        }
    }

    impl Bin for MockBin {
        fn trash(&self, path: &Path) -> std::result::Result<Option<PathBuf>, BinError> {
            self.call(format!("trash {}", path.display()));
            if self.no_trash {
                return Err(BinError::NoTrash);
            }
            if self.fail_trash {
                return Err(BinError::Failed("mock refusal".into()));
            }
            if self.fail_sidecar_trash && path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("xmp")) {
                return Err(BinError::Failed("mock sidecar refusal".into()));
            }
            if !self.works {
                return Err(BinError::Failed("Thrash is not available".into()));
            }
            std::fs::create_dir_all(&self.trash_dir).map_err(|e| BinError::Failed(e.to_string()))?;
            let serial = self.next.fetch_add(1, Ordering::Relaxed);
            let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
            let at = self.trash_dir.join(format!("{serial}-{name}"));
            std::fs::rename(path, &at).map_err(|e| BinError::Failed(e.to_string()))?;
            Ok(Some(at))
        }

        fn put_back(&self, at: &Path, to: &Path) -> std::io::Result<()> {
            self.call(format!("put_back {} -> {}", at.display(), to.display()));
            if self.fail_put_back {
                return Err(std::io::Error::other("mock put-back failure"));
            }
            std::fs::rename(at, to)
        }

        fn erase(&self, path: &Path) -> std::io::Result<()> {
            self.call(format!("erase {}", path.display()));
            std::fs::remove_file(path)
        }

        fn works_here(&self) -> bool {
            self.works
        }

        fn trash_here(&self, _folder: &Path) -> TrashHere {
            self.hint
        }
    }

    fn session(bin: Arc<MockBin>) -> Session {
        let mut session = Session::new();
        session.trash_bin = bin;
        session
    }

    fn add_photo(s: &mut Session, id: u64, path: &Path) -> PhotoId {
        let file_name = path.file_name().unwrap().to_string_lossy().into_owned();
        let photo =
            Photo::new(PhotoId(id), Source::File { path: path.to_string_lossy().into_owned() }, &file_name, "JPEG", 100, 100, "2026-01-01T00:00:00");
        s.catalog.apply(Op::AddPhoto { photo: Box::new(photo) }).unwrap();
        PhotoId(id)
    }

    fn add_virtual_copy(s: &mut Session, master: PhotoId, id: u64, name: &str) -> PhotoId {
        let mut copy = s.catalog.photo(master).unwrap().as_ref().clone();
        copy.id = PhotoId(id);
        copy.copy_of = Some(master);
        copy.copy_name = Some(name.to_string());
        s.catalog.apply(Op::AddPhoto { photo: Box::new(copy) }).unwrap();
        PhotoId(id)
    }

    fn photo_file(scratch: &Scratch, name: &str, contents: &str) -> PathBuf {
        let folder = scratch.path().join("photos");
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join(name);
        std::fs::write(&path, contents).unwrap();
        path
    }

    #[test]
    fn single_photo_moves_to_trash_and_undo_restores_file_and_record() {
        let scratch = Scratch::new("single-undo");
        let bin = MockBin::new(scratch.path());
        let path = photo_file(&scratch, "a.jpg", "A");
        let mut s = session(Arc::clone(&bin));
        let id = add_photo(&mut s, 1, &path);

        let moved = s.execute("photo.trashFiles", &json!({"ids": [id.0]})).unwrap();
        assert_eq!(moved["trashed"], 1);
        assert_eq!(moved["erased"], 0);
        assert_eq!(moved["removedRecords"], 1);
        assert_eq!(moved["undoable"], true);
        assert!(moved["sharedWithOtherCopies"].as_array().unwrap().is_empty());
        assert!(moved["noTrash"].as_array().unwrap().is_empty());
        assert!(moved["missing"].as_array().unwrap().is_empty());
        assert!(moved["failed"].as_array().unwrap().is_empty());
        assert!(!path.exists());
        assert!(s.catalog.photo(id).is_none());
        assert_eq!(s.undo.len(), 1);

        let undone = s.execute("edit.undo", &json!({})).unwrap();
        assert_eq!(undone["undone"], "Move Photo's Files to Trash");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "A");
        assert!(s.catalog.photo(id).is_some());
        assert_eq!(s.undo.len(), 0);
        assert_eq!(s.redo.len(), 1);

        s.execute("edit.redo", &json!({})).unwrap();
        assert!(!path.exists());
        assert!(s.catalog.photo(id).is_none());
        s.execute("edit.undo", &json!({})).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "A");
        assert!(s.catalog.photo(id).is_some());
    }

    #[test]
    fn one_shared_virtual_copy_blocks_trashing_the_original() {
        let scratch = Scratch::new("shared-one");
        let bin = MockBin::new(scratch.path());
        let path = photo_file(&scratch, "shared.jpg", "SHARED");
        let mut s = session(Arc::clone(&bin));
        let master = add_photo(&mut s, 1, &path);
        let copy = add_virtual_copy(&mut s, master, 2, "Copy 1");

        let preview = s.execute("photo.trashFilesPreview", &json!({"ids": [master.0]})).unwrap();
        assert!(preview["eligible"].as_array().unwrap().is_empty());
        let shared = preview["sharedWithOtherCopies"].as_array().unwrap();
        assert_eq!(shared.len(), 1);
        assert_eq!(shared[0]["id"], master.0);
        assert_eq!(shared[0]["otherCopies"][0]["id"], copy.0);
        assert_eq!(shared[0]["otherCopies"][0]["name"], "Copy 1");

        for target in [master, copy] {
            let other = if target == master { copy } else { master };
            let moved = s.execute("photo.trashFiles", &json!({"ids": [target.0]})).unwrap();
            assert_eq!(moved["trashed"], 0);
            assert_eq!(moved["removedRecords"], 0);
            assert_eq!(moved["undoable"], false);
            let shared = moved["sharedWithOtherCopies"].as_array().unwrap();
            assert_eq!(shared.len(), 1);
            assert_eq!(shared[0]["id"], target.0);
            assert_eq!(shared[0]["otherCopies"][0]["id"], other.0);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "SHARED");
            assert!(s.catalog.photo(master).is_some() && s.catalog.photo(copy).is_some());
            assert!(s.undo.is_empty());
            assert_eq!(bin.trash_calls(), 0);
        }
    }

    #[test]
    fn targeting_both_virtual_copies_trashes_one_file_and_undo_restores_both_records() {
        let scratch = Scratch::new("shared-both");
        let bin = MockBin::new(scratch.path());
        let path = photo_file(&scratch, "shared.jpg", "BOTH");
        let mut s = session(Arc::clone(&bin));
        let master = add_photo(&mut s, 1, &path);
        let copy = add_virtual_copy(&mut s, master, 2, "Copy 1");

        let preview = s.execute("photo.trashFilesPreview", &json!({"ids": [master.0, copy.0]})).unwrap();
        assert_eq!(preview["eligible"].as_array().unwrap().len(), 2);
        assert!(preview["sharedWithOtherCopies"].as_array().unwrap().is_empty());

        let moved = s.execute("photo.trashFiles", &json!({"ids": [master.0, copy.0]})).unwrap();
        assert_eq!(moved["trashed"], 1, "the shared physical file goes once");
        assert_eq!(moved["removedRecords"], 2);
        assert_eq!(moved["undoable"], true);
        assert_eq!(bin.trash_calls(), 1);
        assert!(!path.exists());
        assert!(s.catalog.photo(master).is_none() && s.catalog.photo(copy).is_none());
        assert_eq!(s.undo.len(), 1);

        s.execute("edit.undo", &json!({})).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "BOTH");
        assert!(s.catalog.photo(master).is_some());
        let restored_copy = s.catalog.photo(copy).unwrap();
        assert_eq!(restored_copy.copy_of, Some(master));
        assert_eq!(restored_copy.copy_name.as_deref(), Some("Copy 1"));
        assert!(s.undo.is_empty());
        assert_eq!(s.redo.len(), 1);
    }

    #[test]
    fn sidecars_move_with_original_and_are_restored_on_undo() {
        let scratch = Scratch::new("sidecar");
        let bin = MockBin::new(scratch.path());
        let path = photo_file(&scratch, "with-sidecar.jpg", "PHOTO");
        let sidecar = scratch.path().join("photos/with-sidecar.xmp");
        std::fs::write(&sidecar, "<xmp/>").unwrap();
        let mut s = session(Arc::clone(&bin));
        let id = add_photo(&mut s, 1, &path);

        let without = s.execute("photo.trashFilesPreview", &json!({"ids": [id.0], "includeSidecars": false})).unwrap();
        assert!(without["eligible"][0]["sidecars"].as_array().unwrap().is_empty());
        let preview = s.execute("photo.trashFilesPreview", &json!({"ids": [id.0]})).unwrap();
        let listed: Vec<String> =
            preview["eligible"][0]["sidecars"].as_array().unwrap().iter().map(|value| value.as_str().unwrap().to_string()).collect();
        assert_eq!(listed, vec![sidecar.to_string_lossy().into_owned()]);

        let moved = s.execute("photo.trashFiles", &json!({"ids": [id.0]})).unwrap();
        assert_eq!(moved["trashed"], 2, "the original and its sidecar");
        assert_eq!(moved["removedRecords"], 1);
        assert_eq!(moved["undoable"], true);
        assert!(!path.exists() && !sidecar.exists());

        s.execute("edit.undo", &json!({})).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "PHOTO");
        assert_eq!(std::fs::read_to_string(&sidecar).unwrap(), "<xmp/>");
        assert!(s.catalog.photo(id).is_some());
    }

    #[test]
    fn no_trash_keeps_the_file_unless_erasure_is_explicitly_requested() {
        let scratch = Scratch::new("no-trash");
        let mut mock = MockBin::new(scratch.path());
        Arc::get_mut(&mut mock).unwrap().no_trash = true;
        let bin = mock;
        let path = photo_file(&scratch, "remote.jpg", "REMOTE");
        let mut s = session(Arc::clone(&bin));
        let id = add_photo(&mut s, 1, &path);

        let kept = s.execute("photo.trashFiles", &json!({"ids": [id.0]})).unwrap();
        assert_eq!(kept["trashed"], 0);
        assert_eq!(kept["erased"], 0);
        assert_eq!(kept["removedRecords"], 0);
        assert_eq!(kept["undoable"], false);
        assert_eq!(kept["noTrash"].as_array().unwrap().len(), 1);
        assert_eq!(kept["noTrash"][0]["id"], id.0);
        assert_eq!(kept["noTrash"][0]["path"], path.to_string_lossy().as_ref());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "REMOTE");
        assert!(s.catalog.photo(id).is_some());
        assert!(s.undo.is_empty());
        assert_eq!(bin.calls(), vec![format!("trash {}", path.display())]);

        let erased = s.execute("photo.trashFiles", &json!({"ids": [id.0], "eraseIfNoTrash": true})).unwrap();
        assert_eq!(erased["trashed"], 0);
        assert_eq!(erased["erased"], 1);
        assert_eq!(erased["removedRecords"], 1);
        assert_eq!(erased["undoable"], false);
        assert!(!path.exists());
        assert!(s.catalog.photo(id).is_none());
        let calls = bin.calls();
        assert_eq!(&calls[calls.len() - 2..], [format!("trash {}", path.display()), format!("erase {}", path.display())]);
    }

    #[test]
    fn a_failed_trash_never_falls_back_to_erasing() {
        let scratch = Scratch::new("failed-no-erase");
        let mut mock = MockBin::new(scratch.path());
        Arc::get_mut(&mut mock).unwrap().fail_trash = true;
        let bin = mock;
        let path = photo_file(&scratch, "busy.jpg", "BUSY");
        let mut s = session(Arc::clone(&bin));
        let id = add_photo(&mut s, 1, &path);

        let result = s.execute("photo.trashFiles", &json!({"ids": [id.0], "eraseIfNoTrash": true})).unwrap();
        assert_eq!(result["erased"], 0);
        assert_eq!(result["removedRecords"], 0);
        assert_eq!(result["failed"].as_array().unwrap().len(), 1);
        assert_eq!(result["failed"][0]["id"], id.0);
        assert_eq!(result["failed"][0]["error"], "mock refusal");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "BUSY");
        assert!(s.catalog.photo(id).is_some());
        assert_eq!(bin.calls(), vec![format!("trash {}", path.display())]);
    }

    #[test]
    fn works_here_false_refuses_before_touching_files_or_records() {
        let scratch = Scratch::new("unavailable");
        let mut mock = MockBin::new(scratch.path());
        {
            let bin = Arc::get_mut(&mut mock).unwrap();
            bin.works = false;
            bin.hint = TrashHere::Unknown;
        }
        let bin = mock;
        let path = photo_file(&scratch, "protected.jpg", "PROTECTED");
        let mut s = session(Arc::clone(&bin));
        let id = add_photo(&mut s, 1, &path);

        let err = s.execute("photo.trashFiles", &json!({"ids": [id.0]})).unwrap_err();
        assert!(err.to_string().contains("not available"), "{err}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "PROTECTED");
        assert!(s.catalog.photo(id).is_some());
        assert!(s.undo.is_empty());
        assert!(bin.calls().is_empty());

        let preview = s.execute("photo.trashFilesPreview", &json!({"ids": [id.0]})).unwrap();
        assert_eq!(preview["trashAvailable"], false);
        assert_eq!(preview["eligible"].as_array().unwrap().len(), 1);
        assert!(bin.calls().is_empty());
    }

    #[test]
    fn preview_distinguishes_demo_missing_and_hints_and_dry_run_changes_nothing() {
        let scratch = Scratch::new("preview");
        let mut mock = MockBin::new(scratch.path());
        Arc::get_mut(&mut mock).unwrap().hint = TrashHere::No;
        let bin = mock;
        let path = photo_file(&scratch, "real.jpg", "REAL");
        let mut s = session(Arc::clone(&bin));
        let real = add_photo(&mut s, 1, &path);
        let missing = add_photo(&mut s, 2, &scratch.path().join("photos/missing.jpg"));
        let demo = Photo::new(PhotoId(3), Source::Demo { scene: 1 }, "demo", "JPEG", 100, 100, "2026-01-01T00:00:00");
        s.catalog.apply(Op::AddPhoto { photo: Box::new(demo) }).unwrap();
        let demo = PhotoId(3);

        let preview = s.execute("photo.trashFilesPreview", &json!({"ids": [real.0, missing.0, demo.0]})).unwrap();
        assert_eq!(preview["eligible"].as_array().unwrap().len(), 1);
        assert_eq!(preview["eligible"][0]["id"], real.0);
        assert_eq!(preview["eligible"][0]["trashHere"], "no");
        assert_eq!(preview["trashHere"][scratch.path().join("photos").to_string_lossy().as_ref()], "no");
        assert_eq!(preview["trashAvailable"], true);
        let no_file = preview["noFile"].as_array().unwrap();
        assert_eq!(no_file.len(), 2);
        assert!(no_file.iter().any(|item| item["id"] == missing.0 && item["reason"] == "missing"));
        assert!(no_file.iter().any(|item| item["id"] == demo.0 && item["reason"] == "demo"));

        let dry = s.execute("photo.trashFiles", &json!({"ids": [real.0], "dryRun": true})).unwrap();
        assert!(dry["eligible"].as_array().unwrap().iter().any(|item| item["id"] == real.0));
        assert_eq!(dry["trashAvailable"], preview["trashAvailable"]);
        assert_eq!(dry["trashHere"], preview["trashHere"]);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "REAL");
        assert!(s.catalog.photo(real).is_some());
        assert!(s.undo.is_empty());
        assert!(bin.calls().is_empty());
    }

    #[test]
    fn a_put_back_failure_is_reported_and_leaves_the_catalog_record_restored() {
        let scratch = Scratch::new("put-back-failure");
        let mut mock = MockBin::new(scratch.path());
        Arc::get_mut(&mut mock).unwrap().fail_put_back = true;
        let bin = mock;
        let path = photo_file(&scratch, "stuck.jpg", "STUCK");
        let mut s = session(Arc::clone(&bin));
        let id = add_photo(&mut s, 1, &path);
        s.execute("photo.trashFiles", &json!({"ids": [id.0]})).unwrap();
        std::fs::write(&path, "REPLACEMENT").unwrap();

        let undone = s.execute("edit.undo", &json!({}));
        let err = undone.unwrap_err().to_string();
        assert!(err.contains("could not be put back"), "{err}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "REPLACEMENT");
        assert!(s.catalog.photo(id).is_none(), "a failed put-back must not attach the catalog record to a replacement file");
        assert!(bin.calls().iter().any(|call| call.starts_with("put_back ")));
        assert_eq!(s.undo.len(), 1, "the trash step stays undoable");
    }

    #[test]
    fn a_recently_deleted_copy_protects_the_original_from_being_trashed() {
        let scratch = Scratch::new("deleted-protects");
        let bin = MockBin::new(scratch.path());
        let path = photo_file(&scratch, "shared.jpg", "KEEP");
        let mut s = session(Arc::clone(&bin));
        let master = add_photo(&mut s, 1, &path);
        let copy = add_virtual_copy(&mut s, master, 2, "Copy 1");
        s.catalog.apply(Op::SetDeleted { id: copy, deleted: true }).unwrap();

        let preview = s.execute("photo.trashFilesPreview", &json!({"ids": [master.0]})).unwrap();
        assert!(preview["eligible"].as_array().unwrap().is_empty(), "{preview}");
        let shared = preview["sharedWithOtherCopies"].as_array().unwrap();
        assert_eq!(shared.len(), 1, "{preview}");
        assert_eq!(shared[0]["otherCopies"][0]["id"], copy.0);

        let moved = s.execute("photo.trashFiles", &json!({"ids": [master.0]})).unwrap();
        assert_eq!(moved["trashed"], 0);
        assert_eq!(moved["removedRecords"], 0);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "KEEP");
        assert!(s.catalog.photo(master).is_some());
        assert_eq!(bin.trash_calls(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_alias_protects_the_shared_original() {
        let scratch = Scratch::new("symlink-alias");
        let bin = MockBin::new(scratch.path());
        let path = photo_file(&scratch, "real.jpg", "ALIAS");
        let alias = scratch.path().join("photos/alias.jpg");
        std::os::unix::fs::symlink(&path, &alias).unwrap();
        let mut s = session(Arc::clone(&bin));
        let master = add_photo(&mut s, 1, &path);
        let other = add_photo(&mut s, 2, &alias);

        let preview = s.execute("photo.trashFilesPreview", &json!({"ids": [master.0]})).unwrap();
        assert!(preview["eligible"].as_array().unwrap().is_empty(), "{preview}");
        let shared = preview["sharedWithOtherCopies"].as_array().unwrap();
        assert_eq!(shared.len(), 1, "{preview}");
        assert_eq!(shared[0]["otherCopies"][0]["id"], other.0);

        let moved = s.execute("photo.trashFiles", &json!({"ids": [master.0]})).unwrap();
        assert_eq!(moved["trashed"], 0);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "ALIAS");
        assert!(s.catalog.photo(master).is_some() && s.catalog.photo(other).is_some());
        assert_eq!(bin.trash_calls(), 0);
    }

    #[test]
    fn a_sidecar_trash_failure_keeps_the_catalog_record() {
        let scratch = Scratch::new("sidecar-fail");
        let mut mock = MockBin::new(scratch.path());
        Arc::get_mut(&mut mock).unwrap().fail_sidecar_trash = true;
        let bin = mock;
        let path = photo_file(&scratch, "with-sidecar.jpg", "PHOTO");
        let sidecar = scratch.path().join("photos/with-sidecar.xmp");
        std::fs::write(&sidecar, "<xmp/>").unwrap();
        let mut s = session(Arc::clone(&bin));
        let id = add_photo(&mut s, 1, &path);

        let moved = s.execute("photo.trashFiles", &json!({"ids": [id.0]})).unwrap();
        assert_eq!(moved["removedRecords"], 0, "{moved}");
        assert!(!moved["failed"].as_array().unwrap().is_empty(), "{moved}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "PHOTO");
        assert_eq!(std::fs::read_to_string(&sidecar).unwrap(), "<xmp/>");
        assert!(s.catalog.photo(id).is_some());
        assert!(s.undo.is_empty());
    }
}
