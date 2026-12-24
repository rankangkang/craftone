//! Local edits are ordered collections. A normal settings patch replaces arrays,
//! which is correct for curves and strokes, but loses unrelated masks and repairs.
use crate::{
    Result, Session,
    activity::TaskHandle,
    media::{SourceLevel, SourceRef, source_identity},
};
use lightcraft_catalog::{Op, Photo, PhotoId};
use lightcraft_develop::{DevelopSettings, LocalSync, Mask, MaskShape, SettingsGroup, Spot, SpotMode};
use lightcraft_geom::Point;
use lightcraft_pipeline::geometry::Frame;
use serde_json::{Value, json};
use std::hash::{BuildHasher, RandomState};
use std::sync::Arc;

#[derive(Clone)]
pub(crate) struct Origin {
    frame: Frame,
    pixels: PixelIdentity,
}

/// A saved smart grid is defined on a particular decoded raster. These are
/// properties of that raster, not of the user's crop or geometry settings.
#[derive(Clone, PartialEq)]
struct PixelIdentity {
    valid: bool,
    size: (u32, u32),
    source: lightcraft_preview::Hash128,
    format: String,
    preview: bool,
    checked: String,
    lens: u64,
}

impl PixelIdentity {
    fn of(photo: &Photo) -> Self {
        Self {
            valid: photo.content_hash.as_ref().is_none_or(|s| !s.trim().is_empty()),
            size: (photo.width, photo.height),
            source: source_identity(photo),
            format: photo.format.to_ascii_lowercase(),
            preview: photo.preview_only.is_some(),
            checked: photo.preview_checked.clone(),
            lens: fingerprint(&photo.embedded_lens),
        }
    }
}

impl Origin {
    fn new(s: &Session, id: PhotoId, d: &DevelopSettings) -> Option<Self> {
        let ph = s.catalog.photo(id)?;
        let mut frame = s.mask_frame(id, d)?;
        frame.masks_on_photo = true;
        Some(Self { frame, pixels: PixelIdentity::of(ph) })
    }

    fn same_pixels(&self, other: &Self) -> bool {
        self.frame.src_w == other.frame.src_w && self.frame.src_h == other.frame.src_h && self.pixels.valid && self.pixels == other.pixels
    }
}

// A stable digest across restarts, independent of the Rust standard library's hasher.
fn fingerprint(item: &impl serde::Serialize) -> u64 {
    serde_json::to_vec(item).unwrap_or_default().iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ *b as u64).wrapping_mul(0x0100_0000_01b3))
}

trait Item: Clone + serde::Serialize {
    fn link(&self) -> Option<LocalSync>;
    fn set_link(&mut self, link: Option<LocalSync>);

    fn digest(&self) -> u64 {
        let mut item = self.clone();
        item.set_link(None);
        fingerprint(&item)
    }
}

impl Item for Mask {
    fn link(&self) -> Option<LocalSync> {
        self.sync
    }
    fn set_link(&mut self, link: Option<LocalSync>) {
        self.sync = link;
    }
}
impl Item for Spot {
    fn link(&self) -> Option<LocalSync> {
        self.sync
    }
    fn set_link(&mut self, link: Option<LocalSync>) {
        self.sync = link;
    }
}

// Old recipes get the same identities in the copy snapshot and immediately before
// their first edit. Never mutate the catalog just because the user pressed Copy.
pub(super) fn identify(id: PhotoId, d: &mut DevelopSettings) {
    fn legacy(id: PhotoId, items: &mut [impl Item]) {
        for (i, item) in items.iter_mut().enumerate() {
            if item.link().is_none() {
                item.set_link(Some(LocalSync { key: fingerprint(&(id.0, i, item.digest())), received: None }));
            }
        }
    }
    legacy(id, &mut d.masks);
    legacy(id, &mut d.spots);
}

pub(super) fn fresh(id: PhotoId, revision: u64, index: usize) -> LocalSync {
    LocalSync { key: RandomState::new().hash_one((id.0, revision, index)), received: None }
}

pub(super) fn copy(s: &Session, id: PhotoId, groups: &[SettingsGroup]) -> (Value, Option<Origin>) {
    let d = s.develop_of(id).unwrap_or_default();
    if !groups.iter().any(|g| matches!(g, SettingsGroup::Masks | SettingsGroup::Spots)) {
        return (lightcraft_develop::extract_groups(&d, groups), None);
    }
    let mut snapshot = (*d).clone();
    identify(id, &mut snapshot);
    s.attach_masks(id, &d, &mut snapshot);
    (lightcraft_develop::extract_groups(&snapshot, groups), Origin::new(s, id, &d))
}

