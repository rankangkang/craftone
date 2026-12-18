//! Keyword chips, suggestions, Enter Keywords parsing state and keyword-set display models.
use std::ops::Range;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chip {
    pub path: String,
    pub have: usize,
    pub of: usize,
}

impl Chip {
    pub fn on_all(&self) -> bool {
        self.have >= self.of
    }
}

/// The Enter Keywords text of the selection's keywords `chips`: each keyword's path, with commas
/// between them and an asterisk after a keyword only some of the selected photos have.
pub fn entered_text(chips: &[Chip]) -> String {
    chips
        .iter()
        .map(|c| {
            let in_quotes = || format!("\"{}\"", c.path.replace('"', "\"\""));
            let held = c.path.contains([',', '\n', '"', '>', '<']);
            if !c.on_all() && held {
                format!("{}*", in_quotes())
            } else if !c.on_all() {
                format!("{}*", c.path)
            } else if held || c.path.ends_with('*') {
                in_quotes()
            } else {
                c.path.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The text being typed in the Add keyword box: what follows its last comma.
pub fn typing(text: &str) -> &str {
    text.rsplit(',').next().unwrap_or("").trim()
}

/// What the Add keyword box offers for the text typed in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Offers {
    pub keywords: Vec<String>,
    pub create: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entered {
    pub add: Vec<String>,
    pub remove: Vec<String>,
}

impl Entered {
    pub fn is_empty(&self) -> bool {
        self.add.is_empty() && self.remove.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub parent: String,
    pub chips: Vec<(String, Chip)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Heading(usize),
    Chips(usize, Range<usize>),
    More(usize),
    Fewer,
}

pub const LINES: usize = 8;
pub const SLACK: usize = 2;
pub const GAP: f32 = 6.0;
pub const CROSS_W: f32 = 22.0;
pub const OFFERS: usize = 8;
/// The name of the pseudo set of the most recently added keywords.
pub const RECENT: &str = "Recent Keywords";
/// How many passes an Add Keywords focus request stays valid.
pub const FOCUS_PASSES: u64 = 2;

/// What the Keywording box shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    Enter,
    #[default]
    Keywords,
    Containing,
    WillExport,
}

/// How the selection's keywords are laid out as chips.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    #[default]
    Paths,
    Grouped,
}

/// What an edit of the Enter Keywords text gives to and takes off the selected photos.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owner {
    pub library: u64,
    pub active: Option<u64>,
    pub selected: Arc<[u64]>,
    pub changes: u64,
}

/// The keyword set's current choice and the nine slots Alt+1..9 apply.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeywordSets {
    pub current: String,
    pub recent: bool,
    pub names: Vec<String>,
    pub slots: Vec<String>,
}

/// The display model of one pass of the right-hand Keywords panel.
#[derive(Clone, Debug)]
pub struct Model {
    pub owner: Owner,
    /// Stable hash of the selected photo ids (for "show every keyword of this selection").
    pub selection_key: u64,
    pub chips: Arc<Vec<Chip>>,
    pub groups: Arc<Vec<Group>>,
    /// Read-only names for the Containing or Will Export views.
    pub names: Arc<Vec<Chip>>,
    pub sets: KeywordSets,
    pub suggestions: Arc<Vec<String>>,
    /// Keywords every selected photo has (what the Add field offers exclude).
    pub have: Vec<String>,
    /// Distinct selected photos that are in the library.
    pub selected_photos: usize,
    pub view: View,
    pub layout: Layout,
    pub show_all: bool,
    pub painting: Option<String>,
    pub painter_text: String,
    pub focus_keywords: Option<u64>,
    pub workspace: bool,
}

/// An Enter Keywords edit kept between passes, with the selection it started on.
#[derive(Clone, Debug)]
pub struct Draft {
    pub text: String,
    pub start: Arc<Vec<Chip>>,
    pub ids: Arc<[u64]>,
    pub owner: Owner,
    pub refused: bool,
}

impl Draft {
    pub fn new(text: String, start: Arc<Vec<Chip>>, owner: Owner) -> Self {
        let mut seen = std::collections::HashSet::new();
        let ids: Arc<[u64]> = owner.selected.iter().copied().filter(|id| seen.insert(*id)).collect();
        Self { text, start, ids, owner, refused: false }
    }

    /// Whether the edit is still for the same photos, in the same library, with no other selection since.
    pub fn is_for(&self, owner: &Owner) -> bool {
        self.owner.library == owner.library && self.owner.changes == owner.changes && self.owner.selected == owner.selected
    }
}

/// UI-only actions emitted by the panel and applied to host state after the pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    View(View),
    ChipsAll(Option<u64>),
    ConsumeFocus,
    PainterText(String),
    ShowPhotos { path: String },
    EditKeyword { path: String },
    EditSet { replaces: Option<String>, name: String, slots: Vec<String> },
    SaveSet,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Add { owner: Owner, keyword: String },
    Remove { owner: Owner, path: String, have: usize },
    AddMany { owner: Owner, ids: Arc<[u64]>, keywords: Vec<String> },
    UseSet { name: String },
    DeleteSet { name: String },
    ToggleSet { owner: Owner, index: usize },
    Enter { owner: Owner, ids: Arc<[u64]>, add: Vec<String>, remove: Vec<String> },
    Paint { keyword: Option<String> },
}

