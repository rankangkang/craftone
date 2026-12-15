//! Review decisions use the live selection and the engine's current view.
//! Plans are submitted once via library.select by the composing shell.
use lightcraft_engine::{
    Selection, Session,
    catalog::{PhotoId, StackId},
};
use lightcraft_workspace_api::Side;
use std::{collections::HashSet, sync::Arc};

pub type Pair = (PhotoId, PhotoId);

pub fn pair(s: &mut Session, current: Option<(u64, u64)>) -> Option<Pair> {
    if let Some((a, b)) = current
        && a != b
        && [a, b].into_iter().all(|id| s.catalog.photo(PhotoId(id)).is_some_and(|p| !p.deleted))
    {
        return Some((PhotoId(a), PhotoId(b)));
    }
    let vis = s.visible_shared().1;
    let sel = s.active().or(vis.first().copied())?;
    let cand = s.selection.ids.iter().copied().find(|x| *x != sel).or_else(|| {
        let i = vis.iter().position(|x| *x == sel)?;
        vis.get(i + 1).or(i.checked_sub(1).and_then(|j| vis.get(j))).copied()
    })?;
    Some((sel, cand))
}

pub fn selection(s: &Session, (a, b): Pair, active: PhotoId, scoped: bool) -> Selection {
    let mut next = if scoped { s.selection.clone() } else { Selection::default() };
    include_pair(&mut next, (a, b));
    next.active = Some(active);
    next
}

fn include_pair(next: &mut Selection, (a, b): Pair) {
    for id in [a, b] {
        if !next.contains(id) {
            next.ids.push(id);
        }
    }
}

pub fn modify(s: &Session, pair: Pair, id: PhotoId, range: bool, order: &[PhotoId]) -> Selection {
    let mut next = s.selection.clone();
    if range {
        next.extend_to(id, order);
    } else {
        next.toggle(id);
    }
    include_pair(&mut next, pair);
    next.active = s.active().filter(|a| next.contains(*a)).or(Some(pair.1));
    next
}

pub fn replace((a, b): Pair, id: PhotoId, side: Side) -> Pair {
    match (side, id == a, id == b) {
        (Side::Reference, _, true) | (Side::Candidate, true, _) => (b, a),
        (_, true, _) | (_, _, true) => (a, b),
        (Side::Reference, _, _) => (id, b),
        (Side::Candidate, _, _) => (a, id),
    }
}

/// Step without allocating another array minus the reference.
pub fn step(order: &[PhotoId], (a, b): Pair, d: isize) -> Option<PhotoId> {
    let at = order.iter().position(|id| *id == b)?;
    let mut i = at;
    for _ in 0..d.unsigned_abs() {
        let Some(mut next) = i.checked_add_signed(d.signum()) else { break };
        if order.get(next) == Some(&a) {
            let Some(j) = next.checked_add_signed(d.signum()) else { break };
            next = j;
        }
        if next >= order.len() {
            break;
        }
        i = next;
    }
    order.get(i).copied()
}

pub fn neighbour(order: &[PhotoId], id: PhotoId) -> Option<PhotoId> {
    let i = order.iter().position(|x| *x == id)?;
    order.get(i + 1).or_else(|| order.get(i.checked_sub(1)?)).copied()
}

#[derive(Clone, Debug, Default)]
pub struct SavedScope(Option<(u64, Vec<PhotoId>)>);

pub fn toggle_scope(
    s: &mut Session,
    pair: Pair,
    scope: bool,
    saved: &SavedScope,
    group: Option<Arc<[PhotoId]>>,
) -> Result<(Selection, Pair, SavedScope), String> {
    let library = s.library_generation();
    if !scope {
        return Ok((selection(s, pair, pair.1, false), pair, SavedScope(Some((library, s.selection.ids.clone())))));
    }
    let available: HashSet<_> = group.unwrap_or_else(|| s.visible_shared().1).iter().copied().collect();
    let mut ids: Vec<_> =
        saved.0.as_ref().filter(|(l, _)| *l == library).into_iter().flat_map(|(_, v)| v).copied().filter(|id| available.contains(id)).collect();
    if ids.len() < 2 {
        ids = s.selection.ids.iter().copied().filter(|id| available.contains(id)).collect();
    }
    let (left, right) = repair(&ids, pair, None).ok_or("Select at least two photos")?;
    Ok((Selection { ids, active: Some(right) }, (left, right), SavedScope::default()))
}

fn repair(ids: &[PhotoId], (a, b): Pair, preferred: Option<PhotoId>) -> Option<Pair> {
    let left = if ids.contains(&a) { a } else { *ids.iter().find(|id| **id != b)? };
    let right = if ids.contains(&b) {
        b
    } else {
        preferred.filter(|id| *id != left && ids.contains(id)).or_else(|| ids.iter().copied().find(|id| *id != left))?
    };
    Some((left, right))
}

pub struct Results {
    pub selection: Option<Selection>,
    pub pair: Option<Pair>,
    pub empty: bool,
}

