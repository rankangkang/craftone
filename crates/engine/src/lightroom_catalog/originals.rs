//! Copying present Lightroom originals and their XMP sidecars during catalog migration.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Value, json};

use super::{
    ApplyPrepared, CatalogImport, ImportIndex, LightroomImportOptions, Original, apply_prepared, error, identity, key, load_index, number,
    read_source, refuse_non_media, source_path, validate_for_job,
};

const MAX_INDEX_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CopyFailure {
    path: String,
    reason: String,
}

struct CopySummary {
    copied: usize,
    failed: Vec<CopyFailure>,
}

struct CopyApply<'a> {
    update_existing: bool,
    paths: Vec<String>,
    missing_sources: &'a HashSet<String>,
    index: &'a mut ImportIndex,
    archive_path: Option<PathBuf>,
}

/// Read the catalog, archive it, copy each present master original once (with sidecars), then apply
/// the catalog records at the verified destinations.
pub(super) fn import_copying(s: &mut crate::Session, path: &Path, options: &LightroomImportOptions) -> crate::Result<Value> {
    let destination = destination(s, options.destination.as_deref())?;
    let archive_dir = s.library.as_ref().filter(|library| library.on_disk).map(|library| library.dir.join("Interop"));
    if let Some(dir) = archive_dir.as_deref() {
        require_index_folder(dir).map_err(|e| crate::EngineError::Other(format!("cannot import into this library: {e}")))?;
    }
    let (cancel, total, done) = Default::default();
    let mut data = read_source(path, archive_dir.as_deref(), &cancel, &total, &done).map_err(error)?;
    validate_for_job(&data).map_err(error)?;
    let archive_path = stage_archive(archive_dir.as_deref(), &mut data)?;
    if !options.import_history {
        for photo in &mut data.photos {
            photo.history.clear();
        }
    }
    refuse_non_media(&mut data);
    let index_path = archive_dir.as_ref().map(|dir| dir.join("lightroom-index.json"));
    let mut index = load_index(index_path.as_deref())?;
    let reusable = reusable_copies(s, &data, &index, &destination);
    let copied = copy_originals(&mut data, &destination, &reusable);
    let (paths, missing_sources) = normal_inputs(&data);
    let context = CopyApply { update_existing: options.update_existing, paths, missing_sources: &missing_sources, index: &mut index, archive_path };
    let mut report = apply_copy_import(s, data, context)?;
    if let Some(report) = report.as_object_mut() {
        report.insert("copiedOriginals".into(), json!(copied.copied));
        report.insert("copyFailed".into(), json!(copied.failed));
        report.insert("cloudOnly".into(), json!(0));
    }
    if s.library.as_ref().is_some_and(|library| library.on_disk) {
        s.persist()?;
    }
    if let Some(path) = index_path {
        let bytes = serde_json::to_vec(&index).map_err(|e| error(e.to_string()))?;
        write_index(&path, &bytes)?;
    }
    Ok(report)
}

fn destination(s: &crate::Session, raw: Option<&str>) -> crate::Result<PathBuf> {
    if let Some(raw) = raw.map(str::trim).filter(|path| !path.is_empty()) {
        let path = PathBuf::from(raw);
        return Ok(if path.is_absolute() { path } else { crate::import::browse_spelling(&path).unwrap_or(path) });
    }
    s.library
        .as_ref()
        .filter(|library| library.on_disk)
        .map(|library| library.originals_dir())
        .ok_or_else(|| error("copyOriginals needs a destination when the library is in memory"))
}

fn reusable_copies(s: &crate::Session, data: &CatalogImport, index: &ImportIndex, destination: &Path) -> HashMap<i64, String> {
    let mut out = HashMap::new();
    for photo in data.photos.iter().filter(|photo| number(&photo.image, "masterImage") == 0 && photo.original_is_file()) {
        let Some(id) = index.photos.get(&identity(data, photo)).copied().map(lightcraft_catalog::PhotoId) else { continue };
        let Some(existing) = s.catalog.photo(id).and_then(|photo| source_path(photo)) else { continue };
        let existing = Path::new(existing);
        if existing.is_file()
            && crate::import_move::inside(existing, destination)
            && crate::import_move::same_bytes(Path::new(&photo.path), existing).unwrap_or(false)
        {
            out.insert(photo.source_id, existing.to_string_lossy().to_string());
        }
    }
    out
}