/// A chip's label within `room`, with " › " between levels and an asterisk when partial.
pub fn chip_label(path: &str, partial: bool, room: f32, measure: impl Fn(&str) -> f32) -> String {
    let full = path.replace('|', " › ");
    let marker = if partial { " *" } else { "" };
    let whole = format!("{full}{marker}");
    if measure(&whole) <= room {
        return whole;
    }
    let chars: Vec<char> = full.chars().collect();
    let mut best = format!("…{marker}");
    for start in (0..chars.len()).rev() {
        let tail: String = chars.get(start..).map(|c| c.iter().collect()).unwrap_or_default();
        let candidate = format!("…{}{marker}", tail.trim_start());
        if measure(&candidate) > room {
            break;
        }
        best = candidate;
    }
    best
}

pub fn grouped(chips: &[Chip]) -> Vec<Group> {
    use std::collections::{BTreeMap, HashMap};
    const SEP: char = '|';
    let sep = SEP.to_string();
    let head = |levels: &[&str], depth: usize| levels.get(..depth).unwrap_or_default().join(&sep);
    let tail = |levels: &[&str], depth: usize| levels.get(depth..).unwrap_or_default().join(&sep);
    let mut inside: HashMap<String, usize> = HashMap::new();
    for c in chips {
        let levels: Vec<&str> = c.path.split(SEP).collect();
        for depth in 1..levels.len() {
            *inside.entry(head(&levels, depth).to_lowercase()).or_default() += 1;
        }
    }
    let mut groups: BTreeMap<String, Group> = BTreeMap::new();
    for c in chips {
        let levels: Vec<&str> = c.path.split(SEP).collect();
        let shared = |depth: &usize| inside.get(&head(&levels, *depth).to_lowercase()).is_some_and(|n| *n > 1);
        let depth = (1..levels.len()).rev().find(shared).unwrap_or(0);
        let parent = head(&levels, depth);
        let key = parent.to_lowercase().replace(SEP, "\u{1}");
        groups.entry(key).or_insert_with(|| Group { parent, chips: Vec::new() }).chips.push((tail(&levels, depth), c.clone()));
    }
    groups.into_values().collect()
}

