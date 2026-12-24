//! Keyword List tree/cache models and registered-command mapping.
use std::sync::Arc;

use lightcraft_engine::{
    Session,
    catalog::{self, Aspects, Catalog, PhotoId},
};
use lightcraft_workspace_api::keyword_list::{
    Action, DropPlan, DropTarget, Flat, KeywordNode, MenuAction, PhotoDrop, Reveal, Shown, Ticks, follow as follow_api, is_under, plan_keyword_drop,
};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

const ROWS_KEYWORDS: Aspects = Aspects::PRESENCE.with(Aspects::KEYWORDS).with(Aspects::KEYWORD_LIST);

fn still_right(cat: &Catalog, revision: u64, reads: Aspects) -> bool {
    revision == cat.revision || cat.aspects_since(revision).is_some_and(|changed| !changed.any_of(reads))
}

fn convert(nodes: &[catalog::KeywordNode]) -> Vec<KeywordNode> {
    nodes
        .iter()
        .map(|node| KeywordNode { path: node.path.clone(), name: node.name.clone(), count: node.count, children: convert(&node.children) })
        .collect()
}

fn flat_of_catalog(tree: &[catalog::KeywordNode]) -> Flat {
    let nodes = convert(tree);
    Flat::of(&nodes)
}

fn flat_after_catalog(last: Option<&Flat>, tree: &[catalog::KeywordNode]) -> Flat {
    let nodes = convert(tree);
    Flat::after(last, &nodes)
}

struct RowsCache {
    flat: Arc<Flat>,
    filter: String,
    open: Vec<String>,
    rows: Arc<Vec<Shown>>,
}

struct TicksCache {
    revision: u64,
    selection: Vec<PhotoId>,
    ticks: Arc<Ticks>,
}

/// Caches the keyword tree, its flat layout, one filtered row list and the selection ticks.
#[derive(Default)]
pub struct Cache {
    tree: Option<(u64, Arc<Vec<catalog::KeywordNode>>)>,
    flat: Option<(Arc<Vec<catalog::KeywordNode>>, Arc<Flat>)>,
    rows: Option<RowsCache>,
    ticks: Option<TicksCache>,
}

impl Cache {
    pub fn tree(&mut self, cat: &Catalog) -> Arc<Vec<catalog::KeywordNode>> {
        let kept = self.tree.take().filter(|(revision, _)| still_right(cat, *revision, ROWS_KEYWORDS)).map(|(_, tree)| tree);
        let tree = kept.unwrap_or_else(|| Arc::new(cat.keyword_tree()));
        self.tree = Some((cat.revision, tree.clone()));
        tree
    }

    pub fn flat(&mut self, cat: &Catalog) -> Arc<Flat> {
        let tree = self.tree(cat);
        if let Some((known, flat)) = &self.flat
            && Arc::ptr_eq(known, &tree)
        {
            return flat.clone();
        }
        let last = self.flat.as_ref().map(|(_, flat)| flat.as_ref());
        let flat = Arc::new(flat_after_catalog(last, &tree));
        self.flat = Some((tree, flat.clone()));
        flat
    }

    pub fn rows(&mut self, cat: &Catalog, filter: &str, open: &[String]) -> (Arc<Flat>, Arc<Vec<Shown>>) {
        let flat = self.flat(cat);
        let filter_key = filter.trim().to_lowercase();
        let open_key: Vec<String> = if filter_key.is_empty() { open.to_vec() } else { Vec::new() };
        if let Some(cached) = &self.rows
            && cached.flat.same_layout(&flat)
            && cached.filter == filter_key
            && cached.open == open_key
        {
            return (flat, cached.rows.clone());
        }
        let rows = Arc::new(flat.rows(filter, open));
        self.rows = Some(RowsCache { flat: flat.clone(), filter: filter_key, open: open_key, rows: rows.clone() });
        (flat, rows)
    }

    pub fn ticks(&mut self, cat: &Catalog, selection: &[PhotoId]) -> Arc<Ticks> {
        if let Some(cached) = &self.ticks
            && cached.revision == cat.revision
            && cached.selection.as_slice() == selection
        {
            return cached.ticks.clone();
        }
        let ticks = Arc::new(ticks(cat, selection));
        self.ticks = Some(TicksCache { revision: cat.revision, selection: selection.to_vec(), ticks: ticks.clone() });
        ticks
    }
}

/// Flat layout for a catalog keyword tree (the host compatibility facade).
pub fn flat_of(tree: &[catalog::KeywordNode]) -> Flat {
    flat_of_catalog(tree)
}

/// Flat layout reusing `last` when the catalog keyword tree has the same keywords.
pub fn flat_after(last: Option<&Flat>, tree: &[catalog::KeywordNode]) -> Flat {
    flat_after_catalog(last, tree)
}