fn copy_originals(data: &mut CatalogImport, destination: &Path, reusable: &HashMap<i64, String>) -> CopySummary {
    let mut copied = HashMap::<String, Result<String, String>>::new();
    let mut masters = HashMap::<i64, (String, Original)>::new();
    let mut failures = Vec::new();
    let mut count = 0usize;
    for photo in data.photos.iter_mut().filter(|photo| number(&photo.image, "masterImage") == 0) {
        if matches!(&photo.original, Original::Refused(_)) || !photo.original_is_file() {
            masters.insert(photo.source_id, (photo.path.clone(), photo.original.clone()));
            continue;
        }
        if let Some(path) = reusable.get(&photo.source_id) {
            photo.path = path.clone();
            photo.original = Original::Local;
            masters.insert(photo.source_id, (photo.path.clone(), photo.original.clone()));
            continue;
        }
        let normalized = normalized_source(&photo.path);
        let result = match copied.get(&normalized) {
            Some(result) => result.clone(),
            None => {
                let result = copy_one(Path::new(&photo.path), destination);
                match &result {
                    Ok(_) => count += 1,
                    Err(reason) => failures.push(CopyFailure { path: photo.path.clone(), reason: reason.clone() }),
                }
                copied.insert(normalized, result.clone());
                result
            }
        };
        match result {
            Ok(path) => {
                photo.path = path;
                photo.original = Original::Local;
            }
            Err(reason) => {
                // Do not fall back to an in-place reference: removing the source drive would
                // silently break the imported photo.
                photo.original = Original::Refused(format!("could not copy original: {reason}"));
            }
        }
        masters.insert(photo.source_id, (photo.path.clone(), photo.original.clone()));
    }
    for photo in data.photos.iter_mut().filter(|photo| number(&photo.image, "masterImage") != 0) {
        if let Some((path, original)) = masters.get(&number(&photo.image, "masterImage")) {
            photo.path = path.clone();
            photo.original = original.clone();
        }
    }
    CopySummary { copied: count, failed: failures }
}

fn copy_one(source: &Path, destination: &Path) -> Result<String, String> {
    let name = source.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_else(|| "photo".into());
    let main = crate::import_move::copy_new(source, destination, &name, None)?;
    let mut created = vec![main.clone()];
    for (sidecar, stem_named) in crate::import_move::sidecars_of(source) {
        let target = sidecar_name(&main, &sidecar, stem_named);
        let target_path = destination.join(&target);
        if target_path.exists() {
            if crate::import_move::same_bytes(&sidecar, &target_path).unwrap_or(false) {
                continue;
            }
            let reason = format!("a different XMP sidecar is already at {}", target_path.display());
            return Err(remove_copies(created, reason));
        }
        match crate::import_move::copy_new(&sidecar, destination, &target, None) {
            Ok(path) if path == target_path => created.push(path),
            Ok(path) => {
                let _ = std::fs::remove_file(&path);
                let reason = format!("another XMP sidecar appeared at {}", target_path.display());
                return Err(remove_copies(created, reason));
            }
            Err(reason) => {
                return Err(remove_copies(created, reason));
            }
        }
    }
    Ok(main.to_string_lossy().to_string())
}

fn remove_copies(paths: Vec<PathBuf>, reason: String) -> String {
    let mut cleanup = Vec::new();
    for path in paths {
        if let Err(e) = std::fs::remove_file(&path) {
            cleanup.push(format!("{}: {e}", path.display()));
        }
    }
    if cleanup.is_empty() { reason } else { format!("{reason}; could not remove copied file(s): {}", cleanup.join("; ")) }
}

fn sidecar_name(main: &Path, sidecar: &Path, stem_named: bool) -> String {
    let extension = sidecar.extension().and_then(|extension| extension.to_str()).unwrap_or("xmp");
    if stem_named {
        let stem = main.file_stem().and_then(|stem| stem.to_str()).unwrap_or("photo");
        format!("{stem}.{extension}")
    } else {
        let name = main.file_name().and_then(|name| name.to_str()).unwrap_or("photo");
        format!("{name}.{extension}")
    }
}

fn normalized_source(path: &str) -> String {
    let normalized = path.replace('\\', "/");
    crate::import_move::compare_key(Path::new(&normalized)).to_string_lossy().replace('\\', "/")
}

fn normal_inputs(data: &CatalogImport) -> (Vec<String>, HashSet<String>) {
    let mut paths = Vec::new();
    let mut missing = HashSet::new();
    let mut seen = HashSet::new();
    for photo in &data.photos {
        if number(&photo.image, "masterImage") != 0 {
            continue;
        }
        let source_key = key(&photo.path);
        if !seen.insert(source_key.clone()) {
            continue;
        }
        if photo.original_is_file() {
            paths.push(photo.path.clone());
        } else {
            missing.insert(source_key);
        }
    }
    (paths, missing)
}

