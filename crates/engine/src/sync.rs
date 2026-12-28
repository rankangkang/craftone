//! Synchronize Folder: bring a folder of the library up to date with what is on disk, as
//! Lightroom Classic's Synchronize Folder does.
//!
//! A [scan](scan_with) compares the folder (and the folders inside it) with the library and finds
//! these kinds of change, touching nothing:
//!
//! - **new** files: supported files the library doesn't have, by path or by content (the import
//!   scan's duplicate rules, [`crate::import::scan_with`]);
//! - **missing** photos: library photos in the folder whose file is gone (the Missing Photos rule,
//!   [`lightcraft_catalog::Photo::library_file`]);
//! - **changed** originals: photos whose file at its catalog path has a different byte length or
//!   modification time;
//! - **metadata** updates: photos whose XMP sidecar file was saved after the photo came into the
//!   library or was last edited here, and says something the library doesn't (rating, flag,
//!   label, metadata, capture time or develop settings). Reading one makes the sidecar win, as
//!   Read Metadata from File does. Embedded XMP in a raw is not a sidecar and is not looked at.
//! - **restorable** removed versions: photos in Recently Deleted whose original file is still in
//!   the folder on disk.
//!
//! [`synchronize`] then imports the new files (in place), reloads changed originals, relinks the
//! moved photos, moves the missing photos to Recently Deleted, restores the removed versions and
//! reads the metadata updates — each only when chosen — as one undo step. It runs in halves
//! ([`SyncJob`]) so that, in the app, every file it reads is read on a worker thread and only the
//! catalog changes happen on the UI thread — with what every command does after them there: the
//! library's durable save and, with XMP auto-write on, the sidecars of the photos whose metadata
//! was read.
//!
//! The scan runs without the session ([`SyncInput`] + [`scan_with`]), so the app can run it on a
//! worker thread: a folder on a sleeping network share must never stall a frame.
//!
//! Limits of telling an update from a sidecar that is merely older:
//! - a sidecar the library itself wrote (auto-write on) agrees with it and is never an update;
//! - the library records when a photo came in and when its develop settings last changed, not
//!   when its rating, flag, label or metadata did: a sidecar another app saved, followed by such
//!   a change made here (with auto-write off), is listed as an update, and reading it puts the
//!   older value back. Reading updates is therefore never the default;
//! - times are compared as the clock the session runs with; headless sessions (CLI, MCP) start
//!   with a fixed clock, so their own times say little;
//! - a sidecar is found as Read Metadata from File finds it, including the other naming
//!   scheme's file (`IMG_1.xmp` for `IMG_1.JPG` beside `IMG_1.CR3`).
//! - Convert to DNG records the new file's length but keeps the raw's recorded time, so DNG
//!   originals are checked by byte length only.
//!
//! The walk for new files stops at the import's limits on depth and entries (logged), or when the
//! scan is cancelled.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lightcraft_catalog::{Catalog, Filter, Op, Photo, PhotoId, Sort, Source};
use serde::{Deserialize, Serialize};

use crate::import::{ImportCandidate, ImportMode, ImportOptions, ScanInput, ScanProgress};
use crate::media::ProbeInfo;
use crate::sidecar::{SidecarLookup, SidecarNaming};
use crate::{EngineError, Result, Session};

/// How much to check at a path already in the library. Both modes probe new
/// files so duplicate detection, relinking and unreadable files work alike.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SyncMode {
    #[default]
    Full,
    Fast,
}

/// The largest XMP sidecar read when looking for metadata updates; a bigger one is skipped.
const MAX_SIDECAR_BYTES: u64 = 16 * 1024 * 1024;

/// How far a scan is: the folders and files listed so far (the walk, which comes first and on a
/// network share can take minutes), the folder's files probed ([`ScanProgress`], whose `cancel`
/// stops the whole scan, walk included) and the library's photos checked.
#[derive(Default)]
pub struct SyncProgress {
    pub files: ScanProgress,
    pub checked: std::sync::atomic::AtomicUsize,
    pub to_check: std::sync::atomic::AtomicUsize,
    /// Folders and files (photos or not) the walk has listed.
    pub folders_listed: std::sync::atomic::AtomicUsize,
    pub files_listed: std::sync::atomic::AtomicUsize,
    /// The walk is over (or there was nothing to walk).
    pub listed: std::sync::atomic::AtomicBool,
}

impl SyncProgress {
    /// (done, of how many), both halves together.
    pub fn counts(&self) -> (usize, usize) {
        use std::sync::atomic::Ordering::Relaxed;
        let done = self.files.done.load(Relaxed).saturating_add(self.checked.load(Relaxed));
        (done, self.files.total.load(Relaxed).saturating_add(self.to_check.load(Relaxed)))
    }

    /// While a scan lists the folder (before any file can be checked): the folders and files
    /// listed so far. `None` once the listing is over.
    pub fn listing(&self) -> Option<(usize, usize)> {
        use std::sync::atomic::Ordering::{Acquire, Relaxed};
        // (Acquire pairs with the Release store of `listed`: once the listing is seen to be
        // over, so is what was stored before it, and the counts that follow are the final ones)
        (!self.listed.load(Acquire)).then(|| (self.folders_listed.load(Relaxed), self.files_listed.load(Relaxed)))
    }
}

/// What a scan of a folder needs, taken from the session so it can run on a worker thread.
pub struct SyncInput {
    folder: String,
    scan: ScanInput,
    /// The library's photos in the folder.
    ids: Vec<PhotoId>,
    /// The folder's photos in Recently Deleted, checked for originals still in the folder.
    trashed: Vec<Arc<Photo>>,
    /// How the library names sidecars; how each photo's is named is worked out by the scan (a
    /// pass over the library, which the session's thread does not wait for).
    naming: SidecarNaming,
    /// How the library reads face regions that don't say how the photo was turned.
    region_frame: lightcraft_meta::RegionFrame,
    /// The library as it is now (the one the scan looks files up in): for those photos, their
    /// sidecars' names and the colour label names a sidecar may use.
    labels: Arc<Catalog>,
    /// [`Session::detector_region_edits`] of the folder's photos when the scan began.
    detector_edits: HashMap<PhotoId, u64>,
}

/// What changed in a folder since it came into the library.
#[derive(Clone, Debug, Default, Serialize)]
pub struct FolderChanges {
    /// The folder, as asked for.
    pub path: String,
    pub mode: SyncMode,
    /// In Fast mode, originals with a sidecar in the listing. This does not
    /// imply the sidecar is newer, readable or different from the library.
    pub sidecars: usize,
    /// Files to import.
    pub new: Vec<ImportCandidate>,
    /// Files whose content the library already has (under another path).
    pub duplicates: usize,
    /// Supported files that couldn't be read.
    pub unreadable: Vec<ImportCandidate>,
    /// Photos whose file is gone.
    pub missing: Vec<FolderPhoto>,
    /// Originals present at their catalog path whose file changed on disk.
    pub changed: Vec<FolderPhoto>,
    /// Recently Deleted photos whose original file is still in the folder on disk.
    pub restorable: Vec<FolderPhoto>,
    /// Photos whose sidecar has news.
    pub metadata: Vec<FolderPhoto>,
    /// Photos whose file was renamed or moved within the folder (found by its content).
    pub moved: Vec<FolderMoved>,
    /// The folder itself is not there (moved or renamed whole, or on a disk that isn't
    /// connected): nothing else is reported, rather than every photo as missing.
    pub offline: bool,
    /// The probes of the new files, kept for the import that follows.
    #[serde(skip)]
    probes: HashMap<String, ProbeInfo>,
    /// The folder's photos as the scan saw them: the scan is current while they are the same
    /// records (any change to one replaces it in the catalog).
    ///
    /// Detector-made regions are left out of that comparison, so background detection keeps the scan current; but a
    /// change to them through an undo step (a user's resize or removal, Detect Faces, an undo or a redo) does not:
    /// `detector_edits` is [`Session::detector_region_edits`] of the scanned photos when the scan began, and the
    /// scan is current only while they are still that (edits to other photos don't matter).
    #[serde(skip)]
    seen: Vec<Arc<Photo>>,
    #[serde(skip)]
    detector_edits: HashMap<PhotoId, u64>,
}

/// A photo of the folder and its file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FolderPhoto {
    pub id: u64,
    pub path: String,
}

/// A photo whose file is now somewhere else in the folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FolderMoved {
    pub id: u64,
    pub from: String,
    pub to: String,
}