#[derive(Default, serde::Serialize)]
pub(crate) struct Counts {
    added: usize,
    updated: usize,
    conflicts: usize,
    skipped: usize,
    removed: usize,
    unlinked: usize,
    unchanged: usize,
    incompatible: usize,
    outside: usize,
    unavailable: usize,
    no_source: usize,
}

#[derive(Default, serde::Serialize)]
pub(crate) struct Report {
    #[serde(flatten)]
    total: Counts,
    photos: Vec<PhotoReport>,
}

#[derive(serde::Serialize)]
struct PhotoReport {
    photo: PhotoId,
    masks: Counts,
    spots: Counts,
}

impl Report {
    fn add(&mut self, photo: PhotoId, masks: Counts, spots: Counts) {
        for c in [&masks, &spots] {
            self.total.added += c.added;
            self.total.updated += c.updated;
            self.total.removed += c.removed;
            self.total.skipped += c.skipped;
            self.total.conflicts += c.conflicts;
            self.total.unlinked += c.unlinked;
            self.total.unchanged += c.unchanged;
            self.total.incompatible += c.incompatible;
            self.total.outside += c.outside;
            self.total.unavailable += c.unavailable;
            self.total.no_source += c.no_source;
        }
        self.photos.push(PhotoReport { photo, masks, spots });
    }

