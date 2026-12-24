//! Left sidebar snapshots and registered-command mapping.
use std::sync::Arc;

use lightcraft_engine::{
    LibrarySource, Session,
    catalog::{self, Catalog, DateGroup as CatalogDateGroup, KeywordNode as CatalogKeywordNode},
};
use lightcraft_workspace_api::{
    keywords::same,
    sidebar::{
        DateGroup, DateSnapshot, KeywordMenuAction, KeywordNode, KeywordSnapshot, SectionDrop, SectionMenuAction, SourceCounts, SourceKind,
        SourceRow, SourceSnapshot, date_selection,
    },
};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

pub mod albums;
pub mod folders;
pub mod local;

pub(super) fn check_library_generation(session: &Session, library: u64) -> Result<(), String> {
    if session.library_generation() != library {
        return Err("The library changed before the sidebar action".into());
    }
    Ok(())
}

fn check_library(session: &Session, library: u64) -> Result<(), String> {
    check_library_generation(session, library)
}

/// Count the fixed Library sources in one catalog pass.
pub fn library_counts(catalog: &Catalog) -> SourceCounts {
    let mut counts = SourceCounts::default();
    for photo in catalog.photos() {
        if photo.in_library() {
            counts.total += 1;
            if photo.flag == catalog::Flag::Pick {
                counts.picks += 1;
            }
        } else if photo.deleted {
            counts.deleted += 1;
        }
    }
    counts
}

/// The sources shown at the top of the sidebar for `session`.
pub fn sources(session: &Session, counts: SourceCounts, kde_mount: bool) -> SourceSnapshot {
    let selected = match session.source {
        LibrarySource::All => Some(SourceKind::All),
        LibrarySource::RecentlyAdded => Some(SourceKind::RecentlyAdded),
        LibrarySource::Picks => Some(SourceKind::Picks),
        LibrarySource::Missing => Some(SourceKind::Missing),
        LibrarySource::RecentlyDeleted => Some(SourceKind::RecentlyDeleted),
        LibrarySource::Album(_) | LibrarySource::Folder | LibrarySource::LibraryFolder => None,
    };
    let mut rows = vec![
        SourceRow { kind: SourceKind::All, count: Some(counts.total) },
        SourceRow { kind: SourceKind::RecentlyAdded, count: None },
        SourceRow { kind: SourceKind::Picks, count: Some(counts.picks) },
    ];
    if counts.missing > 0 || selected == Some(SourceKind::Missing) {
        rows.push(SourceRow { kind: SourceKind::Missing, count: Some(counts.missing) });
    }
    rows.push(SourceRow { kind: SourceKind::RecentlyDeleted, count: Some(counts.deleted) });
    SourceSnapshot { library: session.library_generation(), rows, selected, kde_mount }
}

/// The registered command for activating a Library source row.
pub fn source_command(session: &Session, snapshot: &SourceSnapshot, kind: SourceKind) -> Result<Command, String> {
    check_library(session, snapshot.library)?;
    Ok(("library.source", json!({"kind": kind.id()})))
}

/// The files a count found `gone` that are still among the library's files (`listed`, as
/// [`lightcraft_engine::cmd::missing::candidates`] lists them now).
pub fn still_listed<'a>(gone: &'a [String], listed: &[String]) -> Vec<&'a str> {
    let listed: std::collections::HashSet<&str> = listed.iter().map(String::as_str).collect();
    gone.iter().map(String::as_str).filter(|path| listed.contains(path)).collect()
}

/// Whether `path` is on a temporary KDE runtime mount.
pub fn is_kde_session_mount(path: &str) -> bool {
    let Some(rest) = path.strip_prefix("/run/user/") else { return false };
    let mut parts = rest.split('/');
    let uid = parts.next().unwrap_or_default();
    !uid.is_empty()
        && uid.bytes().all(|b| b.is_ascii_digit())
        && parts.next().and_then(|part| part.strip_prefix("kio-fuse-")).is_some_and(|suffix| !suffix.is_empty())
}

/// Convert catalog date groups to the workspace display model.
pub fn date_groups(groups: &[CatalogDateGroup]) -> Vec<DateGroup> {
    groups
        .iter()
        .map(|group| DateGroup { year: group.year.clone(), count: group.count, months: group.months.clone(), days: group.days.clone() })
        .collect()
}

/// The By Date tree for one library generation.
pub fn dates(session: &Session, groups: Vec<DateGroup>) -> DateSnapshot {
    DateSnapshot { library: session.library_generation(), groups: groups.into(), selected: session.filter.date.clone() }
}

/// Selecting a whole-library row starts from All Photos; clearing it does not change the source.
pub fn browse_all_command(session: &Session, on: bool) -> Option<Command> {
    (on && session.source != LibrarySource::All).then(|| ("library.source", json!({"kind": "all"})))
}