/// What [`synchronize`] does with the changes found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SyncChoice {
    pub import_new: bool,
    pub relink_moved: bool,
    pub remove_missing: bool,
    pub read_metadata: bool,
    pub reload_changed: bool,
    pub restore_removed: bool,
}

impl Default for SyncChoice {
    /// Lightroom Classic's defaults: import the new files, leave the rest to be looked at; and
    /// photos whose file moved follow it (nothing is lost, and undo puts them back). Reloading
    /// changed originals and restoring removed versions stay opt-in.
    fn default() -> Self {
        SyncChoice {
            import_new: true,
            relink_moved: true,
            remove_missing: false,
            read_metadata: false,
            reload_changed: false,
            restore_removed: false,
        }
    }
}

/// What [`synchronize`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SyncReport {
    pub imported: usize,
    pub reloaded: usize,
    pub relinked: usize,
    pub removed: usize,
    pub restored: usize,
    pub read: usize,
    /// (path or photo, why) for what couldn't be done.
    pub failed: Vec<(String, String)>,
}

fn invalid(msg: impl Into<String>) -> EngineError {
    EngineError::Other(msg.into())
}

impl SyncInput {
    /// The scan of folder `path`: a folder the library holds photos in, not the startup disk. A
    /// whole disk or share, or a folder that holds disks (`/Volumes`, `/mnt`…), only with `disk`
    /// (as for Remove Disk from Library: its missing photos can be a whole disk's).
    pub fn new(s: &mut Session, path: &str, disk: bool) -> Result<SyncInput> {
        let path = path.trim();
        if path.is_empty() {
            return Err(invalid("missing `path`"));
        }
        if lightcraft_catalog::folders::is_startup_disk(path) {
            return Err(invalid("choose a folder, not the whole startup disk"));
        }
        let folder = path.to_string();
        let ids = s.catalog.query(&Filter { library_folder: Some(folder.clone()), ..Default::default() }, &Sort::default());
        let trashed_ids = s.catalog.query(&Filter { library_folder: Some(folder.clone()), deleted: true, ..Default::default() }, &Sort::default());
        if ids.is_empty() && trashed_ids.is_empty() {
            return Err(invalid(format!("{path}: no photo in the library was imported from it")));
        }
        if !disk
            && (lightcraft_catalog::folders::is_disk_root(path)
                || crate::cmd::library::covers_other_disks(s, path, &ids)
                || crate::cmd::library::covers_other_disks(s, path, &trashed_ids))
        {
            return Err(invalid(format!("{path} is a whole disk or holds disks: pass `disk: true` to synchronize it")));
        }
        let (scan, _) = ScanInput::new(s, &[path.to_string()]);
        let labels = scan.library();
        let detector_edits = ids.iter().filter_map(|id| s.detector_region_edits.get(id).map(|n| (*id, *n))).collect();
        let trashed = trashed_ids.iter().filter_map(|id| s.catalog.photo(*id)).map(Arc::clone).collect();
        Ok(SyncInput { folder, scan, ids, trashed, naming: s.xmp.naming, region_frame: s.xmp.region_frame, labels, detector_edits })
    }
}

/// Find what changed in the folder (see the module docs). Reads the disk, never the session.
///
/// Both halves wait on the disk (a network share answers each file slowly), so they run at once:
/// the look for new files (which probes them on its own threads) beside the checks of the
/// library's photos, which run on several threads too. Stops early when `progress.files.cancel`
/// is set.
pub fn scan_with(input: SyncInput, progress: &SyncProgress) -> FolderChanges {
    scan_with_mode(input, progress, SyncMode::Full)
}

/// Like [`scan_with`], with an explicit choice of checks for known photos.
pub fn scan_with_mode(input: SyncInput, progress: &SyncProgress, mode: SyncMode) -> FolderChanges {
    let SyncInput { folder, scan, ids, trashed, naming, region_frame, labels, detector_edits } = input;
    let mut seen: Vec<Arc<Photo>> = ids.iter().filter_map(|id| labels.photo(*id)).map(Arc::clone).collect();
    seen.extend(trashed.iter().map(Arc::clone));
    if !cfg!(target_arch = "wasm32") && !Path::new(&folder).is_dir() {
        progress.listed.store(true, std::sync::atomic::Ordering::Release);
        return FolderChanges { path: folder, mode, seen, detector_edits, offline: true, ..Default::default() };
    }
    // (how each photo's sidecar is named: a pass over the library, made here and not while the
    // session waits, and not at all for a folder that is not there)
    let namings = crate::sidecar::lookups_in(&labels, naming, region_frame, &ids);
    let photos: Vec<(Arc<Photo>, SidecarLookup)> =
        ids.iter().zip(namings).filter_map(|(id, naming)| labels.photo(*id).map(|p| (Arc::clone(p), naming))).collect();
    // The folder is walked once, and its listing answers for the library's photos in it: on a
    // network share that is one request for a folder's names where it was several for each
    // photo. Then both halves wait on the disk at once: the new files are probed (on their own
    // threads) beside the checks of the photos, which ask the disk only what the listing can't say.
    // (how many photos there are to check is known before the walk; while the walk runs, the
    // folders and files it listed tell how far it is)
    progress.to_check.store(photos.len(), std::sync::atomic::Ordering::Relaxed);
    let mut listing = Listing { mode, ..Default::default() };
    let known = (mode == SyncMode::Fast).then(|| seen.iter().filter_map(|p| p.library_file().map(Path::new)).collect());
    let (files, _) = crate::import::expand_noting(
        std::slice::from_ref(&folder),
        scan.skip(),
        crate::walk::Limits::default(),
        Some(&mut |dir, names, complete, _| {
            use std::sync::atomic::Ordering::Relaxed;
            progress.folders_listed.fetch_add(1, Relaxed);
            let files = names.iter().filter(|(_, kind)| matches!(kind, crate::walk::EntryKind::File(_))).count();
            progress.files_listed.fetch_add(files, Relaxed);
            listing.note(dir, names, complete, || progress.files.cancel.load(Relaxed))
        }),
        known.as_ref(),
    );
    drop(known);
    progress.listed.store(true, std::sync::atomic::Ordering::Release);
    // ✕ during the listing: its result is not used, so nothing more is asked of the disk (the files' cached probes
    // would each be checked against the file, a round trip per file on a network share)
    if progress.files.cancel.load(std::sync::atomic::Ordering::Relaxed) {
        return FolderChanges { path: folder, mode, seen, detector_edits, ..Default::default() };
    }
    let listing = &listing;
    // (no threads on the web: one after the other there)
    #[cfg(target_arch = "wasm32")]
    let (out, checks) = (crate::import::scan_files(scan, files, &progress.files), check_photos(&photos, &labels, listing, progress));
    #[cfg(not(target_arch = "wasm32"))]
    let (out, checks) = std::thread::scope(|sc| {
        let photos = &photos;
        let labels = &labels;
        let checks = sc.spawn(move || check_photos(photos, labels, listing, progress));
        let out = crate::import::scan_files(scan, files, &progress.files);
        // (a check that panicked counts as nothing found; the scan still reports the rest)
        (out, checks.join().unwrap_or_default())
    });
    log::debug!(
        "synchronize: {} folders listed; the disk was asked {} times about the library's photos",
        listing.folders.len(),
        listing.asked.load(std::sync::atomic::Ordering::Relaxed)
    );
    let mut restorable = Vec::new();
    for p in &trashed {
        if progress.files.cancel.load(std::sync::atomic::Ordering::Relaxed) {
            break;
        }
        let Source::File { path } = &p.source else { continue };
        let file = Path::new(path);
        if listing.or_ask(listing.is_file(file), || file.is_file()) && deleted_file_matches(p, file) {
            restorable.push(FolderPhoto { id: p.id.0, path: path.clone() });
        }
    }
    let mut changes = FolderChanges { path: folder, mode, seen, detector_edits, ..Default::default() };
    changes.restorable = restorable;
    for ((p, _), (check, replaced)) in photos.iter().zip(checks) {
        let Some(file) = p.library_file() else { continue };
        let found = FolderPhoto { id: p.id.0, path: file.to_string() };
        if replaced {
            changes.changed.push(found.clone());
        }
        match check {
            Check::Missing => changes.missing.push(found),
            Check::News => changes.metadata.push(found),
            Check::Sidecar => changes.sidecars += 1,
            Check::Nothing => {}
        }
    }
    let moved_from = match_moved(&changes.missing, &out.candidates, &out.probes, &labels);
    for c in out.candidates {
        if moved_from.values().any(|to| *to == c.path) {
            continue;
        }
        match (c.duplicate.as_deref(), &c.error) {
            (Some("path"), _) => {}
            (Some(_), _) => changes.duplicates += 1,
            (None, Some(_)) => changes.unreadable.push(c),
            // (a file only looked at in Local is not in the library yet: it is new)
            (None, None) => changes.new.push(ImportCandidate { existing: None, local: false, ..c }),
        }
    }
    let missing = std::mem::take(&mut changes.missing);
    for m in missing {
        match moved_from.get(&m.path) {
            Some(to) => changes.moved.push(FolderMoved { id: m.id, from: m.path, to: to.clone() }),
            None => changes.missing.push(m),
        }
    }
    changes.probes = out.probes;
    changes
}

