//! A point-in-time library copy. Only the copy receives new paths. Keep unpublished work
//! under an exclusively created folder and verify every file before exposing a library.
use super::{PrefsFile, Session};
use crate::activity::TaskHandle;
use lightcraft_catalog::{
    Catalog, FsStore, Journal, Op, OpenedFolder, Source,
    journal::{LOG, SNAPSHOT},
};
use lightcraft_preview::{Hash128, Hasher128};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

type Result<T> = io::Result<T>;

pub struct Archive {
    catalog: Catalog,
    prefs: PrefsFile,
    presets: String,
    view: Vec<u8>,
    library: PathBuf,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveReport {
    pub path: PathBuf,
    pub originals: usize,
    pub attachments: usize,
    pub bytes: u64,
    pub local_records: usize,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Entry {
    size: u64,
    digest: String,
}

fn check(task: &TaskHandle) -> Result<()> {
    if task.is_cancelled() {
        return Err(io::Error::other("Library copy cancelled"));
    }
    Ok(())
}

fn regular(path: &Path) -> Result<File> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(io::Error::other(format!("Expected a regular file at {}", path.display())));
    }
    let file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("The file changed during copying"));
    }
    Ok(file)
}

fn stream(source: &Path, mut out: impl Write, task: &TaskHandle) -> Result<Entry> {
    let mut input = regular(source)?;
    let before = input.metadata()?;
    let mut remaining = before.len();
    let mut digest = Hasher128::new();
    let mut buffer = vec![0; 256 * 1024];
    while remaining > 0 {
        check(task)?;
        let len = remaining.min(buffer.len() as u64) as usize;
        let chunk = &mut buffer[..len];
        input.read_exact(chunk)?;
        out.write_all(chunk)?;
        digest.update(chunk);
        remaining -= len as u64;
    }
    let after = input.metadata()?;
    if before.len() != after.len() || before.modified().ok() != after.modified().ok() {
        return Err(io::Error::other("Source changed while copying"));
    }
    Ok(Entry { size: before.len(), digest: digest.finish().to_string() })
}

fn transfer(source: &Path, to: &Path, task: &TaskHandle) -> Result<Entry> {
    let mut output = File::create_new(to)?;
    let original = stream(source, &mut output, task).map_err(|e| io::Error::other(format!("{} — {e}", source.display())))?;
    output.sync_all()?;
    drop(output);
    if original != stream(to, io::sink(), task)? {
        return Err(io::Error::other(format!("Verification failed for {}", source.display())));
    }
    Ok(original)
}

fn write_checked(path: &Path, data: &[u8], task: &TaskHandle) -> Result<Entry> {
    let mut f = File::create_new(path)?;
    f.write_all(data)?;
    f.sync_all()?;
    drop(f);
    let entry = stream(path, io::sink(), task)?;
    if entry.size != data.len() as u64 || entry.digest != Hasher128::new().update(data).finish().to_string() {
        return Err(io::Error::other("Settings verification failed"));
    }
    Ok(entry)
}

fn utf8(path: &Path) -> Result<&str> {
    path.to_str().ok_or_else(|| io::Error::other("The library path is not valid Unicode"))
}

struct Stage {
    root: OpenedFolder,
    work: OpenedFolder,
    destination: PathBuf,
    published: bool,
}

impl Stage {
    fn new(parent: &Path, label: &str, leaf: &str) -> Result<Self> {
        let parent = parent.canonicalize()?;
        let stamp = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).format("%Y%m%d-%H%M%S-%f").to_string();
        let root = parent.join(format!("LightCraft {label} {stamp}"));
        utf8(&root)?;
        fs::create_dir(&root)?;
        let work = root.join(".incomplete");
        fs::create_dir(&work)?;
        Ok(Self { root: OpenedFolder::at(&root)?, work: OpenedFolder::at(&work)?, destination: root.join(leaf), published: false })
    }
    fn publish(&mut self, task: &TaskHandle) -> Result<()> {
        self.root.check()?;
        self.work.check()?;
        check(task)?;
        if self.destination.try_exists()? {
            return Err(io::Error::other("The library destination already exists"));
        }
        task.set_cancellable(false);
        fs::rename(self.work.path(), &self.destination)?;
        self.published = true;
        Ok(())
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        if !self.published && self.root.check().is_ok() && self.work.check().is_ok() {
            let _ = fs::remove_dir_all(self.work.path());
            let _ = fs::remove_dir(self.root.path());
        }
    }
}

