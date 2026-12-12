//! Local edits are ordered collections. A normal settings patch replaces arrays,
//! which is correct for curves and strokes, but loses unrelated masks and repairs.
use crate::{Result, Session};
use lightcraft_catalog::{Op, PhotoId, Source};
use lightcraft_develop::{DevelopSettings, LocalSync, Mask, MaskShape, SettingsGroup, Spot, SpotMode};
use lightcraft_geom::Point;
use lightcraft_pipeline::geometry::Frame;
use serde_json::{Value, json};
use std::hash::{BuildHasher, RandomState};

#[derive(Clone)]
pub(crate) struct Origin {
    frame: Frame,
    source: Source,
    hash: Option<String>,
}

impl Origin {
    fn new(s: &Session, id: PhotoId, d: &DevelopSettings) -> Option<Self> {
        let ph = s.catalog.photo(id)?;
        let mut frame = s.mask_frame(id, d)?;
        frame.masks_on_photo = true;
        Some(Self { frame, source: ph.source.clone(), hash: ph.content_hash.clone() })
    }

    fn same_pixels(&self, other: &Self) -> bool {
        self.frame.src_w == other.frame.src_w
            && self.frame.src_h == other.frame.src_h
            && match (&self.hash, &other.hash) {
                (Some(a), Some(b)) => !a.is_empty() && a == b,
                _ => self.source == other.source,
            }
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
    merge(&mut d.masks, incoming, mode, counts, |m, prev| {
        // A subtract/intersect component cannot safely be dropped on its own.
        if !from.same_pixels(to)
            && m.components.iter().any(|c| {
                matches!(
                    c.shape,
                    MaskShape::Object { .. }
                        | MaskShape::Prompt { .. }
                        | MaskShape::People { .. }
                        | MaskShape::Landscape { .. }
                        | MaskShape::Sky
                        | MaskShape::Subject
                        | MaskShape::Background
                )
            })
        {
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

fn map_spot(src: &Spot, from: &Frame, to: &Frame) -> Option<Spot> {
    let map = |point: Point| {
        let mut p = from.norm_to_mask(point);
        if let Some(t) = crate::orientation_change(from.orient, to.orient) {
            let (x, y) = t.map(p.x, p.y, 1., 1.);
            p = Point::new(x, y);
        }
        let q = to.mask_to_norm(p);
        ((0.0..=1.0).contains(&q.x) && (0.0..=1.0).contains(&q.y)).then_some(q)
    };
    let mut spot = src.clone();
    spot.points = src.points.iter().copied().map(map).collect::<Option<_>>()?;
    if src.auto_source != Some(true)
        && let Some(offset) = src.source_offset
    {
        let p = src.points.first()?;
        let q = spot.points.first()?;
        let pin = map(Point::new(p.x + offset.x, p.y + offset.y))?;
        spot.source_offset = Some(Point::new(pin.x - q.x, pin.y - q.y));
    }
    Some(spot)
}

pub(super) fn apply(
    s: &mut Session,
    ids: Vec<PhotoId>,
    mut patch: Value,
    origin: Option<Origin>,
    p: &Value,
    cmd: &str,
    label: &str,
) -> Result<Value> {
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
    let mut ops = Vec::new();
    let mut report = Report::default();
    for id in ids {
        let Some(old) = s.develop_of(id) else { continue };
        let mut d = lightcraft_develop::apply_partial(&old, &patch, 1.);
        if incoming.is_some() || repairs.is_some() {
            let (Some(from), Some(to)) = (origin.as_ref(), Origin::new(s, id, &d)) else { return Err(super::bad(cmd, "missing source geometry")) };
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
                merge(&mut identified.spots, items, mode, &mut spot_counts, |src, _| {
                    let mut spot = map_spot(src, &from.frame, &to.frame)?;
                    if spot.auto_source == Some(true) && spot.mode != SpotMode::Fill {
                        spot.source_offset = None;
                        let prepared = picker.get_or_insert_with(|| {
                            let photo = s.catalog.photo(id)?;
                            let loaded = s.media.source_ref(photo, crate::media::SourceLevel::Thumb).load_source().ok()?;
                            let info = loaded.info_or(s.source_info(id));
                            Some(lightcraft_pipeline::spots::SourcePicker::new(&loaded.image, &info, &d))
                        });
                        spot.source_offset = Some(prepared.as_ref()?.pick(&spot, None)?);
                    }
                    Some(spot)
                });
                if identified.spots != before {
                    d.spots = identified.spots;
                }
            }
            report.add(id, mask_counts, spot_counts);
        }
        if d != *old
            && let Some(op) = s.develop_op(id, d, label)
        {
            ops.push(op);
        }
    }
    let changed = ops.len();
    if !preview && changed != 0 {
        s.commit(label, Op::Batch { ops })?;
    }
    Ok(json!({"changed": changed, "local": report, "preview": preview}))
}