/// Whether the file at `path` is still the deleted photo's recorded original.
fn deleted_file_matches(p: &Photo, path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else { return false };
    if !meta.is_file() {
        return false;
    }
    let size_recorded = p.file_size > 0;
    let size_ok = !size_recorded || meta.len() == p.file_size;
    let mtime_ok = match p.file_modified.as_deref() {
        Some(recorded) => crate::files::modified_iso(&meta).as_deref() == Some(recorded),
        None => true,
    };
    let identity_recorded = size_recorded || p.file_modified.is_some();
    if identity_recorded && size_ok && mtime_ok {
        return true;
    }
    if let Some(hash) = crate::cmd::missing::stored_hash(p) {
        return crate::cmd::missing::file_hash(&path.to_string_lossy()).as_deref() == Some(hash);
    }
    !identity_recorded
}

/// Whether a photo is the same as far as synchronizing goes: its file, its place in the library
/// and what a sidecar is compared with. Detector-made regions (unnamed, marked as detector output)
/// are ignored, so background detection does not make a scan stale. A change to them that went
/// through the undo history is caught by [`Session::detector_region_edits`] instead, not here.
fn same_for_sync(a: &Arc<Photo>, b: &Arc<Photo>) -> bool {
    if Arc::ptr_eq(a, b) {
        return true;
    }
    let meta = |p: &Photo| {
        let mut meta = p.meta.clone();
        meta.regions.retain(|r| !crate::cmd::face_detect::detector_made(r));
        meta
    };
    (&a.source, a.deleted, a.local, a.copy_of, &a.content_hash, a.file_size, a.rating, a.flag, a.label, &a.captured, &a.edited, &a.develop)
        == (&b.source, b.deleted, b.local, b.copy_of, &b.content_hash, b.file_size, b.rating, b.flag, b.label, &b.captured, &b.edited, &b.develop)
        && a.file_modified == b.file_modified
        && meta(a) == meta(b)
}

/// The content a hash stands for: a Duplicate's own hash is the original's plus `:dup<id>`.
fn base_hash(h: &str) -> &str {
    h.split(':').next().unwrap_or(h)
}

/// Missing photos' files found elsewhere in the folder (old path → new path): the file was
/// renamed or moved, and the photo (with its edits) follows it rather than going missing.
///
/// By content first: each missing file's hash claims one file with that content (two missing
/// files with the same content claim two). A photo with no hash on record (taken over from a
/// Lightroom catalog) is matched by file size and dimensions, and only when exactly one missing
/// file and exactly one unclaimed file of the folder agree on them.
fn match_moved(
    missing: &[FolderPhoto],
    candidates: &[ImportCandidate],
    probes: &HashMap<String, ProbeInfo>,
    labels: &Catalog,
) -> HashMap<String, String> {
    // distinct missing files (a photo's virtual copies share its file), with what is known of them
    let mut files: Vec<(&str, Option<&Photo>)> = Vec::new();
    let mut seen_paths: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for m in missing {
        if seen_paths.insert(m.path.as_str()) {
            files.push((m.path.as_str(), labels.photo(PhotoId(m.id)).map(|p| &**p)));
        }
    }
    let mut by_hash: HashMap<&str, std::collections::VecDeque<&str>> = HashMap::new();
    for (path, p) in &files {
        if let Some(h) = p.and_then(|p| p.content_hash.as_deref()) {
            by_hash.entry(base_hash(h)).or_default().push_back(path);
        }
    }
    let usable = |c: &&ImportCandidate| c.error.is_none() && c.duplicate.as_deref() != Some("path") && !c.local;
    let mut moved: HashMap<String, String> = HashMap::new();
    for c in candidates.iter().filter(usable) {
        let hash = probes.get(&c.path).and_then(|i| i.content_hash.as_deref());
        if let Some(from) = hash.and_then(|h| by_hash.get_mut(base_hash(h))).and_then(std::collections::VecDeque::pop_front) {
            moved.insert(from.to_string(), c.path.clone());
        }
    }
    let key = |size: u64, w: u32, h: u32| (size > 0 && w > 0 && h > 0).then_some((size, w, h));
    let mut hashless: HashMap<(u64, u32, u32), Vec<&str>> = HashMap::new();
    for (path, p) in &files {
        if let Some(p) = p.filter(|p| p.content_hash.is_none())
            && let Some(k) = key(p.file_size, p.width, p.height)
        {
            hashless.entry(k).or_default().push(path);
        }
    }
    let mut found: HashMap<(u64, u32, u32), Vec<&str>> = HashMap::new();
    let taken: std::collections::HashSet<&str> = moved.values().map(String::as_str).collect();
    for c in candidates.iter().filter(usable).filter(|c| !taken.contains(c.path.as_str())) {
        if let Some(k) = key(c.file_size, c.width, c.height) {
            found.entry(k).or_default().push(c.path.as_str());
        }
    }
    for (k, from) in hashless {
        if let ([from], Some([to])) = (from.as_slice(), found.get(&k).map(Vec::as_slice)) {
            moved.insert(from.to_string(), to.to_string());
        }
    }
    moved
}

/// What checking one photo of the folder found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Check {
    #[default]
    Nothing,
    Missing,
    News,
    Sidecar,
}

/// The listings of the folders a scan walked: what is in each, by name. It answers "is this file
/// there" for the library's photos and their sidecars without asking the disk, which on a
/// network share is a round trip for every name (and a photo without a sidecar took five).
///
/// It answers only what holds on any file system. A name is there when the folder lists exactly
/// that name ([`asks_the_disk`] aside). It is not there when the folder was listed to its end,
/// every name in the folder is ASCII, the name asked about is plain ASCII ([`plain_name`]), and
/// no name in the folder is that name in another case. Anything else is not answered, and the
/// disk is asked as before: a name that differs in case only, a link, a folder that was not
/// walked or not to its end, and every name that is not listed in a folder that holds a name
/// outside ASCII. (File systems hold names outside ASCII equal in more ways than can be listed
/// here: by case, where the capital sharp s is `SS`; by how accents are written; and some pass
/// over marks altogether.)
///
/// Where the listing and a look-up would differ, the listing is the folder as the scan saw it:
/// a file it lists is there though it could not be opened by its path (a folder that may be
/// listed but not searched, a path longer than the system takes), and a share that drops after
/// the walk does not turn every photo the listing answers for into a missing one.
#[derive(Default)]
pub(crate) struct Listing {
    mode: SyncMode,
    folders: HashMap<PathBuf, Listed>,
    /// How often the disk was asked after all (for the tests, and the log).
    pub(crate) asked: std::sync::atomic::AtomicUsize,
}

/// One folder's listing.
struct Listed {
    /// name → what it is.
    names: HashMap<String, crate::walk::EntryKind>,
    /// The names, lower-cased (only kept for a folder whose names are all ASCII): what a plain
    /// name asked about could be in another case.
    lower: std::collections::HashSet<String>,
    /// Every entry was read, and every name is ASCII: a plain name that is not listed, in any
    /// case, is not there.
    sure: bool,
}

/// Whether the disk is asked about `name` whatever the listing holds: a name Windows takes for
/// a device (`NUL`, `aux.jpg`: there in every folder, or not openable where it is listed).
pub(crate) fn asks_the_disk(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end_matches(' ').to_ascii_lowercase();
    // (`COM` and `LPT` with any one digit, the superscript ones Windows also takes among them)
    let numbered = ["com", "lpt"].iter().any(|port| {
        let mut rest = stem.strip_prefix(port).unwrap_or_default().chars();
        matches!((rest.next(), rest.next()), (Some(d), None) if d.is_ascii_digit() || ['\u{b9}', '\u{b2}', '\u{b3}'].contains(&d))
    });
    numbered || ["con", "prn", "aux", "nul", "conin$", "conout$", "clock$"].contains(&stem.as_str())
}

