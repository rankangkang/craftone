//! Hierarchical Keyword List data, layout, selection ticks and pure interaction rules.
use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use crate::keywords::{clean, same};

/// Rows are this tall; each level is indented this much.
pub const ROW_H: f32 = 24.0;
pub const INDENT: f32 = 14.0;
/// How many keywords inside one are named before the rest are counted.
pub const INSIDE_NAMED: usize = 4;
/// The widget names of a Keyword List row's controls, each followed by the keyword's path.
pub const ROW_PARTS: [&str; 4] = ["keywordRow:", "keywordRowToggle:", "keywordCheck:", "keywordShow:"];
/// The temp-data key holding the filter text, shared with the host's compatibility facade.
pub const FILTER: &str = "keyword-list-filter";

/// The rows `first..end` of a block of `n` rows `row_h` high starting at `top` that meet
/// the vertical viewport range.
pub fn rows_in_view(top: f32, row_h: f32, n: usize, visible_top: f32, visible_bottom: f32) -> (usize, usize) {
    if row_h <= 0.0 || !top.is_finite() || !visible_top.is_finite() || !visible_bottom.is_finite() {
        return (0, n);
    }
    let first = (((visible_top - top) / row_h).floor() as usize).min(n);
    let end = (((visible_bottom - top) / row_h).ceil() as usize).clamp(first, n);
    (first, end)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeywordNode {
    pub path: String,
    pub name: String,
    pub count: usize,
    pub children: Vec<KeywordNode>,
}

/// `k` is `parent` or one of its descendants (`parent|…`), ignoring case.
pub fn is_under(k: &str, parent: &str) -> bool {
    if k.is_ascii() && parent.is_ascii() {
        let (kb, pb) = (k.as_bytes(), parent.as_bytes());
        return kb.get(..pb.len()).is_some_and(|head| head.eq_ignore_ascii_case(pb)) && kb.get(pb.len()).is_none_or(|&b| b == b'|');
    }
    let (k, p) = (k.to_lowercase(), parent.to_lowercase());
    k == p || k.strip_prefix(&p).is_some_and(|rest| rest.starts_with('|'))
}

/// Replace the `from` prefix of `k` with `to`, by levels rather than bytes.
pub fn reparent(k: &str, from: &str, to: &str) -> String {
    let skip = from.split('|').filter(|level| !level.trim().is_empty()).count();
    let rest: Vec<&str> = k.split('|').filter(|level| !level.trim().is_empty()).skip(skip).collect();
    std::iter::once(to).filter(|target| !target.is_empty()).chain(rest).collect::<Vec<_>>().join("|")
}

/// `text` on one line: line breaks become spaces.
pub fn one_line(text: &str) -> Cow<'_, str> {
    if text.contains(['\r', '\n', '\u{2028}', '\u{2029}']) {
        Cow::Owned(text.split(['\r', '\n', '\u{2028}', '\u{2029}']).map(str::trim).filter(|line| !line.is_empty()).collect::<Vec<_>>().join(" "))
    } else {
        Cow::Borrowed(text)
    }
}

/// A keyword path as it is read out: on one line.
pub fn spoken_path(path: &str) -> String {
    one_line(path).into_owned()
}

/// A keyword path as its row's hover text shows it: levels joined by ›.
pub fn hover_path(path: &str) -> String {
    spoken_path(path).replace('|', " › ")
}

/// The name a dragged keyword's label shows: its last level, on one line.
pub fn drag_leaf(keyword: &str) -> String {
    spoken_path(keyword.rsplit('|').next().unwrap_or(keyword))
}

/// One row of the Keyword List as drawn, borrowing its names from [`Flat`].
#[derive(Clone, Debug, PartialEq)]
pub struct Row<'a> {
    pub path: &'a str,
    pub name: &'a str,
    /// Levels below the top (0 = a top-level keyword).
    pub depth: usize,
    pub count: usize,
    pub has_children: bool,
    /// Its children are shown.
    pub open: bool,
}

/// A row of the list: its keyword's place in [`Flat`], and whether its children are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    pub at: u32,
    pub open: bool,
}

#[derive(Debug)]
struct Node {
    path: String,
    name: String,
    lower: String,
    depth: usize,
    end: usize,
}

#[derive(Debug, Default)]
struct Layout {
    nodes: Vec<Node>,
    at: HashMap<String, usize>,
}

/// Every keyword of the tree in the order the list shows it, with each keyword's photo count.
/// Layout is kept while the keywords stay the same; only the counts are read again.
#[derive(Clone, Debug, Default)]
pub struct Flat {
    layout: Arc<Layout>,
    counts: Arc<Vec<usize>>,
}

impl Flat {
    pub fn of(tree: &[KeywordNode]) -> Flat {
        Flat::after(None, tree)
    }