/// How many selected photos already have each keyword, over distinct in-library photos.
pub fn ticks(cat: &Catalog, selection: &[PhotoId]) -> Ticks {
    let photos = crate::keywords::distinct(cat, selection);
    Ticks::from_keyword_lists(photos.iter().map(|photo| photo.meta.keywords.as_slice()))
}

/// How many dragged photos exist and lack `path`.
pub fn photo_drop(cat: &Catalog, ids: &[u64], path: &str) -> PhotoDrop {
    let mut total = 0;
    let mut lacking = 0;
    for id in ids {
        let Some(photo) = cat.photo(PhotoId(*id)) else { continue };
        total += 1;
        if !photo.meta.keywords.iter().any(|keyword| catalog::keywords::same(&catalog::keywords::clean(keyword), path)) {
            lacking += 1;
        }
    }
    PhotoDrop { total, lacking }
}

/// The current library, active photo and raw selection a Keyword List command was drawn for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub library: u64,
    pub active: Option<u64>,
    pub selected: Arc<[u64]>,
}

impl Scope {
    pub fn of(session: &Session) -> Self {
        let selected: Vec<u64> = session.selection.ids.iter().map(|photo| photo.0).collect();
        Self { library: session.library_generation(), active: session.active().map(|photo| photo.0), selected: selected.into() }
    }
}

fn check_library(session: &Session, scope: &Scope) -> Result<(), String> {
    if scope.library != session.library_generation() {
        return Err("The library changed before the keyword action".into());
    }
    Ok(())
}

fn check_selection(session: &Session, scope: &Scope) -> Result<(), String> {
    check_library(session, scope)?;
    let now = Scope::of(session);
    if now.active != scope.active || now.selected != scope.selected {
        return Err("The photo selection changed before the keyword action".into());
    }
    if session.selected().is_empty() {
        return Err("Select a photo first".into());
    }
    Ok(())
}

fn named(session: &Session, path: &str) -> Result<String, String> {
    session.catalog.keyword_path(path).ok_or_else(|| format!("no keyword “{}”", catalog::keywords::clean(path)))
}

fn photo_meta_command(ids: Option<&[u64]>, path: &str, remove: bool) -> Command {
    let mut params = serde_json::Map::new();
    if let Some(ids) = ids {
        params.insert("ids".into(), json!(ids));
    }
    params.insert(if remove { "removeKeywords" } else { "addKeywords" }.into(), json!([path]));
    ("photo.setMeta", Value::Object(params))
}

fn menu_command(session: &Session, scope: &Scope, action: &MenuAction) -> Result<Option<Command>, String> {
    match action {
        MenuAction::CreateInside(_) | MenuAction::Edit(_) | MenuAction::Delete(_) => Ok(None),
        MenuAction::SetDefaultParent { path, on } => {
            check_library(session, scope)?;
            let path = named(session, path)?;
            Ok(Some(("keyword.setDefaultParent", json!({"keyword": if *on { json!(path) } else { Value::Null }}))))
        }
        MenuAction::UseAsShortcut(path) => {
            check_library(session, scope)?;
            let path = named(session, path)?;
            Ok(Some(("keyword.setShortcut", json!({"keywords": [path]}))))
        }
        MenuAction::AddToSelected(path) => {
            check_selection(session, scope)?;
            let path = named(session, path)?;
            Ok(Some(photo_meta_command(None, &path, false)))
        }
        MenuAction::RemoveFromSelected(path) => {
            check_selection(session, scope)?;
            let path = named(session, path)?;
            Ok(Some(photo_meta_command(None, &path, true)))
        }
        MenuAction::ShowPhotos(path) => {
            check_library(session, scope)?;
            let path = named(session, path)?;
            Ok(Some(("library.filter", json!({"keyword": path}))))
        }
        MenuAction::PurgeUnused => {
            check_library(session, scope)?;
            Ok(Some(("keyword.purgeUnused", json!({}))))
        }
    }
}