/// Whether `name` can only be found under itself in some case: ASCII, and nothing in it that a
/// file system resolves another way (a short name with `~`, a stream after `:`, dots or spaces
/// at its end, which Windows drops).
pub(crate) fn plain_name(name: &str) -> bool {
    name.is_ascii() && !name.contains(['~', ':']) && !name.ends_with(['.', ' ']) && !name.is_empty()
}

impl Listing {
    /// Take the listing of `folder` from the walk ([`crate::walk::files_in_noting`]).
    /// Return false on cancellation so the walk stops before the next folder.
    fn note(
        &mut self,
        folder: &Path,
        entries: Vec<(std::ffi::OsString, crate::walk::EntryKind)>,
        complete: bool,
        mut cancelled: impl FnMut() -> bool,
    ) -> bool {
        let mut sure = complete;
        let mut names = HashMap::with_capacity(entries.len());
        let mut lower = std::collections::HashSet::new();
        for (name, kind) in entries {
            if cancelled() {
                return false;
            }
            match name.into_string() {
                Ok(name) => {
                    sure &= name.is_ascii();
                    lower.insert(name.to_ascii_lowercase());
                    // Linux directory entries have no length. Capture it while this folder is still online,
                    // and reuse any size the walk already read for the platform's hidden-file check.
                    let kind = match kind {
                        crate::walk::EntryKind::File(None) if crate::import::is_supported(Path::new(&name)) && !asks_the_disk(&name) => {
                            let size = std::fs::symlink_metadata(folder.join(&name)).ok().filter(|m| m.is_file()).map(|m| m.len());
                            crate::walk::EntryKind::File(size)
                        }
                        kind => kind,
                    };
                    names.insert(name, kind);
                }
                // (a name that is no text is not one a photo's path can be compared with)
                Err(_) => sure = false,
            }
        }
        if !sure {
            lower.clear();
        }
        self.folders.insert(folder.to_path_buf(), Listed { names, lower, sure });
        !cancelled()
    }

    /// What the listing of `path`'s folder says of it: its kind when it is listed under exactly
    /// this name, `Some(None)` when it is surely not there, `None` when the listing can't say.
    fn kind(&self, path: &Path) -> Option<Option<crate::walk::EntryKind>> {
        let name = path.file_name()?.to_str()?;
        // (the path ends in that name: no `/.` or separator after it, which the disk would resolve)
        if !path.to_str()?.ends_with(name) {
            return None;
        }
        if asks_the_disk(name) {
            return None;
        }
        let folder = self.folders.get(path.parent()?)?;
        if let Some(kind) = folder.names.get(name) {
            return Some(Some(*kind));
        }
        (folder.sure && plain_name(name) && !folder.lower.contains(&name.to_ascii_lowercase())).then_some(None)
    }

    /// `Path::exists`, where the listing can say.
    pub(crate) fn exists(&self, path: &Path) -> Option<bool> {
        match self.kind(path)? {
            Some(crate::walk::EntryKind::Other) => None,
            Some(_) => Some(true),
            None => Some(false),
        }
    }

    /// `Path::is_file`, where the listing can say.
    pub(crate) fn is_file(&self, path: &Path) -> Option<bool> {
        match self.kind(path)? {
            Some(crate::walk::EntryKind::Other) => None,
            Some(kind) => Some(matches!(kind, crate::walk::EntryKind::File(_))),
            None => Some(false),
        }
    }

    fn size_changed(&self, path: &Path, recorded: u64) -> bool {
        use crate::walk::EntryKind;
        let known = match self.kind(path) {
            Some(Some(EntryKind::File(Some(size)))) => Some(size != recorded),
            Some(None | Some(EntryKind::Folder)) => Some(false),
            _ => None,
        };
        self.or_ask(known, || std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() != recorded))
    }

    /// The listing's answer, or the disk's where it has none.
    fn or_ask(&self, answer: Option<bool>, ask: impl FnOnce() -> bool) -> bool {
        answer.unwrap_or_else(|| {
            self.asked.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            ask()
        })
    }
}

fn check_photo(p: &Photo, naming: SidecarLookup, labels: &Catalog, listing: &Listing) -> Check {
    let Some(path) = p.library_file() else { return Check::Nothing };
    let file = Path::new(path);
    if !listing.or_ask(listing.exists(file), || file.exists()) {
        Check::Missing
    } else if p.copy_of.is_some() {
        Check::Nothing
    } else if listing.mode == SyncMode::Fast {
        // Unlike the original, a sidecar absent from an incomplete listing
        // can safely wait for a Full scan.
        if naming.candidates(path).any(|c| listing.is_file(&c) == Some(true)) { Check::Sidecar } else { Check::Nothing }
    } else if sidecar_has_news(labels, p, naming, listing) {
        Check::News
    } else {
        Check::Nothing
    }
}

/// Whether an original at its catalog path changed on disk: a different byte length or
/// modification time, checked in Full mode only.
fn changed_original(p: &Photo, listing: &Listing) -> bool {
    if listing.mode != SyncMode::Full || p.copy_of.is_some() {
        return false;
    }
    let Some(path) = p.library_file() else { return false };
    let file = Path::new(path);
    if p.file_size > 0 && listing.size_changed(file, p.file_size) {
        return true;
    }
    // shortcut: Convert to DNG records the DNG's length but keeps the raw's timestamp, so a DNG
    // stays on the byte-length check; refresh that timestamp in Convert to DNG to enable it.
    if p.format.eq_ignore_ascii_case("DNG") {
        return false;
    }
    let Some(recorded) = p.file_modified.as_deref() else { return false };
    std::fs::metadata(file).ok().as_ref().and_then(crate::files::modified_iso).is_some_and(|now| now != recorded)
}