    pub fn after(last: Option<&Flat>, tree: &[KeywordNode]) -> Flat {
        fn read(nodes: &[KeywordNode], layout: &Layout, counts: &mut Vec<usize>) -> bool {
            nodes.iter().all(|node| {
                let same = layout.nodes.get(counts.len()).is_some_and(|known| known.path == node.path);
                counts.push(node.count);
                same && read(&node.children, layout, counts)
            })
        }
        if let Some(last) = last {
            let mut counts = Vec::with_capacity(last.counts.len());
            if read(tree, &last.layout, &mut counts) && counts.len() == last.layout.nodes.len() {
                return Flat { layout: last.layout.clone(), counts: Arc::new(counts) };
            }
        }
        fn add(nodes: &[KeywordNode], depth: usize, layout: &mut Layout, counts: &mut Vec<usize>) {
            for node in nodes {
                let at = layout.nodes.len();
                layout.at.insert(node.path.to_lowercase(), at);
                layout.nodes.push(Node { path: node.path.clone(), name: node.name.clone(), lower: node.name.to_lowercase(), depth, end: at + 1 });
                counts.push(node.count);
                add(&node.children, depth + 1, layout, counts);
                let end = layout.nodes.len();
                if let Some(row) = layout.nodes.get_mut(at) {
                    row.end = end;
                }
            }
        }
        let (mut layout, mut counts) = (Layout::default(), Vec::new());
        add(tree, 0, &mut layout, &mut counts);
        Flat { layout: Arc::new(layout), counts: Arc::new(counts) }
    }

    pub fn same_layout(&self, other: &Flat) -> bool {
        Arc::ptr_eq(&self.layout, &other.layout)
    }

    pub fn place(&self, path: &str) -> Option<usize> {
        self.layout.at.get(&path.to_lowercase()).copied()
    }

    pub fn path(&self, place: usize) -> &str {
        self.layout.nodes.get(place).map_or("", |node| node.path.as_str())
    }

    pub fn has(&self, path: &str) -> bool {
        self.place(path).is_some()
    }

    /// The rows to draw with the tree levels open as `open` says (by path, any case). With a
    /// `filter`, show matching names and their parents, opened down to the matches.
    pub fn rows(&self, filter: &str, open: &[String]) -> Vec<Shown> {
        let filter = filter.trim().to_lowercase();
        let open: HashSet<usize> = if filter.is_empty() { open.iter().filter_map(|path| self.place(path)).collect() } else { HashSet::new() };
        let mut matched = Vec::new();
        if !filter.is_empty() {
            matched.reserve(self.layout.nodes.len() + 1);
            matched.push(0usize);
            for node in &self.layout.nodes {
                matched.push(matched.last().copied().unwrap_or(0) + usize::from(node.lower.contains(&filter)));
            }
        }
        let below = |at: usize, end: usize| matched.get(end).zip(matched.get(at + 1)).is_some_and(|(end, start)| end > start);
        let mut out = Vec::new();
        let mut at = 0;
        while let Some(node) = self.layout.nodes.get(at) {
            let is_open = if filter.is_empty() {
                open.contains(&at)
            } else {
                let below = below(at, node.end);
                if !below && !node.lower.contains(&filter) {
                    at = node.end;
                    continue;
                }
                below
            };
            out.push(Shown { at: at as u32, open: is_open });
            at = if is_open { at + 1 } else { node.end };
        }
        out
    }

    pub fn row(&self, shown: Shown) -> Option<Row<'_>> {
        let at = shown.at as usize;
        let node = self.layout.nodes.get(at)?;
        Some(Row {
            path: &node.path,
            name: &node.name,
            depth: node.depth,
            count: self.counts.get(at).copied().unwrap_or(0),
            has_children: node.end > at + 1,
            open: shown.open,
        })
    }
}

/// Whether the selected photos have a keyword: the tick box's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    No,
    Some,
    All,
}

#[derive(Debug, Default)]
struct TickData {
    photos: usize,
    counts: HashMap<String, usize>,
    inside: HashMap<String, Vec<String>>,
}

/// How many of a selection's photos have each keyword itself, counted once per photo.
#[derive(Clone, Debug, Default)]
pub struct Ticks {
    data: Arc<TickData>,
}