    pub(crate) fn has_warnings(&self) -> bool {
        self.total.unlinked + self.total.conflicts + self.total.skipped > 0
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Merge,
    Replace,
    Linked,
}

/// Only the recipient of a previous transfer may be updated. In particular,
/// sending a modified copy back to the original cannot overwrite its author.
fn merge<T: Item>(items: &mut Vec<T>, incoming: &[T], mode: Mode, counts: &mut Counts, mut adapt: impl FnMut(&T, Option<&T>) -> Option<T>) {
    let mut positions = std::collections::HashMap::new();
    if mode != Mode::Replace {
        for (i, item) in items.iter().enumerate() {
            if let Some(link) = item.link() {
                positions.insert(link.key, i);
            }
        }
    }
    let mut replacement = Vec::new();
    for src in incoming {
        let Some(LocalSync { key, .. }) = src.link() else {
            counts.skipped += 1;
            continue;
        };
        let index = positions.get(&key).copied();
        if index.is_none() && mode == Mode::Linked {
            counts.unlinked += 1;
            continue;
        }
        let existing = index.and_then(|i| items.get(i));
        let sent = src.digest();
        if let Some(prev) = existing {
            let Some([last_sent, written]) = prev.link().and_then(|l| l.received) else {
                if prev.digest() != sent {
                    counts.conflicts += 1;
                } else {
                    counts.unchanged += 1;
                }
                continue;
            };
            if prev.digest() != written {
                counts.conflicts += 1;
                continue;
            }
            if sent == last_sent {
                counts.unchanged += 1;
                continue;
            }
        }
        let Some(mut next) = adapt(src, existing) else {
            counts.skipped += 1;
            continue;
        };
        next.set_link(Some(LocalSync { key, received: Some([sent, next.digest()]) }));
        if mode == Mode::Replace {
            replacement.push(next);
        } else if let Some(i) = index {
            items[i] = next;
            counts.updated += 1;
        } else {
            positions.insert(key, items.len());
            items.push(next);
            counts.added += 1;
        }
    }
    if mode == Mode::Replace {
        if replacement.len() == incoming.len() {
            counts.removed += items.len();
            counts.added += replacement.len();
            *items = replacement;
        } else {
            counts.skipped += replacement.len();
        }
    }
}

fn masks(d: &mut DevelopSettings, incoming: &[Mask], mode: Mode, counts: &mut Counts, from: &Origin, to: &Origin) {
    let mut next = d.next_mask_id();
    let mut used: std::collections::HashSet<_> = d.masks.iter().map(|m| m.id).collect();
    let turn = crate::orientation_change(from.frame.orient, to.frame.orient);
    let mut incompatible = 0;
    merge(&mut d.masks, incoming, mode, counts, |m, prev| {
        // A subtract/intersect component cannot safely be dropped on its own.
        if !from.same_pixels(to)
            && m.components.iter().any(|c| {
                matches!(
                    c.shape,
                    MaskShape::Object { .. }
                        | MaskShape::Prompt { .. }
                        | MaskShape::People { .. }
                        | MaskShape::DepthRange { .. }
                        | MaskShape::Landscape { .. }
                        | MaskShape::Sky
                        | MaskShape::Subject
                        | MaskShape::Background
                )
            })
        {
            incompatible += 1;
            return None;
        }
        let mut item = m.clone();
        if let Some(t) = turn {
            lightcraft_pipeline::mask_space::turn(&mut item, t);
        }
        if let Some(old) = prev {
            item.id = old.id;
        } else if mode != Mode::Replace {
            while !used.insert(next) {
                next = next.checked_add(1).unwrap_or(1);
            }
            item.id = next;
        }
        Some(item)
    });
    counts.incompatible += incompatible;
}

pub(crate) fn linked(
    s: &Session,
    source: PhotoId,
    new: &DevelopSettings,
    old: &DevelopSettings,
    target: PhotoId,
    d: &mut DevelopSettings,
    report: &mut Report,
) {
    let (Some(from), Some(to)) = (Origin::new(s, source, new), Origin::new(s, target, d)) else {
        report.add(target, Counts { skipped: 1, ..Default::default() }, Counts::default());
        return;
    };
    let mut changed: Vec<_> = new.masks.iter().filter(|m| m.sync.is_some() && !old.masks.contains(m)).cloned().collect();
    for mask in &mut changed {
        lightcraft_pipeline::mask_space::attach(mask, &from.frame);
    }
    let mut counts = Counts::default();
    masks(d, &changed, Mode::Linked, &mut counts, &from, &to);
    if !changed.is_empty() {
        report.add(target, counts, Counts::default());
    }
}

fn auto_pick(spot: &Spot) -> bool {
    spot.mode != SpotMode::Fill && (spot.auto_source == Some(true) || (spot.auto_source.is_none() && spot.source_offset.is_none()))
}

fn map_spot(src: &Spot, from: &Frame, to: &Frame) -> Option<Spot> {
    let map = |point: Point| {
        let mut p = from.norm_to_mask(point);
        if !(0.0..=1.0).contains(&p.x) || !(0.0..=1.0).contains(&p.y) {
            return None;
        }
        if let Some(t) = crate::orientation_change(from.orient, to.orient) {
            let (x, y) = t.map(p.x, p.y, 1., 1.);
            p = Point::new(x, y);
        }
        let q = to.mask_to_norm(p);
        ((0.0..=1.0).contains(&q.x) && (0.0..=1.0).contains(&q.y)).then_some(q)
    };
    let mut spot = src.clone();
    spot.points = src.points.iter().copied().map(map).collect::<Option<_>>()?;
    if src.points.is_empty() {
        return None;
    }
    if src.mode != SpotMode::Fill && !auto_pick(src) {
        let offset = src.source_offset?;
        let p = src.points.first()?;
        let q = spot.points.first()?;
        let pin = map(Point::new(p.x + offset.x, p.y + offset.y))?;
        let delta = Point::new(pin.x - q.x, pin.y - q.y);
        // The stored model has one normalized offset per stroke. Do not
        // copy a manual pin whose remaining samples would read off-frame.
        for t in &spot.points {
            let source = Point::new(t.x + delta.x, t.y + delta.y);
            let on_photo = to.norm_to_mask(source);
            if ![source.x, source.y, on_photo.x, on_photo.y].iter().all(|v| (0.0..=1.0).contains(v)) {
                return None;
            }
        }
        spot.source_offset = Some(delta);
    }
    Some(spot)
}

/// Captured on the command thread, before any target images are loaded.
pub struct PreparedTransfer {
    command: &'static str,
    label: &'static str,
    mode: Mode,
    preview: bool,
    origin: Option<Origin>,
    patch: Value,
    incoming: Option<Vec<Mask>>,
    repairs: Option<Vec<Spot>>,
    snapshot: Snapshot,
    targets: Vec<Target>,
    previous: Option<PhotoId>,
}

struct Target {
    id: PhotoId,
    before: Arc<DevelopSettings>,
    source: Option<(SourceRef, lightcraft_pipeline::SourceInfo)>,
    geometry: Option<Geometry>,
    /// A scan read with the target's post-paste settings for a conversion that needs its own measurement.
    measure: Option<crate::media::FrameRead>,
}

struct Geometry {
    width: usize,
    height: usize,
    lens: Option<Box<lightcraft_develop::EmbeddedLens>>,
    pixels: PixelIdentity,
}

impl Geometry {
    fn origin(&self, d: &DevelopSettings) -> Origin {
        let mut frame = Frame::with_lens(self.width, self.height, &d.effective(), false, self.lens.as_deref());
        frame.masks_on_photo = true;
        Origin { frame, pixels: self.pixels.clone() }
    }
}

struct Snapshot {
    library: u64,
    revision: u64,
    clipboard: Option<u64>,
    photos: Vec<(PhotoId, PixelIdentity, Arc<DevelopSettings>)>,
}

pub struct CompletedTransfer {
    snapshot: Snapshot,
    command: &'static str,
    label: &'static str,
    preview: bool,
    keep: crate::LensBlurKeep,
    changes: Vec<(PhotoId, DevelopSettings)>,
    not_measured: Vec<(PhotoId, String)>,
    report: Report,
    previous: Option<PhotoId>,
}

pub fn prepare_transfer(s: &mut Session, command: &str, p: &Value) -> Result<PreparedTransfer> {
    use super::develop::groups_param;
    let spec = super::find_command(command).ok_or_else(|| crate::EngineError::UnknownCommand(command.into()))?;
    (spec.enabled)(s).map_err(|why| crate::EngineError::Disabled(command.into(), why))?;
    let groups = groups_param(p, command)?;
    let (cmd, label, source, ids, mut patch, origin) = match command {
        "develop.paste" => {
            let mut clip = s.clipboard.clone().ok_or_else(|| super::bad(command, "no copied settings"))?;
            if let Some(only) = groups {
                let only: Vec<_> = only.into_iter().filter(|g| s.copy_groups.contains(g)).collect();
                let full = lightcraft_develop::apply_partial(&DevelopSettings::default(), &clip, 1.);
                clip = lightcraft_develop::extract_groups(&full, &only);
            }
            ("develop.paste", "Paste Settings", None, s.targets(p)?, clip, s.clipboard_origin.clone())
        }
        "develop.pastePrevious" => {
            let prev = s
                .previous_active
                .filter(|id| s.catalog.photo(*id).is_some_and(|ph| !ph.deleted))
                .ok_or_else(|| super::bad(command, "no previous photo"))?;
            let (patch, origin) = copy(s, prev, &groups.unwrap_or_else(|| s.copy_groups.clone()));
            let ids = s.targets(p)?.into_iter().filter(|id| *id != prev).collect();
            ("develop.pastePrevious", "Paste from Previous", Some(prev), ids, patch, origin)
        }
        "develop.sync" => {
            let id = s.active().ok_or_else(|| super::bad(command, "no active photo"))?;
            let (patch, origin) = copy(s, id, &groups.unwrap_or_else(SettingsGroup::default_copy));
            let ids = s.selection.ids.iter().copied().filter(|x| *x != id).collect();
            ("develop.sync", "Sync Settings", Some(id), ids, patch, origin)
        }
        _ => return Err(super::bad(command, "not a transfer command")),
    };
    let mode = match p.get("localMode") {
        None => Mode::Merge,
        Some(v) if v == "merge" => Mode::Merge,
        Some(v) if v == "replace" => Mode::Replace,
        _ => return Err(super::bad(cmd, "localMode must be merge or replace")),
    };
    let preview = match p.get("preview") {
        None => false,
        Some(v) => v.as_bool().ok_or_else(|| super::bad(cmd, "preview must be a boolean"))?,
    };
    let obj = patch.as_object_mut().ok_or_else(|| super::bad(cmd, "invalid settings"))?;
    let incoming: Option<Vec<Mask>> = obj.remove("masks").map(serde_json::from_value).transpose().map_err(|e| super::bad(cmd, format!("{e}")))?;
    let repairs: Option<Vec<Spot>> = obj.remove("spots").map(serde_json::from_value).transpose().map_err(|e| super::bad(cmd, format!("{e}")))?;
    let measure_conversion = patch
        .get("negative")
        .and_then(Value::as_object)
        .is_some_and(|n| !n.contains_key("measured") && n.keys().any(|k| !lightcraft_develop::presets::MEASUREMENT_KEYS.contains(&k.as_str())));
    let local = incoming.is_some() || repairs.is_some();
    if local && origin.is_none() {
        return Err(super::bad(cmd, "missing source geometry"));
    }
    let pick = repairs.as_ref().is_some_and(|items| items.iter().any(auto_pick));
    let mut snapshot = Snapshot {
        library: s.library_generation(),
        revision: s.catalog.revision,
        clipboard: (cmd == "develop.paste").then_some(s.clipboard_generation()),
        photos: vec![],
    };
    let mut targets = Vec::with_capacity(ids.len());
    let mut measure_asked = Vec::new();
    let mut measure_at = Vec::new();
    for id in ids.into_iter().chain(source) {
        let photo = s.catalog.photo(id).ok_or_else(|| super::bad(cmd, "missing transfer photo"))?;
        let before = s.develop_of(id).ok_or_else(|| super::bad(cmd, "missing settings"))?;
        snapshot.photos.push((id, PixelIdentity::of(photo), before.clone()));
        if Some(id) == source {
            continue;
        }
        let measure = measure_conversion
            .then(|| lightcraft_develop::apply_partial(&before, &patch, 1.0))
            .filter(|d| d.negative.enabled && d.negative.measured.is_none());
        let geometry = local.then(|| Geometry {
            width: photo.width.max(1) as usize,
            height: photo.height.max(1) as usize,
            lens: photo.embedded_lens.clone(),
            pixels: PixelIdentity::of(photo),
        });
        let source = if pick {
            let reader = s.media.source_ref(photo, SourceLevel::Thumb);
            Some((reader, s.source_info(id)))
        } else {
            None
        };
        let at = targets.len();
        targets.push(Target { id, before, source, geometry, measure: None });
        if let Some(after) = measure {
            measure_asked.push((id, Some(Arc::new(after))));
            measure_at.push(at);
        }
    }
    if !measure_asked.is_empty() {
        let reads = s.frame_reads(&measure_asked, super::negative::SCAN);
        for (at, read) in measure_at.into_iter().zip(reads) {
            targets[at].measure = Some(read);
        }
    }
    Ok(PreparedTransfer {
        command: cmd,
        label,
        mode,
        preview,
        origin,
        patch,
        incoming,
        repairs,
        snapshot,
        targets,
        previous: source.filter(|_| cmd == "develop.pastePrevious"),
    })
}

/// Resolve the targets once. An inline edit must still follow the normal
/// journal and waiting-command rules, with its original parameters.
pub enum TransferStart {
    Applied(Value),
    Worker(Box<PreparedTransfer>),
}

pub fn start_transfer(s: &mut Session, command: &str, p: &Value) -> Result<TransferStart> {
    let spec = s.checked_command(command, p)?;
    let plan = prepare_transfer(s, command, p)?;
    if plan.needs_worker() {
        return Ok(TransferStart::Worker(Box::new(plan)));
    }
    let result = s.run_command(command, spec.journal.then_some(p), |s| plan.run(None)?.apply(s));
    s.start_waiting();
    result.map(TransferStart::Applied)
}

impl PreparedTransfer {
    pub fn len(&self) -> usize {
        self.targets.len()
    }
    pub fn needs_worker(&self) -> bool {
        (self.len() > 8 && (self.incoming.is_some() || self.repairs.is_some())) || self.targets.iter().any(|t| t.source.is_some())
    }
    pub fn is_empty(&self) -> bool {
        self.targets.is_empty()
    }