/// [`check_photo`] for each photo, in order, on several threads (each file is a wait on the
/// disk, not work for the CPU). Photos not reached before a cancel count as nothing found.
fn check_photos(photos: &[(Arc<Photo>, SidecarLookup)], labels: &Catalog, listing: &Listing, progress: &SyncProgress) -> Vec<(Check, bool)> {
    use std::sync::atomic::Ordering::Relaxed;
    progress.to_check.store(photos.len(), Relaxed);
    let cancel = &progress.files.cancel;
    let check = |p: &Photo, naming: SidecarLookup| {
        let c = check_photo(p, naming, labels, listing);
        let replaced = c != Check::Missing && changed_original(p, listing);
        progress.checked.fetch_add(1, Relaxed);
        (c, replaced)
    };
    if cfg!(target_arch = "wasm32") {
        return vec![(Check::Nothing, false); photos.len()];
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let n = crate::import::workers(photos.len());
        if n > 1 {
            let next = std::sync::atomic::AtomicUsize::new(0);
            let found = std::sync::Mutex::new(vec![(Check::Nothing, false); photos.len()]);
            std::thread::scope(|sc| {
                for _ in 0..n {
                    sc.spawn(|| {
                        while !cancel.load(Relaxed) {
                            let i = next.fetch_add(1, Relaxed);
                            let Some((p, naming)) = photos.get(i) else { break };
                            let c = check(p, *naming);
                            if let Some(slot) = found.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get_mut(i) {
                                *slot = c;
                            }
                        }
                    });
                }
            });
            return found.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }
    photos.iter().map(|(p, naming)| if cancel.load(Relaxed) { (Check::Nothing, false) } else { check(p, *naming) }).collect()
}

/// [`scan_with`] on the calling thread.
pub fn scan(s: &mut Session, path: &str, disk: bool) -> Result<FolderChanges> {
    scan_mode(s, path, disk, SyncMode::Full)
}

/// Compare a folder with the library using the requested checks.
pub fn scan_mode(s: &mut Session, path: &str, disk: bool, mode: SyncMode) -> Result<FolderChanges> {
    let input = SyncInput::new(s, path, disk)?;
    let changes = scan_with_mode(input, &SyncProgress::default(), mode);
    if changes.offline {
        return Err(not_there(&changes.path));
    }
    Ok(changes)
}

fn not_there(path: &str) -> EngineError {
    invalid(format!("{path} is not there (moved, renamed, or on a disk that isn't connected)"))
}

impl Session {
    /// The last scan ([`Session::folder_changes`]) if it is of folder `path` and still current:
    /// the folder holds the same photos, none of them changed. What the person was shown is what
    /// gets done. Used once. (Changes elsewhere in the library don't matter.) Regions the background
    /// detector made don't count, but any change to them through an undo step (a user's resize or
    /// removal, a manual Detect Faces, an undo or a redo) does, also when it came while the scan ran.
    pub fn take_folder_changes(&mut self, path: &str) -> Option<FolderChanges> {
        let c = self.folder_changes.take()?;
        if lightcraft_catalog::query::folder_key(&c.path) != lightcraft_catalog::query::folder_key(path) {
            return None;
        }
        let f = Filter { library_folder: Some(path.to_string()), ..Default::default() };
        let deleted = Filter { library_folder: Some(path.to_string()), deleted: true, ..Default::default() };
        let mut now: Vec<PhotoId> = self.catalog.query(&f, &Sort::default());
        now.extend(self.catalog.query(&deleted, &Sort::default()));
        let mut then: Vec<PhotoId> = c.seen.iter().map(|p| p.id).collect();
        now.sort();
        then.sort();
        let restorable_now: Vec<u64> = c
            .seen
            .iter()
            .filter(|p| p.deleted)
            .filter(|p| match &p.source {
                Source::File { path } => Path::new(path).is_file() && deleted_file_matches(p, Path::new(path)),
                _ => false,
            })
            .map(|p| p.id.0)
            .collect();
        let mut restorable_then: Vec<u64> = c.restorable.iter().map(|photo| photo.id).collect();
        let mut restorable_now = restorable_now;
        restorable_now.sort();
        restorable_then.sort();
        let unchanged = now == then
            && restorable_now == restorable_then
            && c.seen
                .iter()
                .all(|p| c.detector_edits.get(&p.id).copied().unwrap_or(0) == self.detector_region_edits.get(&p.id).copied().unwrap_or(0))
            && c.seen.iter().all(|p| self.catalog.photo(p.id).is_some_and(|q| same_for_sync(p, q)));
        unchanged.then_some(c)
    }
}

/// Whether `p`'s XMP sidecar file was saved after the library last had its say about the photo
/// (imported, or edited here) and says something the library doesn't.
fn sidecar_has_news(labels: &Catalog, p: &Photo, naming: SidecarLookup, listing: &Listing) -> bool {
    let Source::File { path } = &p.source else { return false };
    // ([`crate::sidecar::find_sidecar`], each name looked up in the listing before the disk)
    // (a name the listing holds is read for its date next, and one that can't be read is passed
    // over for the next name, as a name that is no file was)
    let found = naming.candidates(path).find_map(|c| {
        let there = listing.or_ask(listing.is_file(&c), || c.is_file());
        let meta = there.then(|| std::fs::metadata(&c).ok()).flatten().filter(std::fs::Metadata::is_file)?;
        Some((c, meta))
    });
    let Some((file, meta)) = found else { return false };
    if meta.len() > MAX_SIDECAR_BYTES {
        return false;
    }
    let saved = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs());
    let Some(saved) = saved.and_then(|s| i64::try_from(s).ok()) else { return false };
    let seen = [Some(p.imported.as_str()), p.edited.as_deref()].into_iter().flatten().filter_map(lightcraft_catalog::stacks::iso_seconds).max();
    if seen.is_some_and(|t| saved <= t) {
        return false;
    }
    let Ok(text) = std::fs::read_to_string(&file) else { return false };
    let Ok(sc) = crate::sidecar::parse_sidecar_with(&text, crate::crs::Target::for_photo(p), naming.region_frame) else { return false };
    let sc = sc.with_file_orientation(path).resolve_label(labels);
    let mut q = p.clone();
    crate::sidecar::merge_into(&mut q, &sc, "");
    (q.rating, q.flag, q.label, &q.meta, &q.captured, &q.develop) != (p.rating, p.flag, p.label, &p.meta, &p.captured, &p.develop)
}

/// Act on `changes` as `choice` says, as one undo step ("Synchronize Folder"). A missing photo
/// whose file is back by now is left alone. Once the import is in, a part that fails is
/// reported in `failed` and the rest is still done (and still one step).
pub fn synchronize(s: &mut Session, changes: FolderChanges, choice: SyncChoice) -> Result<SyncReport> {
    let (work, mut commit) = SyncJob::start(s, changes, choice)?;
    let mut steps = Vec::new();
    work.run(&SyncProgress::default(), |step| {
        steps.push(step);
        true
    });
    for step in steps {
        commit.apply(s, step);
    }
    Ok(commit.finish(s))
}

/// Synchronizing in halves, so no file is touched on the UI thread: [`SyncJob::start`] takes what
/// it needs from the session (no file-system call); the [`SyncWork`] does every file read (the
/// import's probes, whether files are still where the scan found them, the sidecars) and hands
/// over [`SyncStep`]s — on a worker thread in the app; [`SyncCommit::apply`] puts each into the
/// catalog and [`SyncCommit::finish`] makes them one undo step.
pub struct SyncJob;

/// The file-system half of a synchronize (see [`SyncJob`]).
pub struct SyncWork {
    /// The import of the new files, and the files.
    import: Option<(crate::import::ImportJob, Vec<String>)>,
    moved: Vec<FolderMoved>,
    missing: Vec<FolderPhoto>,
    /// (photo, its file, how its sidecar is named)
    sidecars: Vec<(PhotoId, String, SidecarLookup, crate::crs::Target)>,
    /// The session's file probe and the changed originals to read again.
    reload: Option<(Option<crate::media::FileProbe>, Vec<crate::cmd::reload::Item>)>,
    restorable: Vec<FolderPhoto>,
}

/// The catalog half of a synchronize (see [`SyncJob`]).
pub struct SyncCommit {
    opts: ImportOptions,
    now: String,
    /// The library the run was readied for: steps never land in another one (File › Open
    /// Library while the work runs), whose photo ids name other photos.
    library: Arc<()>,
    /// The run's own undo steps so far, and the history's length after the last of them: they
    /// are merged only while nothing else came in between (an Undo or an edit made meanwhile
    /// stays its own step, and the run's parts stay theirs).
    own: usize,
    after_last: Option<usize>,
    interleaved: bool,
    report: SyncReport,
}

/// A piece of work done, for [`SyncCommit::apply`].
pub enum SyncStep {
    /// A batch of new files, readied for the catalog.
    Import(crate::import::Prepared),
    /// Moved photos whose file is still at its new place (photo, new path).
    Relink(Vec<(PhotoId, String)>),
    /// Missing photos whose file is still gone.
    Remove(Vec<PhotoId>),
    /// Sidecars read (photo, its file, what the sidecar says or why it couldn't be read).
    Sidecars(Vec<(PhotoId, String, std::result::Result<crate::sidecar::SidecarData, String>)>),
    /// Changed originals probed for reloading.
    Reload { items: Vec<crate::cmd::reload::Item>, results: Vec<std::result::Result<crate::media::ProbeInfo, String>> },
    /// Recently Deleted photos whose file is still in the folder.
    Restore(Vec<PhotoId>),
}

