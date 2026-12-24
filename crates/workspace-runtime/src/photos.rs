//! Shared order and selection index. Only the requested rows borrow metadata.
use lightcraft_engine::{
    Session,
    catalog::{ColorLabel, Flag as EngineFlag, PhotoId},
};
use lightcraft_workspace_api::{Flag, Label, Mark, Marks, Order, Photo, PhotoRef, Request, SelectionMode};
use serde_json::{Value, json};
use std::{collections::HashSet, sync::Arc};

pub fn key(s: &Session, id: PhotoId) -> PhotoRef {
    PhotoRef { library: s.library_generation(), id: id.0 }
}

pub fn resolve(s: &Session, photo: PhotoRef) -> Result<PhotoId, String> {
    let id = PhotoId(photo.id);
    if photo.library != s.library_generation() || s.catalog.photo(id).is_none() {
        return Err("Photo no longer available".into());
    }
    Ok(id)
}

pub fn label(l: ColorLabel) -> Label {
    match l {
        ColorLabel::Red => Label::Red,
        ColorLabel::Yellow => Label::Yellow,
        ColorLabel::Green => Label::Green,
        ColorLabel::Blue => Label::Blue,
        ColorLabel::Purple => Label::Purple,
    }
}

pub fn color(l: Label) -> ColorLabel {
    match l {
        Label::Red => ColorLabel::Red,
        Label::Yellow => ColorLabel::Yellow,
        Label::Green => ColorLabel::Green,
        Label::Blue => ColorLabel::Blue,
        Label::Purple => ColorLabel::Purple,
    }
}

pub fn flag(f: Flag) -> EngineFlag {
    match f {
        Flag::Pick => EngineFlag::Pick,
        Flag::Reject => EngineFlag::Reject,
        Flag::None => EngineFlag::None,
    }
}

fn marks(p: &lightcraft_engine::catalog::Photo) -> Marks {
    let flag = match p.flag {
        EngineFlag::Pick => Flag::Pick,
        EngineFlag::Reject => Flag::Reject,
        EngineFlag::None => Flag::None,
    };
    Marks { rating: p.rating, flag, label: p.label.map(label), ..Default::default() }
}

struct Restricted {
    source: Arc<[PhotoId]>,
    result: Arc<[PhotoId]>,
}

#[derive(Default)]
pub struct Index {
    selection: Option<(u64, u64, usize)>,
    members: HashSet<PhotoId>,
    scoped: Option<Restricted>,
    aggregate: Option<(u64, PhotoId, Marks)>,
    last: Option<Arc<[PhotoId]>>,
    position: Option<(u64, PhotoId, Option<usize>)>,
}

impl Index {
    /// The shell already tracks membership at command boundaries. Changing only
    /// the active member does not invalidate the ordered group.
    fn sync(&mut self, s: &Session, epoch: u64) {
        let ids = &s.selection.ids;
        let stamp = (s.library_generation(), epoch, ids.len());
        if self.selection != Some(stamp) {
            self.selection = Some(stamp);
            self.members.clear();
            if ids.len() > 16 {
                self.members.extend(ids);
            }
            self.aggregate = None;
            self.scoped = None;
        }
    }

    fn contains(&self, s: &Session, id: PhotoId) -> bool {
        if s.selection.ids.len() > 16 { self.members.contains(&id) } else { s.selection.contains(id) }
    }

    pub(crate) fn count_selected(&mut self, s: &Session, epoch: u64, ids: &[u64]) -> usize {
        self.sync(s, epoch);
        ids.iter().filter(|id| self.contains(s, PhotoId(**id))).count()
    }
    pub fn selected(&mut self, s: &mut Session, epoch: u64) -> Arc<[PhotoId]> {
        let visible = s.visible_shared().1;
        self.restrict(s, epoch, visible)
    }

    pub fn restrict(&mut self, s: &Session, epoch: u64, visible: Arc<[PhotoId]>) -> Arc<[PhotoId]> {
        self.sync(s, epoch);
        if let Some(group) = &self.scoped
            && Arc::ptr_eq(&group.source, &visible)
        {
            return group.result.clone();
        }
        let ids: Arc<[_]> = visible.iter().copied().filter(|id| self.contains(s, *id)).collect();
        self.scoped = Some(Restricted { source: visible, result: ids.clone() });
        ids
    }

    pub fn summary(&mut self, s: &Session, epoch: u64, batch: bool) -> Option<Marks> {
        self.sync(s, epoch);
        let id = s.active()?;
        let revision = s.catalog.revision;
        if batch
            && let Some((r, a, m)) = self.aggregate
            && (revision, id) == (r, a)
        {
            return Some(m);
        }
        let first = marks(s.catalog.photo(id)?);
        let mut m = first;
        if batch {
            for p in s.selection.ids.iter().filter_map(|id| s.catalog.photo(*id)) {
                let other = marks(p);
                if other.rating != first.rating {
                    m.rating = 0;
                    m.mixed = true;
                }
                if other.flag != first.flag {
                    m.flag = Flag::None;
                    m.mixed = true;
                    m.mixed_flags = true;
                }
                if other.label != first.label {
                    m.label = None;
                    m.mixed = true;
                }
            }
            self.aggregate = Some((revision, id, m));
        }
        Some(m)
    }

