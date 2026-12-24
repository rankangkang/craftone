//! Two independently editable originals from a single capture. Neither is a stack leader or a copy.
use crate::{Catalog, CatalogError, MediaKind, Op, Photo, PhotoId, Result, Source};
use std::collections::BTreeMap;

pub(crate) fn key(path: &str) -> Option<String> {
    let path = crate::query::folder_key(path);
    let (folder, file) = path.rsplit_once('/').map_or(("", path.as_str()), |(dir, file)| (&path[..=dir.len()], file));
    let (stem, extension) = file.rsplit_once('.')?;
    if stem.is_empty() || extension.is_empty() {
        return None;
    }
    Some(format!("{folder}{}", stem.to_lowercase()))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OriginalKind {
    Raw,
    Jpeg,
}

impl Photo {
    pub fn original_kind(&self) -> Option<OriginalKind> {
        if self.local || self.copy_of.is_some() || !matches!(self.source, Source::File { .. }) {
            return None;
        }
        match self.kind {
            MediaKind::Raw => Some(OriginalKind::Raw),
            MediaKind::Image if self.format.eq_ignore_ascii_case("jpeg") || self.format.eq_ignore_ascii_case("jpg") => Some(OriginalKind::Jpeg),
            _ => None,
        }
    }

    fn capture_key(&self) -> Option<String> {
        let Source::File { path } = &self.source else { return None };
        self.original_kind()?;
        if self.deleted {
            return None;
        }
        key(path)
    }

    /// Missing Exif fields are common on one side. A disagreement requires manual review.
    pub fn capture_conflicts(&self, other: &Photo) -> bool {
        fn different<T: PartialEq>(a: Option<T>, b: Option<T>) -> bool {
            a.zip(b).is_some_and(|(a, b)| a != b)
        }
        fn text_diff(a: &str, b: &str) -> bool {
            !a.trim().is_empty() && !b.trim().is_empty() && !a.trim().eq_ignore_ascii_case(b.trim())
        }
        let (a, b) = (&self.meta, &other.meta);
        different(self.captured.as_deref(), other.captured.as_deref())
            || text_diff(&a.camera, &b.camera)
            || text_diff(&a.serial_number, &b.serial_number)
            || different(a.iso, b.iso)
            || different(a.focal_mm, b.focal_mm)
            || different(a.aperture, b.aperture)
            || different(a.shutter_seconds(), b.shutter_seconds())
    }
}

impl Catalog {
    pub fn paired_original(&self, id: PhotoId) -> Option<PhotoId> {
        self.original_pairs.get(&id).copied()
    }

    /// Match existing library photos and pending additions in the same pass. Even photos
    /// outside the selection count towards ambiguity. Keep the order stable for previews.
    pub fn automatic_pairs<'a>(&'a self, candidates: impl IntoIterator<Item = &'a Photo>) -> Vec<(PhotoId, PhotoId)> {
        let mut groups: BTreeMap<String, BTreeMap<PhotoId, &Photo>> = BTreeMap::new();
        for p in candidates {
            if self.paired_original(p.id).is_none()
                && let Some(stem) = p.capture_key()
            {
                groups.entry(stem).or_default().insert(p.id, p);
            }
        }
        let mut pairs = Vec::new();
        for (stem, mut photos) in groups {
            for id in self.photos_at_stem(&stem) {
                if let Some(p) = self.photo(id)
                    && !p.deleted
                    && p.original_kind().is_some()
                {
                    photos.entry(id).or_insert(p.as_ref());
                }
            }
            if photos.len() != 2 {
                continue;
            }
            let mut entries = photos.into_values();
            let (Some(a), Some(b)) = (entries.next(), entries.next()) else { continue };
            let (raw, jpeg) = if a.kind == MediaKind::Raw { (a, b) } else { (b, a) };
            if raw.kind == MediaKind::Raw
                && jpeg.kind == MediaKind::Image
                && self.paired_original(raw.id).is_none()
                && self.paired_original(jpeg.id).is_none()
                && !raw.capture_conflicts(jpeg)
            {
                pairs.push((raw.id, jpeg.id));
            }
        }
        pairs
    }

    fn valid_pair(&self, raw: PhotoId, jpeg: PhotoId) -> bool {
        self.photo(raw).and_then(|p| p.original_kind()) == Some(OriginalKind::Raw)
            && self.photo(jpeg).and_then(|p| p.original_kind()) == Some(OriginalKind::Jpeg)
    }

    pub(super) fn apply_pair(&mut self, raw: PhotoId, jpeg: PhotoId, linked: bool) -> Result<Op> {
        if linked {
            if !self.valid_pair(raw, jpeg) || self.paired_original(raw).is_some() || self.paired_original(jpeg).is_some() {
                return Err(CatalogError::Invalid("Choose an unpaired RAW and an unpaired JPEG original".into()));
            }
            self.original_pairs.insert(raw, jpeg);
            self.original_pairs.insert(jpeg, raw);
        } else {
            if self.paired_original(raw) != Some(jpeg)
                || self.paired_original(jpeg) != Some(raw)
                || !self.photo(raw).is_some_and(|p| p.kind == MediaKind::Raw)
            {
                return Err(CatalogError::Invalid("These originals are not paired".into()));
            }
            self.original_pairs.remove(&raw);
            self.original_pairs.remove(&jpeg);
        }
        Ok(Op::PairOriginals { raw, jpeg, linked: !linked })
    }

    pub(super) fn repair_pairs(&mut self) -> bool {
        let old = std::mem::take(&mut self.original_pairs);
        for (&raw, &jpeg) in &old {
            if old.get(&jpeg) == Some(&raw) && self.valid_pair(raw, jpeg) {
                self.original_pairs.insert(raw, jpeg);
                self.original_pairs.insert(jpeg, raw);
            }
        }
        old.len() != self.original_pairs.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Journal, MemStore};

    fn original(n: u64, path: &str, kind: MediaKind) -> Photo {
        let format = if kind == MediaKind::Raw { "DNG" } else { "JPEG" };
        let mut p = Photo::new(PhotoId(n), Source::File { path: path.into() }, path, format, 8, 6, "2026-01-01");
        p.kind = kind;
        p
    }
    #[test]
    fn matching_checks_the_entire_folder_and_capture_evidence() {
        let mut c = Catalog::new();
        let raw = original(1, "/card/a.DNG", MediaKind::Raw);
        let mut jpg = original(2, "/card/A.jpg", MediaKind::Image);
        let another = original(3, "/other/A.jpg", MediaKind::Image);
        let mut copy = jpg.clone();
        copy.id = PhotoId(4);
        copy.copy_of = Some(jpg.id);
        assert!(c.automatic_pairs([&raw, &another, &copy]).is_empty());
        let mut raw = raw;
        raw.meta.iso = Some(100);
        c.apply(Op::AddPhoto { photo: Box::new(raw.clone()) }).unwrap();
        assert_eq!(c.automatic_pairs([&jpg]), [(raw.id, jpg.id)]);
        jpg.meta.iso = Some(200);
        assert!(c.automatic_pairs([&jpg]).is_empty());
        jpg.meta.iso = None;
        c.apply(Op::AddPhoto { photo: Box::new(original(5, "/card/A.jpeg", MediaKind::Image)) }).unwrap();
        assert!(c.automatic_pairs([&jpg]).is_empty());
    }
    #[test]
    fn old_snapshot_journal_replay_and_removing_both_originals_are_reversible() {
        let store = MemStore::new();
        let mut c = Catalog::new();
        let (raw, jpeg) = (PhotoId(1), PhotoId(2));
        for p in [original(1, "n.raw", MediaKind::Raw), original(2, "n.jpg", MediaKind::Image)] {
            c.apply(Op::AddPhoto { photo: Box::new(p) }).unwrap();
        }
        store.set(
            crate::journal::SNAPSHOT,
            format!(r#"{{"format":"lightcraft-catalog","version":14,"seq":2,"catalog":{}}}"#, c.to_snapshot()).into_bytes(),
        );
        let (mut journal, _, report) = Journal::open(Box::new(store.clone())).unwrap();
        assert_eq!(report.upgraded_from, Some(14));
        journal.append(&[Op::PairOriginals { raw, jpeg, linked: true }]).unwrap();
        drop(journal);
        let (mut journal, mut c, _) = Journal::open(Box::new(store.clone())).unwrap();
        assert_eq!(c.paired_original(jpeg), Some(raw));
        let undo = c.apply(Op::Batch { ops: vec![Op::RemovePhoto { id: jpeg }, Op::RemovePhoto { id: raw }] }).unwrap();
        assert!(c.paired_original(raw).is_none());
        c.apply(undo).unwrap();
        assert_eq!(c.paired_original(raw), Some(jpeg));
        journal.snapshot(&c).unwrap();
        drop(journal);
        let (_, c, _) = Journal::open(Box::new(store)).unwrap();
        assert_eq!(c.paired_original(jpeg), Some(raw));
    }
}