    pub fn run(self, progress: Option<&TaskHandle>) -> Result<CompletedTransfer> {
        let Self { command, label, mode, preview, origin, patch, incoming, repairs, snapshot, targets, previous } = self;
        let keep = crate::LensBlurKeep::of_partial(&patch);
        let mut changes = Vec::new();
        let mut not_measured = Vec::new();
        let mut report = Report::default();
        let total = targets.len() as u64;
        let check = || {
            if progress.is_some_and(TaskHandle::is_cancelled) { Err(crate::EngineError::Other("Settings transfer cancelled".into())) } else { Ok(()) }
        };
        for (i, Target { id, before: old, source, geometry, measure }) in targets.into_iter().enumerate() {
            check()?;
            let mut d = lightcraft_develop::apply_partial(&old, &patch, 1.);
            if let (Some(from), Some(geometry)) = (origin.as_ref(), geometry) {
                let to = geometry.origin(&d);
                let (mut mask_counts, mut spot_counts) = (Counts::default(), Counts::default());
                let mut identified = d.clone();
                identify(id, &mut identified);
                if let Some(items) = &incoming {
                    let before = identified.masks.clone();
                    masks(&mut identified, items, mode, &mut mask_counts, from, &to);
                    if identified.masks != before {
                        d.masks = identified.masks;
                        if mode == Mode::Replace {
                            d.lens_blur.focus_mask = None;
                        }
                    }
                }
                if let Some(items) = &repairs {
                    let before = identified.spots.clone();
                    // Load lazily, once per target. In particular, a preview must not
                    // record new RAW metadata or mutate the catalog via source_now.
                    let mut picker = None;
                    let (mut outside, mut unavailable, mut no_source) = (0, 0, 0);
                    merge(&mut identified.spots, items, mode, &mut spot_counts, |src, _| {
                        let Some(mut spot) = map_spot(src, &from.frame, &to.frame) else {
                            outside += 1;
                            return None;
                        };
                        if auto_pick(&spot) {
                            spot.auto_source = Some(true);
                            spot.source_offset = None;
                            let prepared = picker.get_or_insert_with(|| {
                                let (reader, fallback) = source.as_ref()?;
                                let loaded = reader.load_source().ok()?;
                                let info = loaded.info_or(fallback.clone());
                                Some(lightcraft_pipeline::spots::SourcePicker::new(&loaded.image, &info, &d))
                            });
                            let Some(prepared) = prepared else {
                                unavailable += 1;
                                return None;
                            };
                            let Some(offset) = prepared.pick(&spot, None) else {
                                no_source += 1;
                                return None;
                            };
                            spot.source_offset = Some(offset);
                        }
                        Some(spot)
                    });
                    spot_counts.outside = outside;
                    spot_counts.unavailable = unavailable;
                    spot_counts.no_source = no_source;
                    if identified.spots != before {
                        d.spots = identified.spots;
                    }
                }
                report.add(id, mask_counts, spot_counts);
            }
            if let Some(read) = measure
                && d.negative.enabled
                && d.negative.measured.is_none()
            {
                match read.load() {
                    Ok(loaded) => match super::negative::measure_loaded(&loaded.image, &d, "paste") {
                        Ok(measured) => d.negative.measured = Some(measured),
                        Err(u) => not_measured.push((id, u.why)),
                    },
                    Err(why) => not_measured.push((id, why)),
                }
            }
            // An ordinary Paste is a history step even when the requested
            // settings already match. Repeating linked local edits stays idempotent.
            if d != *old || (command == "develop.paste" && incoming.is_none() && repairs.is_none()) {
                changes.push((id, d));
            }
            if let Some(progress) = progress {
                progress.progress(i as u64 + 1, total);
            }
        }
        check()?;
        Ok(CompletedTransfer { snapshot, command, label, preview, keep, changes, not_measured, report, previous })
    }
}

impl CompletedTransfer {
    pub fn submit(self, s: &mut Session) -> Result<Value> {
        s.execute_fn(self.command, |s| self.apply(s))
    }

