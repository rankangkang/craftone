//! Selection-dependent menu reads shared by the native and in-window bars.
//! Cache only predicates that depend on membership and catalog revision.
//! Execution still checks the live command specification.
use lightcraft_engine::{
    CommandSpec, Session,
    catalog::{PhotoId, Source},
};
use std::cell::RefCell;

pub fn targets(s: &Session) -> &[PhotoId] {
    if s.selection.ids.is_empty() { s.selection.active.as_slice() } else { &s.selection.ids }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    library: u64,
    revision: u64,
    selection: u64,
    active: Option<PhotoId>,
    len: usize,
}

#[derive(Clone, Copy)]
pub struct Facts {
    pub deleted: bool,
    pub local_only: bool,
    pub file: bool,
}

impl Facts {
    fn read(s: &Session) -> Self {
        let ids = targets(s);
        let mut facts = Self { deleted: false, local_only: !ids.is_empty(), file: false };
        for id in ids {
            if let Some(p) = s.catalog.photo(*id) {
                facts.deleted |= p.deleted;
                facts.local_only &= p.local;
                facts.file |= matches!(p.source, Source::File { .. });
            } else {
                facts.local_only = false;
            }
            if facts.deleted && !facts.local_only && facts.file {
                break;
            }
        }
        facts.deleted |= s.active().and_then(|id| s.catalog.photo(id)).is_some_and(|p| p.deleted);
        facts
    }
}

#[derive(Default)]
struct Entry {
    stamp: Option<Stamp>,
    facts: Option<Facts>,
    enabled: Vec<(&'static str, bool)>,
}

#[derive(Default)]
pub struct Cache(RefCell<Entry>);

impl Cache {
    fn entry(&self, s: &Session, selection: u64) -> std::cell::RefMut<'_, Entry> {
        let stamp = Stamp {
            library: s.library_generation(),
            revision: s.catalog.revision,
            selection,
            active: s.selection.active,
            len: s.selection.ids.len(),
        };
        let mut entry = self.0.borrow_mut();
        if entry.stamp != Some(stamp) {
            entry.stamp = Some(stamp);
            entry.facts = None;
            entry.enabled.clear();
        }
        entry
    }

    pub fn facts(&self, s: &Session, selection: u64) -> Facts {
        if s.selection.ids.len() <= 16 {
            return Facts::read(s);
        }
        *self.entry(s, selection).facts.get_or_insert_with(|| Facts::read(s))
    }

    pub fn enabled(&self, s: &Session, selection: u64, spec: &CommandSpec) -> bool {
        // Do not cache activity, history, clipboard or other changing states.
        if s.selection.ids.len() <= 16
            || !matches!(
                spec.id,
                "album.addPhotos"
                    | "album.toggleTarget"
                    | "develop.updateProcess"
                    | "stack.ungroup"
                    | "stack.remove"
                    | "stack.setTop"
                    | "stack.moveUp"
                    | "stack.moveDown"
                    | "stack.split"
                    | "stack.toggle"
            )
        {
            return (spec.enabled)(s).is_ok();
        }
        let mut entry = self.entry(s, selection);
        if let Some((_, enabled)) = entry.enabled.iter().find(|(id, _)| *id == spec.id) {
            return *enabled;
        }
        let enabled = (spec.enabled)(s).is_ok();
        entry.enabled.push((spec.id, enabled));
        enabled
    }
}