impl Ticks {
    pub fn from_keyword_lists<'a>(photos: impl IntoIterator<Item = &'a [String]>) -> Self {
        let mut count = 0usize;
        let mut counts: HashMap<String, usize> = HashMap::new();
        let mut shown: HashMap<String, String> = HashMap::new();
        let mut seen = HashSet::new();
        for keywords in photos {
            count += 1;
            seen.clear();
            for keyword in keywords {
                let clean = clean(keyword);
                let key = clean.to_lowercase();
                if seen.insert(key.clone()) {
                    *counts.entry(key.clone()).or_default() += 1;
                    shown.entry(key).or_insert(clean);
                }
            }
        }
        let mut inside: HashMap<String, Vec<String>> = HashMap::new();
        let mut applied: Vec<(&String, &String)> = shown.iter().collect();
        applied.sort();
        for (key, as_written) in applied {
            let name = as_written.rsplit('|').next().unwrap_or(as_written);
            for (at, _) in key.match_indices('|') {
                let Some(above) = key.get(..at) else { continue };
                let names = inside.entry(above.to_string()).or_default();
                if !names.iter().any(|known| same(known, name)) {
                    names.push(name.to_string());
                }
            }
        }
        Ticks { data: Arc::new(TickData { photos: count, counts, inside }) }
    }

    pub fn photos(&self) -> usize {
        self.data.photos
    }

    pub fn inside(&self, path: &str) -> &[String] {
        self.data.inside.get(&clean(path).to_lowercase()).map_or(&[], Vec::as_slice)
    }

    pub fn tick(&self, path: &str) -> Tick {
        match self.data.counts.get(&clean(path).to_lowercase()).copied().unwrap_or(0) {
            0 => Tick::No,
            count if count >= self.data.photos => Tick::All,
            _ => Tick::Some,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DropTarget {
    TopLevel,
    Keyword(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropRefusal {
    InsideSelf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DropPlan {
    Ignore,
    Refused(DropRefusal),
    Move { keyword: String, parent: Option<String>, to: String },
    Merge { keyword: String, parent: Option<String>, to: String },
}

/// Resolve a keyword drop from canonical paths. `destination_exists` is for the resulting `to`.
pub fn plan_keyword_drop(keyword: &str, parent: Option<&str>, destination_exists: bool) -> DropPlan {
    if parent.is_some_and(|parent| is_under(parent, keyword)) {
        return DropPlan::Refused(DropRefusal::InsideSelf);
    }
    let leaf = keyword.rsplit('|').next().unwrap_or(keyword);
    let to = parent.map_or_else(|| leaf.to_string(), |parent| format!("{parent}|{leaf}"));
    if same(&to, keyword) {
        return DropPlan::Ignore;
    }
    let keyword = keyword.to_string();
    let parent = parent.map(str::to_string);
    if destination_exists { DropPlan::Merge { keyword, parent, to } } else { DropPlan::Move { keyword, parent, to } }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PhotoDrop {
    pub total: usize,
    pub lacking: usize,
}

impl PhotoDrop {
    pub fn already(&self) -> bool {
        self.lacking == 0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RevealError {
    Unknown,
    Filtered(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reveal {
    pub path: String,
    /// Parent levels to open when no filter is active.
    pub open: Vec<String>,
}

/// Resolve `ui.revealWidget` against the current flat tree, filter and open levels.
pub fn reveal(flat: &Flat, path: &str, filter: &str, open: &[String]) -> Result<Reveal, RevealError> {
    let place = flat.place(path).ok_or(RevealError::Unknown)?;
    let canonical = flat.path(place).to_string();
    if filter.trim().is_empty() {
        let levels: Vec<&str> = canonical.split('|').collect();
        let mut additions = Vec::new();
        for depth in 1..levels.len() {
            let parent = levels.get(..depth).map(|levels| levels.join("|").to_lowercase()).unwrap_or_default();
            if !open.iter().any(|known| same(known, &parent)) {
                additions.push(parent);
            }
        }
        return Ok(Reveal { path: canonical, open: additions });
    }
    let rows = flat.rows(filter, open);
    if rows.binary_search_by_key(&place, |shown| shown.at as usize).is_err() {
        return Err(RevealError::Filtered(filter.trim().to_string()));
    }
    Ok(Reveal { path: canonical, open: Vec::new() })
}

/// Whether `path` is in the Keyword List multi-selection, ignoring case.
pub fn keyword_picked(selected: &BTreeSet<String>, path: &str) -> bool {
    selected.iter().any(|known| same(known, path))
}

/// After `from` became `to`, follow it in the picked keyword and maintain opened containing levels.
pub fn follow(selected: &mut Option<String>, open: &mut Vec<String>, from: &str, to: &str) {
    if let Some(picked) = selected.clone()
        && is_under(&picked, from)
    {
        *selected = Some(reparent(&picked, from, to));
    }
    for level in open.iter_mut() {
        if is_under(level, from) {
            *level = reparent(level, from, to).to_lowercase();
        }
    }
    let levels: Vec<&str> = to.split('|').collect();
    for depth in 1..levels.len() {
        let parent = levels.get(..depth).map(|levels| levels.join("|").to_lowercase()).unwrap_or_default();
        if !open.iter().any(|known| same(known, &parent)) {
            open.push(parent);
        }
    }
}

/// Whether a keyword being dragged can be nested under `target`.
pub fn may_drop_inside(target: &str, dragged: &str) -> bool {
    !is_under(target, dragged)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuAction {
    CreateInside(String),
    Edit(String),
    SetDefaultParent { path: String, on: bool },
    UseAsShortcut(String),
    AddToSelected(String),
    RemoveFromSelected(String),
    ShowPhotos(String),
    PurgeUnused,
    Delete(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    TogglePanel,
    ToggleOpen { path: String, open: bool },
    Select(String),
    Edit(String),
    CreateKeyword,
    DeleteKeyword(String),
    StartKeywordDrag(String),
    CancelKeywordDrag(String),
    DropKeyword { keyword: String, target: DropTarget },
    DropPhotos { ids: Vec<u64>, path: String },
    EndPhotoDrag,
    Check { path: String, remove: bool },
    ShowPhotos(String),
    Menu(MenuAction),
    RevealTaken(String),
}