    pub fn apply(self, s: &mut Session) -> Result<Value> {
        let Self { snapshot, command, label, preview, keep, changes, not_measured, report, previous } = self;
        if s.library_generation() != snapshot.library
            || s.catalog.revision != snapshot.revision
            || snapshot.clipboard.is_some_and(|g| g != s.clipboard_generation())
            || snapshot.photos.iter().any(|(id, key, before)| {
                s.catalog.photo(*id).is_none_or(|p| PixelIdentity::of(p) != *key) || s.develop_of(*id).is_none_or(|d| d != *before)
            })
        {
            return Err(super::bad(command, "The library or copied settings changed. No settings applied."));
        }
        let changed = changes.len();
        if !preview && changed != 0 {
            let ops = changes
                .into_iter()
                .map(|(id, d)| s.develop_op_with_lens_blur(id, d, label, keep).ok_or_else(|| super::bad(command, "photo removed during transfer")))
                .collect::<Result<Vec<_>>>()?;
            s.commit(label, Op::Batch { ops })?;
        }
        let mut result = json!({"changed":changed,"local":report,"preview":preview});
        if let Some(id) = previous {
            result["from"] = json!(id.0);
        }
        if !not_measured.is_empty() {
            result["notMeasured"] = super::negative::not_measured_json(&not_measured);
        }
        Ok(result)
    }
}

pub(super) fn apply(s: &mut Session, p: &Value, command: &str) -> Result<Value> {
    prepare_transfer(s, command, p)?.run(None)?.apply(s)
}