pub fn rows_of(widths: &[f32], avail: f32, gap: f32) -> Vec<Range<usize>> {
    let mut rows = Vec::new();
    let (mut start, mut used) = (0, 0.0_f32);
    for (i, w) in widths.iter().enumerate() {
        let w = if w.is_finite() { w.max(0.0) } else { 0.0 };
        if i > start && used + gap + w > avail {
            rows.push(start..i);
            (start, used) = (i, w);
        } else {
            used = if i == start { w } else { used + gap + w };
        }
    }
    if start < widths.len() {
        rows.push(start..widths.len());
    }
    rows
}

/// The room a chip needs besides its name: the space before it and, with a ×, the ×'s target.
pub fn chip_edges(cross: bool) -> f32 {
    8.0 + if cross { CROSS_W } else { 8.0 }
}

/// The whole-name box's lines, planned from the widths of its first chips, of `total` chips in all.
pub fn path_lines(widths: Vec<f32>, total: usize, avail: f32, gap: f32, all: bool) -> Vec<Line> {
    let mut out = lines(&[(false, widths)], avail, gap, all);
    let shown: usize = out.iter().map(|l| if let Line::Chips(_, row) = l { row.len() } else { 0 }).sum();
    match out.last_mut() {
        Some(Line::More(left)) => *left = total.saturating_sub(shown),
        _ if shown < total && !all => out.push(Line::More(total - shown)),
        _ => {}
    }
    out
}

/// How many chips of a shortened list are measured: more than its shown lines can hold.
pub fn measured(avail: f32) -> usize {
    // the narrowest chip: its edges and a letter
    let narrowest = chip_edges(true) + 4.0;
    let row = if avail.is_finite() && avail > narrowest { ((avail / narrowest) as usize).min(4096) } else { 1 };
    row.saturating_add(1).saturating_mul(LINES + SLACK + 1)
}

/// Normalize a keyword path: trim every level and drop empty levels.
pub fn clean(k: &str) -> String {
    k.split('|').map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>().join("|")
}

/// The same keyword path, whatever the case of any of its letters.
pub fn same(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

/// The key text for keyword-set slot `n` (1..=9) on the current platform.
pub fn shortcut_label(n: usize, mac: bool) -> String {
    if mac { format!("⌥{n}") } else { format!("Alt+{n}") }
}

pub fn lines(groups: &[(bool, Vec<f32>)], avail: f32, gap: f32, all: bool) -> Vec<Line> {
    let mut out = Vec::new();
    for (g, (heading, widths)) in groups.iter().enumerate() {
        if widths.is_empty() {
            continue;
        }
        if *heading {
            out.push(Line::Heading(g));
        }
        out.extend(rows_of(widths, avail, gap).into_iter().map(|row| Line::Chips(g, row)));
    }
    if out.len() <= LINES + SLACK {
        return out;
    }
    if all {
        out.push(Line::Fewer);
        return out;
    }
    out.truncate(LINES);
    if matches!(out.last(), Some(Line::Heading(_))) {
        out.pop();
    }
    let count = |lines: &[Line]| lines.iter().map(|l| if let Line::Chips(_, row) = l { row.len() } else { 0 }).sum::<usize>();
    let total: usize = groups.iter().map(|(_, widths)| widths.len()).sum();
    let left = total.saturating_sub(count(&out));
    out.push(Line::More(left));
    out
}

/// The grouped box's suggestion names: each keyword's own leaf, or its whole path when another
/// suggestion has the same leaf.
pub fn suggestion_names(paths: &[String]) -> Vec<String> {
    use std::collections::HashMap;
    const SEP: char = '|';
    let leaf = |p: &str| p.rsplit(SEP).next().unwrap_or(p).to_lowercase();
    let mut named: HashMap<String, usize> = HashMap::new();
    for p in paths {
        *named.entry(leaf(p)).or_default() += 1;
    }
    paths
        .iter()
        .map(|p| if named.get(&leaf(p)).is_some_and(|n| *n > 1) { p.replace(SEP, " › ") } else { p.rsplit(SEP).next().unwrap_or(p).to_string() })
        .collect()
}