/// Map a live Keyword List intent to its registered command. Fold, selection, drag start and
/// dialog-opening intents return `None`; host state changes them without a command.
pub fn command(session: &Session, scope: &Scope, action: &Action) -> Result<Option<Command>, String> {
    match action {
        Action::Check { path, remove } => {
            check_selection(session, scope)?;
            let path = named(session, path)?;
            Ok(Some(photo_meta_command(None, &path, *remove)))
        }
        Action::ShowPhotos(path) => {
            check_library(session, scope)?;
            let path = named(session, path)?;
            Ok(Some(("library.filter", json!({"keyword": path}))))
        }
        Action::DropPhotos { ids, path } => {
            check_library(session, scope)?;
            let path = named(session, path)?;
            if ids.is_empty() {
                return Ok(None);
            }
            if let Some(missing) = ids.iter().find(|id| session.catalog.photo(PhotoId(**id)).is_none()) {
                return Err(format!("Photo {missing} is no longer in this library"));
            }
            if photo_drop(&session.catalog, ids, &path).lacking == 0 {
                return Ok(None);
            }
            Ok(Some(photo_meta_command(Some(ids), &path, false)))
        }
        Action::Menu(action) => menu_command(session, scope, action),
        Action::TogglePanel
        | Action::ToggleOpen { .. }
        | Action::Select(_)
        | Action::Edit(_)
        | Action::CreateKeyword
        | Action::DeleteKeyword(_)
        | Action::StartKeywordDrag(_)
        | Action::CancelKeywordDrag(_)
        | Action::DropKeyword { .. }
        | Action::EndPhotoDrag
        | Action::RevealTaken(_) => {
            check_library(session, scope)?;
            Ok(None)
        }
    }
}

fn move_params(keyword: &str, parent: Option<&str>, merge: bool) -> Value {
    let mut params = json!({"keyword": keyword, "parent": parent});
    if merge {
        params["merge"] = json!(true);
    }
    params
}

/// The registered command used after the host confirms merging two same-named keywords.
pub fn merge_command(keyword: &str, parent: Option<&str>) -> Command {
    ("keyword.move", move_params(keyword, parent, true))
}

#[derive(Clone, Debug, PartialEq)]
pub enum DropOutcome {
    Ignore,
    Refused,
    Move { keyword: String, parent: Option<String>, to: String, command: Command },
    Merge { keyword: String, parent: Option<String>, to: String },
}

/// Validate a keyword drop against the current library and resolve move versus merge.
pub fn drop_keyword(session: &Session, scope: &Scope, keyword: &str, target: &DropTarget) -> Result<DropOutcome, String> {
    check_library(session, scope)?;
    let keyword = named(session, keyword)?;
    let parent = match target {
        DropTarget::TopLevel => None,
        DropTarget::Keyword(path) => Some(named(session, path)?),
    };
    let leaf = keyword.rsplit('|').next().unwrap_or(&keyword);
    let to = parent.as_deref().map_or_else(|| leaf.to_string(), |parent| format!("{parent}|{leaf}"));
    let plan = plan_keyword_drop(&keyword, parent.as_deref(), session.catalog.has_keyword(&to));
    match plan {
        DropPlan::Ignore => Ok(DropOutcome::Ignore),
        DropPlan::Refused(_) => Ok(DropOutcome::Refused),
        DropPlan::Move { keyword, parent, to } => {
            let command = ("keyword.move", move_params(&keyword, parent.as_deref(), false));
            Ok(DropOutcome::Move { keyword, parent, to, command })
        }
        DropPlan::Merge { keyword, parent, to } => Ok(DropOutcome::Merge { keyword, parent, to }),
    }
}

/// The canonical path and parent levels to open for a reveal, or why it cannot be shown.
pub fn reveal(flat: &Flat, path: &str, filter: &str, open: &[String]) -> Result<Reveal, lightcraft_workspace_api::keyword_list::RevealError> {
    lightcraft_workspace_api::keyword_list::reveal(flat, path, filter, open)
}

/// Follow a renamed/moved keyword in the panel's selected path and open levels.
pub fn follow_after(session: &Session, selected: &mut Option<String>, open: &mut Vec<String>, from: &str, to: &str) {
    let to = session.catalog.keyword_path(to).unwrap_or_else(|| to.to_string());
    follow_api(selected, open, from, &to);
}

/// How many in-library photos have `path` or a keyword under it.
pub fn photo_count(session: &Session, path: &str) -> usize {
    let keyword = named(session, path).unwrap_or_else(|_| path.to_string());
    session.catalog.photos().filter(|photo| photo.in_library() && photo.meta.keywords.iter().any(|known| is_under(known, &keyword))).count()
}

/// The canonical selected keyword still in the library, if any.
pub fn selected_keyword(session: &Session, selected: Option<&str>) -> Option<String> {
    selected.and_then(|path| session.catalog.keyword_path(path))
}

/// Parent for a newly created keyword: the picked keyword when it exists, else the default parent.
pub fn create_parent(session: &Session, picked: Option<&str>) -> Option<String> {
    selected_keyword(session, picked).or_else(|| session.catalog.default_keyword_parent())
}

/// Canonical path for a keyword being renamed or moved.
pub fn canonical(session: &Session, path: &str) -> String {
    session.catalog.keyword_path(path).unwrap_or_else(|| path.to_string())
}

/// The new path after moving `from` under `parent`.
pub fn moved_to(from: &str, parent: Option<&str>) -> String {
    let leaf = from.rsplit('|').next().unwrap_or(from);
    parent.map_or_else(|| leaf.to_string(), |parent| format!("{parent}|{leaf}"))
}