impl SyncJob {
    /// Ready a synchronize of `changes` as `choice` says. Reads no file.
    pub fn start(s: &mut Session, changes: FolderChanges, choice: SyncChoice) -> Result<(SyncWork, SyncCommit)> {
        if changes.offline {
            return Err(not_there(&changes.path));
        }
        if changes.mode == SyncMode::Fast && choice.read_metadata {
            return Err(invalid("Reading sidecar updates requires a Full scan"));
        }
        if changes.mode == SyncMode::Fast && choice.reload_changed {
            return Err(invalid("Reloading changed originals requires a Full scan"));
        }
        let FolderChanges { new, missing, metadata, moved, changed, restorable, probes, .. } = changes;
        let opts = ImportOptions { mode: ImportMode::Add, ..Default::default() };
        let import = if choice.import_new && !new.is_empty() {
            s.import_probes = probes;
            let job = crate::import::ImportJob::new(s, opts.clone())?;
            Some((job, new.into_iter().map(|c| c.path).collect()))
        } else {
            None
        };
        let now = import.as_ref().map_or_else(|| (s.clock)(), |(j, _)| j.now().to_string());
        let sidecars = if choice.read_metadata {
            let namings = s.sidecar_lookups(&metadata.iter().map(|m| PhotoId(m.id)).collect::<Vec<_>>());
            metadata
                .into_iter()
                .zip(namings)
                .filter_map(|(m, naming)| {
                    let p = s.catalog.photo(PhotoId(m.id))?;
                    Some((p.id, m.path, naming, crate::crs::Target::for_photo(p)))
                })
                .collect()
        } else {
            Vec::new()
        };
        let reload = if choice.reload_changed && !changed.is_empty() {
            let ids = changed.iter().filter_map(|c| s.catalog.photo(PhotoId(c.id)).map(|p| p.id)).collect();
            let items = crate::cmd::reload::plan_ids(s, ids);
            (!items.is_empty()).then(|| (crate::cmd::reload::file_probe(s), items))
        } else {
            None
        };
        let work = SyncWork {
            import,
            moved: if choice.relink_moved { moved } else { Vec::new() },
            missing: if choice.remove_missing { missing } else { Vec::new() },
            sidecars,
            reload,
            restorable: if choice.restore_removed { restorable } else { Vec::new() },
        };
        let commit = SyncCommit {
            opts,
            now,
            library: Arc::clone(&s.library_identity),
            own: 0,
            after_last: None,
            interleaved: false,
            report: SyncReport::default(),
        };
        Ok((work, commit))
    }
}

impl SyncWork {
    /// Do the work, handing each step to `send` (`false`: nobody takes them any more — stop).
    /// Stops before the next piece once `progress.files.cancel` is set; what was handed over
    /// stays handed over.
    pub fn run(self, progress: &SyncProgress, mut send: impl FnMut(SyncStep) -> bool) {
        use std::sync::atomic::Ordering::Relaxed;
        let cancel = &progress.files.cancel;
        let SyncWork { import, moved, missing, sidecars, reload, restorable } = self;
        let pieces = import.as_ref().map_or(0, |(_, f)| f.len())
            + moved.len()
            + missing.len()
            + sidecars.len()
            + reload.as_ref().map_or(0, |(_, items)| items.len())
            + restorable.len();
        progress.to_check.store(pieces, Relaxed);
        progress.checked.store(0, Relaxed);
        let step = |n: usize| {
            progress.checked.fetch_add(n, Relaxed);
        };
        if let Some((mut job, files)) = import {
            for chunk in files.chunks(crate::import::batch_size()) {
                if cancel.load(Relaxed) {
                    return;
                }
                let prepared = job.prepare_files(chunk.to_vec(), cancel);
                // (a batch Cancel cut short left files undone: it is not counted, so the count
                // says whether everything was done; its files that were ready are still sent. A
                // Cancel after its last file was prepared cut nothing: the batch says so itself)
                if !prepared.cut_short {
                    step(chunk.len());
                }
                // (the files are added in place: a batch nobody takes leaves nothing behind on disk)
                if !send(SyncStep::Import(prepared)) {
                    return;
                }
            }
        }
        if cancel.load(Relaxed) {
            return;
        }
        // still where the scan found it, and still gone from where the photo says
        let checked = moved.len();
        let relink: Vec<(PhotoId, String)> =
            moved.into_iter().filter(|m| Path::new(&m.to).is_file() && !Path::new(&m.from).exists()).map(|m| (PhotoId(m.id), m.to)).collect();
        step(checked);
        if !relink.is_empty() && !send(SyncStep::Relink(relink)) {
            return;
        }
        if cancel.load(Relaxed) {
            return;
        }
        let gone: Vec<PhotoId> = missing.iter().filter(|m| !Path::new(&m.path).exists()).map(|m| PhotoId(m.id)).collect();
        step(missing.len());
        if !gone.is_empty() && !send(SyncStep::Remove(gone)) {
            return;
        }
        let mut read = Vec::with_capacity(sidecars.len());
        for (id, path, naming, target) in sidecars {
            if cancel.load(Relaxed) {
                break;
            }
            read.push((id, path.clone(), read_sidecar(&path, naming, target)));
            step(1);
        }
        if !read.is_empty() {
            send(SyncStep::Sidecars(read));
        }
        if let Some((probe, items)) = reload {
            if cancel.load(Relaxed) {
                return;
            }
            let results = crate::cmd::reload::probe(probe.as_ref(), &items, cancel, &|_| {});
            if cancel.load(Relaxed) {
                return;
            }
            step(items.len());
            if !items.is_empty() && !send(SyncStep::Reload { items, results }) {
                return;
            }
        }
        if cancel.load(Relaxed) {
            return;
        }
        let restore_len = restorable.len();
        let restore: Vec<PhotoId> = restorable.into_iter().filter(|r| Path::new(&r.path).is_file()).map(|r| PhotoId(r.id)).collect();
        step(restore_len);
        if !restore.is_empty() {
            send(SyncStep::Restore(restore));
        }
    }
}

/// Read and parse photo file `path`'s XMP sidecar file.
fn read_sidecar(path: &str, naming: SidecarLookup, target: crate::crs::Target) -> std::result::Result<crate::sidecar::SidecarData, String> {
    let file = naming.find(path).ok_or_else(|| "no XMP sidecar".to_string())?;
    let len = std::fs::metadata(&file).map_err(|e| format!("{}: {e}", file.display()))?.len();
    if len > MAX_SIDECAR_BYTES {
        return Err(format!("{}: too large for an XMP sidecar", file.display()));
    }
    let text = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    crate::sidecar::parse_sidecar_with(&text, target, naming.region_frame)
        .map(|sc| sc.with_file_orientation(path))
        .map_err(|e| format!("{}: {e}", file.display()))
}

impl SyncCommit {
    /// Put a step into the catalog (no file is touched). A part that fails is reported in the
    /// end, and the rest is still done.
    pub fn apply(&mut self, s: &mut Session, step: SyncStep) {
        if !Arc::ptr_eq(&self.library, &s.library_identity) {
            self.report.failed.push((String::new(), "another library was opened: the rest of the synchronize was dropped".into()));
            return;
        }
        let commits = s.commits();
        if self.after_last.is_some_and(|n| n != s.undo.len()) {
            self.interleaved = true;
        }
        self.apply_step(s, step);
        if s.commits() != commits {
            self.own += usize::try_from(s.commits().wrapping_sub(commits)).unwrap_or(0);
            self.after_last = Some(s.undo.len());
        }
    }

    fn apply_step(&mut self, s: &mut Session, step: SyncStep) {
        let report = &mut self.report;
        match step {
            SyncStep::Import(prepared) => match crate::import::commit_prepared(s, &self.opts, &self.now, prepared) {
                Ok(r) => {
                    report.imported += r.imported.len();
                    report.failed.extend(r.failed);
                }
                Err(e) => report.failed.push((String::new(), e.to_string())),
            },
            SyncStep::Relink(moved) => {
                let ops: Vec<Op> =
                    moved.iter().filter(|(id, _)| s.catalog.photo(*id).is_some()).map(|(id, to)| crate::cmd::missing::relink_op(*id, to)).collect();
                let n = ops.len();
                if n > 0 {
                    match s.commit("Relink Moved Photos", Op::Batch { ops }) {
                        Ok(()) => report.relinked += n,
                        Err(e) => report.failed.push((String::new(), e.to_string())),
                    }
                }
            }
            SyncStep::Remove(gone) => {
                let ids: Vec<PhotoId> = gone.into_iter().filter(|id| s.catalog.photo(*id).is_some_and(|p| p.in_library())).collect();
                let mut ops: Vec<Op> = ids.iter().map(|id| Op::SetDeleted { id: *id, deleted: true }).collect();
                let n = ops.len();
                if n > 0 {
                    // Like `photo.delete`, take them out of their stacks.
                    ops.extend(s.catalog.remove_from_stacks_ops(&ids));
                    match s.commit("Remove Missing Photos", Op::Batch { ops }) {
                        Ok(()) => report.removed += n,
                        Err(e) => report.failed.push((String::new(), e.to_string())),
                    }
                }
            }
            SyncStep::Sidecars(read) => {
                let mut ops = Vec::new();
                for (id, path, sc) in read {
                    match sc.map_err(EngineError::Other).and_then(|sc| s.sidecar_op(id, sc)) {
                        Ok(op) => ops.push(op),
                        Err(e) => report.failed.push((path, e.to_string())),
                    }
                }
                let n = ops.len();
                if n > 0 {
                    match s.commit_keeping_wb("Read Metadata from File", Op::Batch { ops }) {
                        Ok(()) => report.read += n,
                        Err(e) => report.failed.push((String::new(), e.to_string())),
                    }
                }
            }
            SyncStep::Reload { items, results } => match crate::cmd::reload::apply(s, items, results) {
                Ok(r) => {
                    report.reloaded += r.reloaded.len();
                    report.failed.extend(r.failed.into_iter().map(|f| (f.path, f.error)));
                }
                Err(e) => report.failed.push((String::new(), e.to_string())),
            },
            SyncStep::Restore(restore) => {
                let ops: Vec<Op> = restore
                    .into_iter()
                    .filter(|id| {
                        s.catalog.photo(*id).is_some_and(|p| {
                            p.deleted
                                && !p.local
                                && match &p.source {
                                    Source::File { path } => deleted_file_matches(p, Path::new(path)),
                                    _ => false,
                                }
                        })
                    })
                    .map(|id| Op::SetDeleted { id, deleted: false })
                    .collect();
                let n = ops.len();
                if n > 0 {
                    match s.commit("Restore Removed Versions", Op::Batch { ops }) {
                        Ok(()) => report.restored += n,
                        Err(e) => report.failed.push((String::new(), e.to_string())),
                    }
                }
            }
        }
    }

