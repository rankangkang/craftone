//! Restore only a verified settings and catalog backup to a new library.
//! File names in a manifest are untrusted. No original paths in a restored catalog are followed.
use super::{Archive, ArchiveReport, Entry, Manifest, PrefsFile, Result, Stage, TaskHandle, check, regular, transfer, utf8, write_checked};
use lightcraft_catalog::journal::{LOG, SNAPSHOT};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Read},
    path::Path,
};

const PAYLOAD: &str = "catalog.backup";
const REQUIRED: [&str; 4] = [PAYLOAD, "prefs.json", "presets.json", "view.json"];

pub(super) fn seal(dir: &Path, entries: &mut BTreeMap<String, Entry>) -> Result<()> {
    let snapshot = entries.remove(SNAPSHOT).ok_or_else(|| io::Error::other("No snapshot to back up"))?;
    fs::rename(dir.join(SNAPSHOT), dir.join(PAYLOAD))?;
    entries.insert(PAYLOAD.into(), snapshot);
    if let Some(log) = entries.remove(LOG) {
        if log.size != 0 {
            return Err(io::Error::other("The snapshot still has pending changes"));
        }
        fs::remove_file(dir.join(LOG))?;
    }
    Ok(())
}

fn component(name: &str) -> Result<&str> {
    if name.is_empty() || name.contains(['/', '\\', ':', '\0']) || name.ends_with(['.', ' ']) || Path::new(name).file_name().is_none() {
        return Err(io::Error::other("Invalid backup file name"));
    }
    Ok(name)
}

fn profile(name: &str) -> Result<&str> {
    let name = component(name)?;
    if !Path::new(name).extension().is_some_and(|ext| ext.eq_ignore_ascii_case("cube") || ext.eq_ignore_ascii_case("dcp")) {
        return Err(io::Error::other("Invalid profile in library backup"));
    }
    Ok(name)
}

fn manifest_at(dir: &Path) -> Result<Manifest> {
    let reader = regular(&dir.join("manifest.json"))?;
    if reader.metadata()?.len() > 16 * 1024 * 1024 {
        return Err(io::Error::other("Backup manifest is too large"));
    }
    let manifest: Manifest = serde_json::from_reader(reader.take(16 * 1024 * 1024))?;
    if manifest.format != "lightcraft-backup-v1" || REQUIRED.iter().any(|file| !manifest.files.contains_key(*file)) {
        return Err(io::Error::other("Choose a complete desktop library backup"));
    }
    for name in manifest.files.keys().filter(|n| !REQUIRED.contains(&n.as_str())) {
        let file = name.strip_prefix("Profiles/").ok_or_else(|| io::Error::other("Unexpected file in backup manifest"))?;
        profile(file)?;
        if !fs::symlink_metadata(dir.join("Profiles"))?.is_dir() {
            return Err(io::Error::other("Invalid backup profiles folder"));
        }
    }
    Ok(manifest)
}

fn relocate_profiles(prefs: &mut PrefsFile, manifest: &Manifest, destination: &Path) -> Result<()> {
    let mut used = BTreeSet::new();
    for file in prefs.lut_profiles.iter_mut().map(|p| &mut p.file).chain(prefs.dcp_profiles.iter_mut().map(|p| &mut p.file)) {
        let name = profile(file.rsplit(['/', '\\']).next().unwrap_or_default())?;
        let entry = format!("Profiles/{name}");
        if !manifest.files.contains_key(&entry) {
            return Err(io::Error::other("Backup is missing an imported color profile"));
        }
        *file = utf8(&destination.join(&entry))?.to_owned();
        used.insert(entry);
    }
    if used.len() + REQUIRED.len() != manifest.files.len() {
        return Err(io::Error::other("Backup contains unreferenced profiles"));
    }
    Ok(())
}

pub fn restore(backup: &Path, parent: &Path, task: &TaskHandle) -> Result<ArchiveReport> {
    check(task)?;
    let source = backup.canonicalize()?;
    if parent.canonicalize()?.starts_with(&source) {
        return Err(io::Error::other("Choose a destination outside the backup"));
    }
    let manifest = manifest_at(&source)?;
    let mut stage = Stage::new(parent, "Restored", "Library")?;
    let dir = stage.work.path();
    let total = manifest.files.len();
    task.progress(0, total as u64);
    for (index, (name, entry)) in manifest.files.iter().enumerate() {
        check(task)?;
        stage.work.check()?;
        task.detail(name);
        let to = dir.join(if name == PAYLOAD { SNAPSHOT } else { name.as_str() });
        if name.starts_with("Profiles/") {
            fs::create_dir_all(dir.join("Profiles"))?;
        }
        let path = source.join(name);
        if fs::symlink_metadata(&path)?.len() != entry.size || &transfer(&path, &to, task)? != entry {
            return Err(io::Error::other(format!("Backup verification failed for {name}")));
        }
        task.progress(index as u64 + 1, total as u64);
    }
    let mut verified = Archive::from_disk(dir)?;
    relocate_profiles(&mut verified.prefs, &manifest, &stage.destination)?;
    let prefs = dir.join("prefs.json");
    fs::remove_file(&prefs)?;
    write_checked(&prefs, &serde_json::to_vec_pretty(&verified.prefs)?, task)?;
    stage.publish(task)?;
    Ok(ArchiveReport {
        path: stage.destination.clone(),
        originals: 0,
        attachments: total - REQUIRED.len(),
        bytes: manifest.files.values().map(|v| v.size).sum(),
        local_records: verified.catalog.photos().filter(|p| p.local).count(),
    })
}