/// Reconcile once, including a named rating that removed its own target.
/// Prefer the next surviving candidate in the old order over the reference.
pub fn follow(s: &mut Session, pair: Option<Pair>, scoped: bool, before: Option<&[PhotoId]>) -> Results {
    let visible = s.visible_shared().1;
    let available: HashSet<_> = visible.iter().copied().collect();
    let mut ids = s.selection.ids.clone();
    ids.retain(|id| available.contains(id));
    let next = before.and_then(|v| {
        let i = v.iter().position(|id| Some(*id) == s.active())?;
        v.iter()
            .skip(i + 1)
            .chain(v[..i].iter().rev())
            .copied()
            .find(|id| available.contains(id) && pair.is_none_or(|(a, _)| a != *id) && (!scoped || ids.contains(id)))
    });
    if ids.is_empty() {
        ids.extend(next.or_else(|| visible.first().copied()));
    }
    let mut active = s.active().filter(|id| ids.contains(id)).or_else(|| ids.first().copied());
    let repaired = pair.and_then(|old| {
        let group = if scoped { ids.as_slice() } else { &visible };
        let new = repair(group, old, next)?;
        if new != old {
            active = Some(new.1);
            if !scoped {
                ids = vec![new.0, new.1];
            }
        }
        Some(new)
    });
    let selection = (active != s.active() || ids != s.selection.ids).then_some(Selection { ids, active });
    Results { selection, pair: repaired, empty: visible.is_empty() }
}

#[derive(Clone, Debug)]
pub struct Stack {
    pub library: u64,
    pub stack: StackId,
    pub members: Arc<[PhotoId]>,
    pub previous: bool,
    pub next: bool,
}

impl Stack {
    pub fn load(s: &mut Session, from: PhotoId, direction: i8) -> Result<Self, String> {
        let group = s.stack_review(from, direction)?;
        Ok(Self { library: s.library_generation(), stack: group.stack, members: group.members.into(), previous: group.previous, next: group.next })
    }

    pub fn refresh(&self, s: &mut Session, pair: Pair) -> Option<(Self, Pair)> {
        if self.library != s.library_generation() {
            return None;
        }
        let top = s.catalog.stack(self.stack)?.top();
        let group = Self::load(s, top, 0).ok()?;
        let pair = repair(&group.members, pair, None)?;
        Some((group, pair))
    }

    pub fn finish(&self, s: &mut Session) -> Option<PhotoId> {
        if self.library != s.library_generation() {
            return None;
        }
        let visible = s.visible_shared().1;
        let member = |id: &PhotoId| s.catalog.stack_of(*id).is_some_and(|st| st.id == self.stack);
        s.active()
            .filter(|id| visible.contains(id) && member(id))
            .or_else(|| visible.iter().copied().find(member))
            .or_else(|| visible.first().copied())
    }
}

pub fn survey(s: &mut Session, index: &mut crate::photos::Index, epoch: u64, limit: usize) -> Vec<PhotoId> {
    let selected = index.selected(s, epoch);
    let mut photos: Vec<_> = selected.iter().copied().take(limit).collect();
    if photos.len() < limit && photos.len() < s.selection.ids.len() {
        for id in &s.selection.ids {
            if !photos.contains(id) && s.catalog.photo(*id).is_some() {
                photos.push(*id);
            }
            if photos.len() == limit {
                break;
            }
        }
    }
    if photos.is_empty() {
        photos.extend(s.active());
    }
    photos
}

pub fn drop_candidate(s: &Session, shown: &[PhotoId]) -> Result<Selection, String> {
    let current = s.active().ok_or("No photo")?;
    let mut ids = s.selection.ids.clone();
    ids.retain(|id| *id != current);
    let active = neighbour(shown, current).filter(|id| ids.contains(id)).or_else(|| ids.first().copied());
    Ok(Selection { ids, active })
}

/// A live pin can remain outside the filter. The new active photo must be
/// visible. A deliberately selected pair takes precedence over adjacency.
pub fn reference(s: &mut Session, pin: Option<u64>, prefer_pair: bool) -> Result<(PhotoId, Option<PhotoId>), String> {
    let visible = s.visible_shared().1;
    let active = s.active();
    let live = |id: &PhotoId| s.catalog.photo(*id).is_some_and(|p| !p.deleted);
    let reference = pin.map(PhotoId).filter(live).or_else(|| active.filter(live)).ok_or_else(|| match active {
        Some(a) => format!("photo {} is in Recently Deleted: restore it to use it as the reference", a.0),
        None => "select a photo to use as the reference".into(),
    })?;
    if active.is_some_and(|a| a != reference) {
        return Ok((reference, None));
    }
    let candidate = if prefer_pair && s.selection.ids.len() == 2 && s.selection.contains(reference) {
        s.selection.ids.iter().copied().find(|id| *id != reference && live(id) && visible.contains(id))
    } else {
        None
    };
    Ok((reference, candidate.or_else(|| neighbour(&visible, reference))))
}