fn apply_copy_import(s: &mut crate::Session, data: CatalogImport, context: CopyApply<'_>) -> crate::Result<Value> {
    let CopyApply { update_existing, paths, missing_sources, index, archive_path } = context;
    if s.depth > 0 {
        s.skip_auto_write = true;
    }
    let before = s.before_step();
    let undo0 = s.undo.len();
    let options = crate::import::ImportOptions {
        mode: crate::import::ImportMode::Add,
        on_deleted: crate::import::OnDeleted::Skip,
        read_duplicates: true,
        ..Default::default()
    };
    let files = match crate::import::import_with(s, &paths, &options) {
        Ok(files) => files,
        Err(e) => {
            s.step_kept(before);
            return Err(e);
        }
    };
    let file_step = s.committed_step(&before);
    let applied = match apply_prepared(s, data, ApplyPrepared { update_existing, files, index, archive_path, missing_sources, undo0 }) {
        Ok(applied) => {
            s.step_kept(before);
            applied
        }
        Err(e) => {
            let Some(step) = file_step else {
                s.step_kept(before);
                return Err(e);
            };
            return Err(match s.take_back(step, before) {
                Ok(()) => e,
                Err(back) => crate::EngineError::Other(format!("{e}; the photos it added could not be taken back: {back}")),
            });
        }
    };
    Ok(applied.report)
}

fn stage_archive(archive_dir: Option<&Path>, data: &mut CatalogImport) -> crate::Result<Option<PathBuf>> {
    use crate::lightroom_archive::{Kept, MAX_ARCHIVE_BYTES};
    let Some(dir) = archive_dir else { return Ok(None) };
    let limit = MAX_ARCHIVE_BYTES >> 20;
    let saved = |data: &mut CatalogImport, stored: crate::lightroom_archive::Stored| {
        if let Some(problem) = stored.cleanup_failed {
            data.warnings.insert(
                0,
                format!("Lightroom source archive saved as {}, but cleaning up {} failed: {problem}", stored.path.display(), dir.display()),
            );
        }
        Some(stored.path)
    };
    Ok(match crate::lightroom_archive::store_best_effort(dir, data) {
        Ok(Kept::All(stored)) => saved(data, stored),
        Ok(Kept::WithoutSettings(stored)) => {
            let path = saved(data, stored);
            data.warnings.insert(0, format!("Lightroom source archive exceeded {limit} MiB; archived without history-step and snapshot settings"));
            path
        }
        Ok(Kept::Nothing) => {
            data.warnings.insert(0, format!("Lightroom source archive exceeded {limit} MiB; archive skipped"));
            None
        }
        Err(e) => {
            data.warnings.insert(0, format!("Lightroom source archive not saved in {}: {e}; archive skipped", dir.display()));
            None
        }
    })
}

fn require_index_folder(dir: &Path) -> Result<(), String> {
    if let Err(e) = std::fs::symlink_metadata(dir) {
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err(format!("cannot read {}: {e}", dir.display()));
        }
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot create the folder {}: {e}", dir.display()))?;
    }
    crate::lightroom_archive::require_real_directory(dir)?;
    let unwritable = |e: std::io::Error| format!("the Lightroom import index can't be written in {} ({e}); make the folder writable", dir.display());
    let pid = std::process::id();
    for slot in 0..64 {
        let probe = dir.join(format!(".lightroom-index-probe-{pid}-{slot}.tmp"));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&probe) {
            Ok(file) => {
                drop(file);
                return std::fs::remove_file(&probe).map_err(unwritable);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(unwritable(e)),
        }
    }
    Err(format!("no free name to check that {} is writable", dir.display()))
}

fn write_index(path: &Path, bytes: &[u8]) -> crate::Result<()> {
    let failed = |e: &dyn std::fmt::Display| crate::EngineError::Other(format!("could not write the Lightroom import index {}: {e}", path.display()));
    if bytes.len() > MAX_INDEX_BYTES {
        return Err(failed(&"it exceeds 16 MiB"));
    }
    if let Some(dir) = path.parent() {
        crate::lightroom_archive::require_real_directory(dir).map_err(|e| failed(&e))?;
    }
    lightcraft_catalog::safe_file::write_atomic(path, bytes).map_err(|e| failed(&e))
}