struct Item {
    source: PathBuf,
    expected: Option<Hash128>,
    size: Option<u64>,
    original: bool,
}

#[derive(Default)]
struct Files {
    items: BTreeMap<PathBuf, Item>,
}

impl Files {
    fn add(&mut self, name: PathBuf, item: Item) -> Result<()> {
        if let Some(existing) = self.items.get(&name) {
            if existing.source != item.source
                || existing.original != item.original
                || existing.expected.zip(item.expected).is_some_and(|(a, b)| a != b)
            {
                return Err(io::Error::other(format!("Conflicting files for {}", name.display())));
            }
        } else {
            self.items.insert(name, item);
        }
        Ok(())
    }

    fn sidecars(&mut self, folder: &Path, relative: &Path, names: &BTreeSet<String>, task: &TaskHandle) -> Result<()> {
        for entry in fs::read_dir(folder)? {
            check(task)?;
            let path = entry?.path();
            if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("xmp")) {
                continue;
            }
            if let Some(stem) = path.file_stem().and_then(|n| n.to_str())
                && names.contains(stem)
                && let Some(name) = path.file_name()
            {
                self.add(relative.join(name), Item { source: path, expected: None, size: None, original: false })?;
            }
        }
        Ok(())
    }

    fn originals(&mut self, catalog: &mut Catalog, destination: &Path, task: &TaskHandle) -> Result<()> {
        let mut folders: BTreeMap<PathBuf, (PathBuf, BTreeSet<String>)> = BTreeMap::new();
        let mut ops = Vec::new();
        for photo in catalog.photos().filter(|p| !p.local) {
            check(task)?;
            let Source::File { path } = &photo.source else { continue };
            let file = Path::new(path);
            let parent = file.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
            let name = file.file_name().ok_or_else(|| io::Error::other("Original has no file name"))?;
            let next = folders.len() + 1;
            let (relative, names) =
                folders.entry(parent.to_owned()).or_insert_with(|| (PathBuf::from("Originals").join(format!("{next:06}")), BTreeSet::new()));
            names.insert(utf8(Path::new(name))?.to_owned());
            if let Some(stem) = file.file_stem().and_then(|s| s.to_str()) {
                names.insert(stem.to_owned());
            }
            let to = relative.join(name);
            let expected = crate::cmd::missing::stored_hash(photo).and_then(Hash128::parse);
            self.add(to.clone(), Item { source: file.into(), expected, size: (photo.file_size > 0).then_some(photo.file_size), original: true })?;
            ops.push(Op::SetFile {
                id: photo.id,
                file_name: photo.file_name.clone(),
                source: Source::File { path: utf8(&destination.join(to))?.into() },
            });
        }
        for (parent, (relative, names)) in folders {
            self.sidecars(&parent, &relative, &names, task)?;
            if let Some(label) = catalog.folder_color_label(utf8(&parent)?) {
                ops.push(catalog.folder_label_op(utf8(&destination.join(relative))?, Some(label)));
            }
        }
        catalog.apply(Op::Batch { ops }).map_err(io::Error::other)?;
        Ok(())
    }

    fn profiles(&mut self, prefs: &mut PrefsFile, destination: &Path) -> Result<()> {
        for file in prefs.lut_profiles.iter_mut().map(|p| &mut p.file).chain(prefs.dcp_profiles.iter_mut().map(|p| &mut p.file)) {
            let source = PathBuf::from(&*file);
            let name = source.file_name().ok_or_else(|| io::Error::other("Missing profile file name"))?;
            let to = PathBuf::from("Profiles").join(name);
            self.add(to.clone(), Item { source, expected: None, size: None, original: false })?;
            *file = utf8(&destination.join(to))?.to_owned();
        }
        Ok(())
    }

    fn copy(self, stage: &Stage, task: &TaskHandle) -> Result<BTreeMap<String, Entry>> {
        let total = self.items.len() as u64;
        let mut entries = BTreeMap::new();
        task.progress(0, total);
        for (i, (relative, item)) in self.items.into_iter().enumerate() {
            check(task)?;
            stage.work.check()?;
            let path = stage.work.path().join(&relative);
            if let Some(folder) = path.parent() {
                fs::create_dir_all(folder)?;
            }
            task.detail(relative.file_name().and_then(|s| s.to_str()).unwrap_or_default());
            let entry = transfer(&item.source, &path, task)?;
            if item.expected.is_some_and(|hash| hash.to_string() != entry.digest) || item.size.is_some_and(|size| size != entry.size) {
                return Err(io::Error::other(format!("Original changed since import. Review {}", item.source.display())));
            }
            entries.insert(utf8(&relative)?.replace(std::path::MAIN_SEPARATOR, "/"), entry);
            task.progress(i as u64 + 1, total);
        }
        Ok(entries)
    }
}