/// The registered commands for choosing or clearing a By Date row.
pub fn date_commands(session: &Session, snapshot: &DateSnapshot, key: &str) -> Result<Vec<Command>, String> {
    check_library(session, snapshot.library)?;
    if !snapshot.contains(key) {
        return Err(format!("no date group `{key}`"));
    }
    let selection = date_selection(snapshot.selected.as_deref(), key);
    let mut commands = Vec::with_capacity(2);
    if selection.browse_all
        && let Some(command) = browse_all_command(session, true)
    {
        commands.push(command);
    }
    let value = if selection.select { json!(selection.key) } else { Value::Null };
    commands.push(("library.filter", json!({"date": value})));
    Ok(commands)
}

fn keyword_nodes_into(nodes: &[CatalogKeywordNode], out: &mut Vec<KeywordNode>) {
    for node in nodes {
        let mut children = Vec::new();
        keyword_nodes_into(&node.children, &mut children);
        out.push(KeywordNode { path: node.path.clone(), name: node.name.clone(), count: node.count, children });
    }
}

/// Convert a catalog keyword tree to the workspace display model.
pub fn keyword_nodes(tree: &[CatalogKeywordNode]) -> Vec<KeywordNode> {
    let mut out = Vec::with_capacity(tree.len());
    keyword_nodes_into(tree, &mut out);
    out
}

/// The sidebar Keywords tree for one library generation.
pub fn keywords(session: &Session, nodes: Vec<KeywordNode>) -> KeywordSnapshot {
    KeywordSnapshot { library: session.library_generation(), nodes: Arc::from(nodes), selected: session.filter.keyword.clone() }
}

/// The registered commands for choosing or clearing a sidebar keyword.
pub fn keyword_commands(session: &Session, snapshot: &KeywordSnapshot, path: &str) -> Result<Vec<Command>, String> {
    check_library(session, snapshot.library)?;
    let canonical = snapshot.find(path).ok_or_else(|| format!("no keyword “{path}”"))?;
    let selected = snapshot.selected.as_deref().is_some_and(|known| same(known, canonical));
    let mut commands = Vec::with_capacity(2);
    if selected {
        commands.push(("library.filter", json!({"keyword": Value::Null})));
    } else {
        if let Some(command) = browse_all_command(session, true) {
            commands.push(command);
        }
        commands.push(("library.filter", json!({"keyword": canonical})));
    }
    Ok(commands)
}

/// What a Keywords context-menu action asks the host to execute.
#[derive(Clone, Debug, PartialEq)]
pub enum KeywordPlan {
    Commands(Vec<Command>),
    Rename { from: String, to: String },
    Merge { from: Vec<String>, into: String },
}

/// Validate and map a Keywords context-menu action.
pub fn keyword_menu(session: &Session, snapshot: &KeywordSnapshot, action: &KeywordMenuAction) -> Result<KeywordPlan, String> {
    check_library(session, snapshot.library)?;
    let path = match action {
        KeywordMenuAction::AddToSelected(path)
        | KeywordMenuAction::RemoveFromSelected(path)
        | KeywordMenuAction::Rename(path)
        | KeywordMenuAction::Merge(path)
        | KeywordMenuAction::Delete(path) => path,
    };
    let canonical = snapshot.find(path).ok_or_else(|| format!("no keyword “{path}”"))?.to_owned();
    match action {
        KeywordMenuAction::AddToSelected(_) => {
            if session.active().is_none() {
                return Err("Select a photo first".into());
            }
            Ok(KeywordPlan::Commands(vec![("photo.setMeta", json!({"addKeywords": [canonical]}))]))
        }
        KeywordMenuAction::RemoveFromSelected(_) => {
            if session.active().is_none() {
                return Err("Select a photo first".into());
            }
            Ok(KeywordPlan::Commands(vec![("photo.setMeta", json!({"removeKeywords": [canonical]}))]))
        }
        KeywordMenuAction::Rename(_) => Ok(KeywordPlan::Rename { from: canonical.clone(), to: canonical }),
        KeywordMenuAction::Merge(_) => Ok(KeywordPlan::Merge { from: vec![canonical], into: String::new() }),
        KeywordMenuAction::Delete(_) => Ok(KeywordPlan::Commands(vec![("keyword.delete", json!({"keyword": canonical}))])),
    }
}

/// The registered command for a section visibility or ordering menu choice.
pub fn section_command(action: &SectionMenuAction) -> Command {
    match action {
        SectionMenuAction::Hide(section) => ("view.sidebarSection", json!({"section": section, "show": false})),
        SectionMenuAction::Show { section, show } => ("view.sidebarSection", json!({"section": section, "show": show})),
        SectionMenuAction::Move { section, up } => {
            ("view.sidebarMoveSection", json!({"section": section, "direction": if *up { "up" } else { "down" }}))
        }
        SectionMenuAction::Reset => ("view.sidebarReset", json!({})),
    }
}

/// The registered command for dropping a dragged section header.
pub fn section_drop_command(drop: &SectionDrop) -> Command {
    let before = drop.before.as_ref().map_or(Value::Null, |before| json!(before));
    ("view.sidebarMoveSection", json!({"section": drop.section, "before": before}))
}