    /// What was done, as one undo step ("Synchronize Folder").
    pub fn finish(mut self, s: &mut Session) -> SyncReport {
        // a report line once, however many steps came after a library switch
        self.report.failed.dedup();
        let ours = Arc::ptr_eq(&self.library, &s.library_identity) && !self.interleaved && self.after_last == Some(s.undo.len());
        let steps = if ours { self.own.min(s.undo.len()) } else { 0 };
        s.merge_undo(steps, "Synchronize Folder");
        if let Some(last) = s.undo.last_mut().filter(|_| steps == 1) {
            last.label = "Synchronize Folder".into();
        }
        self.report
    }
}

#[cfg(test)]
#[path = "sync/tests_listing.rs"]
mod tests_listing;

#[cfg(test)]
#[path = "sync/tests_browsed.rs"]
mod tests_browsed;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::{Duration, SystemTime};

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("lc-sync-l15-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn path(&self, rel: &str) -> PathBuf {
            self.0.join(rel)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn write_png(path: &Path, width: usize, height: usize, seed: u8) {
        let data: Vec<[u8; 4]> = (0..width * height).map(|i| [(i % width * 9) as u8, (i / width * 13) as u8, seed, 255]).collect();
        let img = lightcraft_raster::Rgba8 { width, height, data };
        let bytes = lightcraft_codecs::encode_png(&lightcraft_codecs::EncodeImage::rgba8(&img), &lightcraft_codecs::EncodeMeta::default()).unwrap();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, bytes).unwrap();
    }

    fn photo_id(s: &Session, name: &str) -> PhotoId {
        s.catalog.photos().find(|p| p.file_name == name).unwrap().id
    }

    #[test]
    fn scanning_a_folder_reports_restorable_recently_deleted_photos() {
        let dir = Scratch::new("restorable-scan");
        let a_path = dir.path("trip/a.png");
        write_png(&a_path, 24, 16, 1);
        let mut s = Session::new().with_fs();
        s.execute("library.import", &json!({"paths": [dir.path("trip").to_string_lossy().into_owned()]})).unwrap();
        let a = photo_id(&s, "a.png");
        s.execute("photo.delete", &json!({"ids": [a.0]})).unwrap();
        let folder = dir.path("trip").to_string_lossy().into_owned();
        for mode in ["full", "fast"] {
            let r = s.execute("folder.scanChanges", &json!({"path": folder, "mode": mode})).unwrap();
            assert_eq!(r["restorable"].as_array().unwrap().len(), 1, "{mode}: {r}");
            assert_eq!(r["restorable"][0]["id"], a.0);
            assert_eq!(Path::new(r["restorable"][0]["path"].as_str().unwrap()), a_path.as_path());
            assert!(r["new"].as_array().unwrap().is_empty(), "a restorable original is not new: {mode}: {r}");
            assert_eq!(r["duplicates"], 0, "{mode}: {r}");
        }
        std::fs::remove_file(&a_path).unwrap();
        let r = s.execute("folder.scanChanges", &json!({"path": folder})).unwrap();
        assert!(r["restorable"].as_array().unwrap().is_empty(), "{r}");
    }

    #[test]
    fn synchronize_restores_removed_versions_with_edits_and_undoes_it() {
        let dir = Scratch::new("restore");
        let a_path = dir.path("trip/a.png");
        write_png(&a_path, 24, 16, 1);
        write_png(&dir.path("trip/b.png"), 24, 16, 2);
        let mut s = Session::new().with_fs();
        s.execute("library.import", &json!({"paths": [dir.path("trip").to_string_lossy().into_owned()]})).unwrap();
        let a = photo_id(&s, "a.png");
        s.execute("photo.rate", &json!({"ids": [a.0], "rating": 4})).unwrap();
        s.execute("develop.set", &json!({"ids": [a.0], "control": "light.exposure", "value": 0.75})).unwrap();
        s.execute("photo.delete", &json!({"ids": [a.0]})).unwrap();
        let folder = dir.path("trip").to_string_lossy().into_owned();
        s.execute("folder.scanChanges", &json!({"path": folder})).unwrap();
        std::fs::remove_file(&a_path).unwrap();
        let stale = s.execute("folder.synchronize", &json!({"path": folder, "scanned": true, "restoreRemoved": true}));
        assert!(stale.is_err(), "removing a restorable file invalidates the cached scan: {stale:?}");
        s.execute("folder.scanChanges", &json!({"path": folder})).unwrap();
        let r = s.execute("folder.synchronize", &json!({"path": folder, "scanned": true, "restoreRemoved": true})).unwrap();
        assert_eq!(r["restored"].as_u64(), Some(0), "a missing file is not restored: {r}");
        assert!(s.catalog.photo(a).unwrap().deleted);

        write_png(&a_path, 24, 16, 1);
        s.execute("folder.scanChanges", &json!({"path": folder})).unwrap();
        let steps = s.undo.len();
        let r = s.execute("folder.synchronize", &json!({"path": folder, "scanned": true, "restoreRemoved": true})).unwrap();
        assert_eq!(r["restored"].as_u64(), Some(1), "{r}");
        assert_eq!(s.undo.len(), steps + 1, "restore is one undo step");
        let p = s.catalog.photo(a).unwrap();
        assert!(p.in_library());
        assert_eq!(p.rating, 4);
        assert_eq!(s.develop_of(a).unwrap().light.exposure, 0.75);

        let undo = s.execute("edit.undo", &json!({})).unwrap();
        assert_eq!(undo["undone"], "Synchronize Folder");
        assert!(s.catalog.photo(a).unwrap().deleted);
        assert_eq!(s.catalog.photo(a).unwrap().rating, 4);
        assert_eq!(s.develop_of(a).unwrap().light.exposure, 0.75);
    }

    #[test]
    fn synchronize_reloads_changed_originals_keeping_edits_and_undo_restores_facts() {
        let dir = Scratch::new("reload");
        let a_path = dir.path("trip/a.png");
        write_png(&a_path, 24, 16, 1);
        let mut s = Session::new().with_fs();
        s.execute("library.import", &json!({"paths": [dir.path("trip").to_string_lossy().into_owned()]})).unwrap();
        let a = photo_id(&s, "a.png");
        let original = (**s.catalog.photo(a).unwrap()).clone();
        s.execute("photo.rate", &json!({"ids": [a.0], "rating": 5})).unwrap();
        s.execute("develop.set", &json!({"ids": [a.0], "control": "light.exposure", "value": 0.6})).unwrap();
        write_png(&a_path, 40, 30, 7);
        std::fs::File::options().write(true).open(&a_path).unwrap().set_modified(SystemTime::now() - Duration::from_secs(3600)).unwrap();
        let changed_bytes = std::fs::read(&a_path).unwrap();
        let changed_modified = crate::files::modified_iso(&std::fs::metadata(&a_path).unwrap());
        assert_ne!(changed_modified, original.file_modified);
        let folder = dir.path("trip").to_string_lossy().into_owned();

        let r = s.execute("folder.scanChanges", &json!({"path": folder})).unwrap();
        assert_eq!(r["changed"].as_array().map(Vec::len), Some(1), "{r}");
        let steps = s.undo.len();
        let r = s.execute("folder.synchronize", &json!({"path": folder, "scanned": true})).unwrap();
        assert_eq!(r["reloaded"].as_u64(), Some(0), "reloading is opt-in: {r}");
        assert_eq!(s.undo.len(), steps);
        assert_eq!(s.catalog.photo(a).unwrap().width, original.width);

        s.execute("folder.scanChanges", &json!({"path": folder})).unwrap();
        let r = s.execute("folder.synchronize", &json!({"path": folder, "scanned": true, "reloadChanged": true})).unwrap();
        assert_eq!(r["reloaded"].as_u64(), Some(1), "{r}");
        assert!(r["failed"].as_array().unwrap().is_empty(), "{r}");
        let p = s.catalog.photo(a).unwrap();
        assert_eq!((p.width, p.height, p.file_size), (40, 30, changed_bytes.len() as u64));
        assert_eq!(p.content_hash, Some(lightcraft_preview::hash_bytes(&changed_bytes).to_string()));
        assert_eq!(p.file_modified, changed_modified);
        assert_eq!(p.rating, 5);
        assert_eq!(s.develop_of(a).unwrap().light.exposure, 0.6);

        let undo = s.execute("edit.undo", &json!({})).unwrap();
        assert_eq!(undo["undone"], "Synchronize Folder");
        let p = s.catalog.photo(a).unwrap();
        assert_eq!((p.width, p.height, p.file_size), (original.width, original.height, original.file_size));
        assert_eq!(p.content_hash, original.content_hash);
        assert_eq!(p.file_modified, original.file_modified);
        assert_eq!(p.rating, 5);
        assert_eq!(s.develop_of(a).unwrap().light.exposure, 0.6);
    }

    #[test]
    fn a_changed_original_that_cannot_be_read_is_reported_and_left_unchanged() {
        let dir = Scratch::new("reload-failed");
        let a_path = dir.path("trip/a.png");
        write_png(&a_path, 24, 16, 1);
        let mut s = Session::new().with_fs();
        s.execute("library.import", &json!({"paths": [dir.path("trip").to_string_lossy().into_owned()]})).unwrap();
        let a = photo_id(&s, "a.png");
        write_png(&a_path, 40, 30, 7);
        let folder = dir.path("trip").to_string_lossy().into_owned();
        s.execute("folder.scanChanges", &json!({"path": folder})).unwrap();
        let before = (**s.catalog.photo(a).unwrap()).clone();
        std::fs::remove_file(&a_path).unwrap();
        let steps = s.undo.len();
        let r = s.execute("folder.synchronize", &json!({"path": folder, "scanned": true, "reloadChanged": true})).unwrap();
        assert_eq!(r["reloaded"].as_u64(), Some(0), "{r}");
        assert_eq!(r["failed"].as_array().map(Vec::len), Some(1), "{r}");
        assert_eq!(s.undo.len(), steps);
        let p = s.catalog.photo(a).unwrap();
        assert_eq!((p.width, p.height, p.file_size), (before.width, before.height, before.file_size));
        assert_eq!((&p.content_hash, &p.file_modified), (&before.content_hash, &before.file_modified));
    }

    #[test]
    fn a_multi_category_synchronize_is_one_undo_step() {
        let dir = Scratch::new("combined");
        let a_path = dir.path("trip/a.png");
        let b_path = dir.path("trip/b.png");
        write_png(&a_path, 24, 16, 1);
        write_png(&b_path, 24, 16, 2);
        write_png(&dir.path("trip/c.png"), 24, 16, 3);
        let mut s = Session::new().with_fs();
        s.execute("library.import", &json!({"paths": [dir.path("trip").to_string_lossy().into_owned()]})).unwrap();
        let (a, b, c) = (photo_id(&s, "a.png"), photo_id(&s, "b.png"), photo_id(&s, "c.png"));
        s.execute("photo.rate", &json!({"ids": [a.0], "rating": 4})).unwrap();
        s.execute("photo.rate", &json!({"ids": [c.0], "rating": 3})).unwrap();
        s.execute("photo.delete", &json!({"ids": [c.0]})).unwrap();
        write_png(&a_path, 40, 30, 5);
        std::fs::File::options().write(true).open(&a_path).unwrap().set_modified(SystemTime::now() - Duration::from_secs(3600)).unwrap();
        std::fs::remove_file(&b_path).unwrap();
        write_png(&dir.path("trip/new.png"), 24, 16, 9);
        let folder = dir.path("trip").to_string_lossy().into_owned();
        let r = s.execute("folder.scanChanges", &json!({"path": folder})).unwrap();
        assert_eq!(r["new"].as_array().map(Vec::len), Some(1), "{r}");
        assert_eq!(r["changed"].as_array().map(Vec::len), Some(1), "{r}");
        assert_eq!(r["missing"].as_array().map(Vec::len), Some(1), "{r}");
        assert_eq!(r["restorable"].as_array().map(Vec::len), Some(1), "{r}");
        assert_eq!(r["missing"][0]["id"], b.0, "{r}");
        assert_eq!(r["restorable"][0]["id"], c.0, "{r}");

        let steps = s.undo.len();
        let r = s
            .execute(
                "folder.synchronize",
                &json!({
                    "path": folder,
                    "scanned": true,
                    "importNew": true,
                    "reloadChanged": true,
                    "restoreRemoved": true,
                    "removeMissing": true
                }),
            )
            .unwrap();
        assert_eq!(
            (r["imported"].as_u64(), r["reloaded"].as_u64(), r["restored"].as_u64(), r["removed"].as_u64()),
            (Some(1), Some(1), Some(1), Some(1)),
            "{r}"
        );
        assert!(r["failed"].as_array().unwrap().is_empty(), "{r}");
        assert_eq!(s.undo.len(), steps + 1, "every operation shares one undo step");
        let pa = s.catalog.photo(a).unwrap();
        assert_eq!((pa.width, pa.height, pa.rating, pa.deleted), (40, 30, 4, false));
        assert!(s.catalog.photo(b).unwrap().deleted);
        let pc = s.catalog.photo(c).unwrap();
        assert_eq!((pc.deleted, pc.rating), (false, 3));
        assert!(s.catalog.photos().any(|p| p.file_name == "new.png" && p.in_library()));

        let undo = s.execute("edit.undo", &json!({})).unwrap();
        assert_eq!(undo["undone"], "Synchronize Folder");
        let pa = s.catalog.photo(a).unwrap();
        assert_eq!((pa.width, pa.height, pa.rating), (24, 16, 4));
        assert!(s.catalog.photo(b).unwrap().in_library());
        let pc = s.catalog.photo(c).unwrap();
        assert_eq!((pc.deleted, pc.rating), (true, 3));
        assert!(!s.catalog.photos().any(|p| p.file_name == "new.png"));
    }

    #[test]
    fn changed_originals_use_length_and_modification_time_in_full_mode() {
        let dir = Scratch::new("changed-rule");
        let path = dir.path("original.bin");
        std::fs::write(&path, b"first-content").unwrap();
        let original = std::fs::metadata(&path).unwrap();
        let recorded_time = crate::files::modified_iso(&original).unwrap();
        let original_modified = original.modified().unwrap();
        let mut photo = Photo::new(PhotoId(1), Source::File { path: path.to_string_lossy().into_owned() }, "original.bin", "PNG", 2, 2, "2026-01-01");
        photo.file_size = 13;
        photo.file_modified = Some(recorded_time);
        let full = Listing { mode: SyncMode::Full, ..Default::default() };

        assert!(!changed_original(&photo, &full));
        let later = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(later).unwrap();
        assert!(changed_original(&photo, &full), "a changed modification time is a change");
        let mut dng = photo.clone();
        dng.format = "DNG".into();
        assert!(!changed_original(&dng, &full), "Convert to DNG leaves a raw's recorded time on the DNG");

        let fast = Listing { mode: SyncMode::Fast, ..Default::default() };
        assert!(!changed_original(&photo, &fast), "Fast mode leaves originals unchecked");

        std::fs::File::options().write(true).open(&path).unwrap().set_modified(original_modified).unwrap();
        assert!(!changed_original(&photo, &full));
        photo.file_size = 12;
        assert!(changed_original(&photo, &full), "a different byte length is a change, even with the old time");
    }
}