    pub fn row<'a>(&mut self, s: &'a Session, epoch: u64, id: PhotoId) -> Option<Photo<'a>> {
        self.sync(s, epoch);
        let p = s.catalog.photo(id)?;
        Some(Photo {
            key: key(s, id),
            name: &p.file_name,
            format: &p.format,
            copy: p.copy_name.as_deref(),
            selected: self.contains(s, id),
            active: s.active() == Some(id),
            marks: marks(p),
        })
    }

    pub fn view(&mut self, s: &mut Session, epoch: u64, restricted: bool) -> View {
        let (generation, mut ids) = s.visible_shared();
        if restricted {
            ids = self.selected(s, epoch);
        }
        self.order(s, generation, ids)
    }

    pub fn order(&mut self, s: &Session, generation: u64, ids: Arc<[PhotoId]>) -> View {
        let active = s.active();
        let position = active.and_then(|id| {
            if let Some((g, a, pos)) = self.position
                && g == generation
                && a == id
                && self.last_is(&ids)
            {
                return pos;
            }
            // A changed selection normally stepped to the adjacent cell.
            let near = self.position.and_then(|(_, _, pos)| pos).and_then(|at| {
                let start = at.saturating_sub(64);
                ids.get(start..ids.len().min(at.saturating_add(65)))?.iter().position(|p| *p == id).map(|i| start + i)
            });
            let pos = near.or_else(|| ids.iter().position(|p| *p == id));
            self.position = Some((generation, id, pos));
            self.last = Some(ids.clone());
            pos
        });
        let model = Order {
            library: s.library_generation(),
            generation,
            len: ids.len(),
            active: active.map(|a| key(s, a)),
            position,
            selected: s.selection.ids.len(),
            filtered: s.filter != Default::default(),
        };
        View { model, ids }
    }

    fn last_is(&self, ids: &Arc<[PhotoId]>) -> bool {
        self.last.as_ref().is_some_and(|last| Arc::ptr_eq(last, ids))
    }
}

/// The Arc stays on the adapter side. Consumers read only their viewport.
pub struct View {
    pub model: Order,
    pub ids: Arc<[PhotoId]>,
}

impl View {
    pub fn page<'a>(&self, s: &'a mut Session, index: &mut Index, epoch: u64, range: std::ops::Range<usize>) -> Vec<(usize, Photo<'a>)> {
        if s.library_generation() != self.model.library || s.visible_shared().0 != self.model.generation {
            return Vec::new();
        }
        (range.start..range.end.min(self.ids.len())).filter_map(|i| Some((i, index.row(s, epoch, self.ids[i])?))).collect()
    }
}

/// Only these typed requests can be lowered. The shell runs the result through
/// its existing command entry so gestures, recording and errors remain intact.
pub fn command(s: &mut Session, order: Order, request: Request) -> Result<(&'static str, Value), String> {
    if s.library_generation() != order.library || s.visible_shared().0 != order.generation {
        return Err("The photo view has changed".into());
    }
    Ok(match request {
        Request::Select(photo, mode) => {
            let id = resolve(s, photo)?;
            let mode = match mode {
                SelectionMode::Replace => "replace",
                SelectionMode::Toggle => "toggle",
                SelectionMode::Range => "range",
            };
            ("library.select", json!({"ids":[id],"mode":mode}))
        }
        Request::All => ("library.selectAll", json!({})),
        // The legacy Deselect All shortcut keeps the active frame. A truly
        // empty target (e.g. an empty filter result) needs explicit replacement.
        Request::None => ("library.select", json!({"ids":[]})),
        Request::Step { forward } => (if forward { "library.next" } else { "library.previous" }, json!({})),
        Request::Mark { active, batch, value } => {
            let id = resolve(s, active)?;
            if s.active() != Some(id) {
                return Err("The active photo has changed".into());
            }
            let (cmd, mut params) = match value {
                Mark::Rating(rating) => ("photo.rate", json!({"rating":rating})),
                Mark::Flag(f) => ("photo.flag", json!({"flag":flag(f)})),
                Mark::Label(Some(l)) => ("photo.label", json!({"label":color(l)})),
                Mark::Label(None) => ("photo.clearLabel", json!({})),
            };
            if !batch {
                params["ids"] = json!([id]);
            }
            (cmd, params)
        }
    })
}

pub fn source(s: &Session) -> lightcraft_workspace_api::Source {
    use lightcraft_engine::LibrarySource as L;
    use lightcraft_workspace_api::Source;
    match s.source {
        L::All => Source::All,
        L::RecentlyAdded => Source::Recent,
        L::Album(a) => Source::Album(a.0),
        L::RecentlyDeleted => Source::Deleted,
        L::Picks => Source::Picks,
        L::Folder => Source::Folder,
        L::Missing => Source::Missing,
        L::LibraryFolder => Source::LibraryFolder,
    }
}

pub fn heading(s: &Session) -> Option<lightcraft_workspace_api::Heading<'_>> {
    let p = s.catalog.photo(s.active()?)?;
    Some(lightcraft_workspace_api::Heading { title: &p.file_name, format: &p.format, preview_only: p.preview_only.as_deref() })
}
pub fn filters(s: &Session) -> lightcraft_workspace_api::Filters {
    lightcraft_workspace_api::Filters { active: s.filter != Default::default(), count: lightcraft_engine::filter_chips(&s.filter, &s.catalog).len() }
}
pub fn search(s: &Session, request: lightcraft_workspace_api::Search<'_>) -> Result<Value, String> {
    if request.library != s.library_generation() {
        return Err("The library changed before search".into());
    }
    Ok(json!({"text":request.text}))
}