fn save_catalog(catalog: &Catalog, dir: &Path, task: &TaskHandle, entries: &mut BTreeMap<String, Entry>) -> Result<()> {
    check(task)?;
    let (mut journal, _, _) = Journal::open(Box::new(FsStore::open(dir)?)).map_err(io::Error::other)?;
    journal.snapshot(catalog).map_err(io::Error::other)?;
    drop(journal);
    let (_, reopened, report) = Journal::open(Box::new(FsStore::open(dir)?)).map_err(io::Error::other)?;
    if report.created
        || report.failed != 0
        || !report.repaired.is_empty()
        || reopened.len() != catalog.len()
        || catalog.photos().any(|p| reopened.photo(p.id).is_none_or(|q| q.source != p.source || q.history.len() != p.history.len()))
    {
        return Err(io::Error::other("The copied catalog could not be verified"));
    }
    for name in [SNAPSHOT, LOG] {
        let path = dir.join(name);
        if name == LOG && !path.try_exists()? {
            continue;
        }
        entries.insert(name.into(), stream(&path, io::sink(), task)?);
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    format: String,
    files: BTreeMap<String, Entry>,
}

impl Archive {
    /// Replay a closed library in memory. Upgrades or repairs must never rewrite the source
    /// just because the CLI was asked for a copy.
    pub fn from_disk(dir: &Path) -> Result<Self> {
        use lightcraft_catalog::{MemStore, Store};
        let dir = dir.canonicalize()?;
        if !super::library_state(&dir)? {
            return Err(io::Error::other("Choose an existing LightCraft library"));
        }
        let mut store = FsStore::open(&dir)?;
        let _lock = super::lock_in(&dir, store.folder()).map_err(io::Error::other)?;
        let mem = MemStore::new();
        for name in [SNAPSHOT, LOG] {
            if let Some(data) = store.read(name)? {
                mem.set(name, data);
            }
        }
        let (_, catalog, report) = Journal::open(Box::new(mem)).map_err(io::Error::other)?;
        if report.created
            || report.failed > 0
            || !report.repaired.is_empty()
            || report.damaged.is_some()
            || report.torn_bytes > 0
            || report.torn_fragments > 0
        {
            return Err(io::Error::other("Open the source library and review its recovery report first"));
        }
        let prefs = store.read("prefs.json")?.map(|b| serde_json::from_slice(&b)).transpose()?.unwrap_or_default();
        let presets = store.read("presets.json")?.unwrap_or_else(|| b"{}".to_vec());
        let _: super::PresetsFile = serde_json::from_slice(&presets)?;
        let view = store.read("view.json")?.unwrap_or_else(|| b"{}".to_vec());
        let _: super::ViewFile = serde_json::from_slice(&view)?;
        store.folder().check()?;
        Ok(Self { catalog, prefs, presets: String::from_utf8(presets).map_err(io::Error::other)?, view, library: dir })
    }

    /// Capture the current catalog, including changes that haven't reached the log yet.
    pub fn capture(s: &Session) -> Result<Self> {
        let lib = s.library.as_ref().filter(|l| l.on_disk).ok_or_else(|| io::Error::other("Open a desktop library first"))?;
        if !lib.blocked.is_empty() {
            return Err(io::Error::other("Resolve unreadable library settings before making a copy"));
        }
        let presets = super::presets_json(s);
        let view = s.view_json();
        if presets.is_empty() || view.is_empty() {
            return Err(io::Error::other("Unable to serialize library settings"));
        }
        Ok(Self { catalog: s.catalog.clone(), prefs: s.prefs_file(), presets, view, library: lib.dir.clone() })
    }

    /// An independent, immediately editable library.
    pub fn run(self, parent: &Path, task: &TaskHandle) -> Result<ArchiveReport> {
        self.write(parent, task, true)
    }

    /// The catalog and its settings only. External originals may be offline.
    pub fn backup(self, parent: &Path, task: &TaskHandle) -> Result<ArchiveReport> {
        self.write(parent, task, false)
    }

    fn write(mut self, parent: &Path, task: &TaskHandle, with_originals: bool) -> Result<ArchiveReport> {
        check(task)?;
        if parent.canonicalize()?.starts_with(self.library.canonicalize()?) {
            return Err(io::Error::other("Choose a destination outside the current library"));
        }
        let (label, leaf, format) =
            if with_originals { ("Archive", "Library", "lightcraft-archive-v1") } else { ("Backup", "Backup", "lightcraft-backup-v1") };
        let mut stage = Stage::new(parent, label, leaf)?;
        let mut files = Files::default();
        if with_originals {
            files.originals(&mut self.catalog, &stage.destination, task)?;
            self.prefs.smart_previews_dir = None;
            let mut view: super::ViewFile = serde_json::from_slice(&self.view)?;
            if matches!(view.source, crate::LibrarySource::Folder | crate::LibrarySource::LibraryFolder) {
                view.source = crate::LibrarySource::All;
                view.library_folder = None;
                view.browse = None;
                self.view = serde_json::to_vec_pretty(&view)?;
            }
        }
        files.profiles(&mut self.prefs, &stage.destination)?;
        let originals = files.items.values().filter(|item| item.original).count();
        let attachments = files.items.len() - originals;
        let mut entries = files.copy(&stage, task)?;
        stage.work.check()?;
        let dir = stage.work.path();
        let prefs = serde_json::to_vec_pretty(&self.prefs)?;
        for (name, bytes) in [("prefs.json", prefs.as_slice()), ("presets.json", self.presets.as_bytes()), ("view.json", &self.view)] {
            entries.insert(name.into(), write_checked(&dir.join(name), bytes, task)?);
        }
        save_catalog(&self.catalog, dir, task, &mut entries)?;
        if !with_originals {
            restore::seal(dir, &mut entries)?;
        }
        let bytes = entries.values().map(|e| e.size).sum();
        let manifest = Manifest { format: format.into(), files: entries };
        write_checked(&dir.join("manifest.json"), &serde_json::to_vec_pretty(&manifest)?, task)?;
        stage.publish(task)?;
        Ok(ArchiveReport {
            path: stage.destination.clone(),
            originals,
            attachments,
            bytes,
            local_records: self.catalog.photos().filter(|p| p.local).count(),
        })
    }
}

mod restore;
pub use restore::restore;

#[cfg(test)]
mod tests;
