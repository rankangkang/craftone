//! Contributor and AI-model credit data, ordering, name modes and model-table rows.

use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Contributor {
    pub login: &'static str,
    pub display_name: Option<&'static str>,
    pub real_name: Option<&'static str>,
    pub prs: u64,
    pub commits: u64,
    pub lines_added: u64,
    pub lines_deleted: u64,
    pub binary_added: u64,
    pub binary_deleted: u64,
    /// ISO 8601 UTC; empty for someone credited only through a merged PR.
    pub first_commit: &'static str,
    pub last_commit: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Model {
    pub company: &'static str,
    pub model: &'static str,
    pub version: &'static str,
    pub commits: u64,
    pub lines_added: u64,
    pub lines_deleted: u64,
}

/// Which name to show. Display and real names fall back to the `@username` when not given.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NameMode {
    #[default]
    Username,
    DisplayName,
    RealName,
}

impl NameMode {
    pub const ALL: [NameMode; 3] = [NameMode::Username, NameMode::DisplayName, NameMode::RealName];

    pub fn label(self) -> &'static str {
        match self {
            NameMode::Username => "Username",
            NameMode::DisplayName => "Display name",
            NameMode::RealName => "Real name",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortKey {
    Name,
    Prs,
    Commits,
    LinesAdded,
    LinesDeleted,
    LinesDelta,
    BinaryAdded,
    BinaryDeleted,
    #[default]
    FirstCommit,
    LastCommit,
}

impl SortKey {
    pub const ALL: [SortKey; 10] = [
        SortKey::Name,
        SortKey::Prs,
        SortKey::Commits,
        SortKey::LinesAdded,
        SortKey::LinesDeleted,
        SortKey::LinesDelta,
        SortKey::BinaryAdded,
        SortKey::BinaryDeleted,
        SortKey::FirstCommit,
        SortKey::LastCommit,
    ];

    /// Menu label and table header.
    pub fn label(self) -> (&'static str, &'static str) {
        match self {
            SortKey::Name => ("Name (A–Z)", "Name"),
            SortKey::Prs => ("Merged PRs", "PRs"),
            SortKey::Commits => ("Commits", "Commits"),
            SortKey::LinesAdded => ("Lines added", "+LOC"),
            SortKey::LinesDeleted => ("Lines deleted", "−LOC"),
            SortKey::LinesDelta => ("Line delta", "ΔLOC"),
            SortKey::BinaryAdded => ("Binary assets added", "+Bin"),
            SortKey::BinaryDeleted => ("Binary assets removed", "−Bin"),
            SortKey::FirstCommit => ("First commit", "First"),
            SortKey::LastCommit => ("Last commit", "Last"),
        }
    }

    /// Names and dates read naturally oldest/A first; counts read biggest first.
    pub fn default_ascending(self) -> bool {
        matches!(self, SortKey::Name | SortKey::FirstCommit | SortKey::LastCommit)
    }
}

impl Contributor {
    pub fn name(&self, mode: NameMode) -> String {
        let chosen = match mode {
            NameMode::Username => None,
            NameMode::DisplayName => self.display_name,
            NameMode::RealName => self.real_name,
        };
        chosen.map_or_else(|| format!("@{}", self.login), str::to_string)
    }

    pub fn lines_delta(&self) -> i128 {
        i128::from(self.lines_added) - i128::from(self.lines_deleted)
    }

    pub fn profile_url(&self) -> String {
        format!("https://github.com/{}", self.login)
    }

    /// One line with everything we know, for tooltips.
    pub fn summary(&self) -> String {
        format!(
            "@{}: {} PRs, {} commits, +{} / −{} lines (Δ {}), +{} / −{} binary assets, {} – {}",
            self.login,
            self.prs,
            self.commits,
            group(self.lines_added),
            group(self.lines_deleted),
            signed(self.lines_delta()),
            self.binary_added,
            self.binary_deleted,
            day(self.first_commit),
            day(self.last_commit)
        )
    }

    /// The same summary with translated text injected by the presentation layer.
    pub fn summary_with(&self, text: impl FnOnce(&[(&str, String)]) -> String) -> String {
        text(&[
            ("login", self.login.to_owned()),
            ("prs", self.prs.to_string()),
            ("commits", self.commits.to_string()),
            ("added", group(self.lines_added)),
            ("deleted", group(self.lines_deleted)),
            ("delta", signed(self.lines_delta())),
            ("binAdded", self.binary_added.to_string()),
            ("binDeleted", self.binary_deleted.to_string()),
            ("first", day(self.first_commit).to_owned()),
            ("last", day(self.last_commit).to_owned()),
        ])
    }
}

/// Alphabetical key: case-insensitive, ignoring the `@` of usernames.
fn name_key(name: &str) -> String {
    name.trim_start_matches('@').to_lowercase()
}

fn compare(a: &Contributor, b: &Contributor, mode: NameMode, key: SortKey) -> Ordering {
    match key {
        SortKey::Name => name_key(&a.name(mode)).cmp(&name_key(&b.name(mode))),
        SortKey::Prs => a.prs.cmp(&b.prs),
        SortKey::Commits => a.commits.cmp(&b.commits),
        SortKey::LinesAdded => a.lines_added.cmp(&b.lines_added),
        SortKey::LinesDeleted => a.lines_deleted.cmp(&b.lines_deleted),
        SortKey::LinesDelta => a.lines_delta().cmp(&b.lines_delta()),
        SortKey::BinaryAdded => a.binary_added.cmp(&b.binary_added),
        SortKey::BinaryDeleted => a.binary_deleted.cmp(&b.binary_deleted),
        // A PR-only contributor (no commit date) sorts after everyone with a date.
        SortKey::FirstCommit => dated(a.first_commit).cmp(&dated(b.first_commit)),
        SortKey::LastCommit => dated(a.last_commit).cmp(&dated(b.last_commit)),
    }
}

fn dated(d: &str) -> (bool, &str) {
    (d.is_empty(), d)
}

/// Contributor indices in display order. Ties fall back to the name (A–Z) so the order is stable.
pub fn sorted_indices(list: &[Contributor], mode: NameMode, key: SortKey, ascending: bool) -> Vec<usize> {
    let mut v: Vec<usize> = (0..list.len()).collect();
    v.sort_by(|&a, &b| {
        let (a, b) = (&list[a], &list[b]);
        let o = compare(a, b, mode, key);
        let o = if ascending { o } else { o.reverse() };
        o.then_with(|| compare(a, b, mode, SortKey::Name)).then_with(|| a.login.cmp(b.login))
    });
    // Someone with no date for a date sort (credited only through a merged pull request) follows everyone with one in
    // either direction, as the About dialog lists them.
    let undated = |c: &usize| match key {
        SortKey::FirstCommit => list[*c].first_commit.is_empty(),
        SortKey::LastCommit => list[*c].last_commit.is_empty(),
        _ => false,
    };
    v.sort_by_key(|c| undated(c));
    v
}

/// Contributors in display order.
pub fn sorted(list: &[Contributor], mode: NameMode, key: SortKey, ascending: bool) -> Vec<&Contributor> {
    sorted_indices(list, mode, key, ascending).into_iter().map(|index| &list[index]).collect()
}

pub fn group(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub fn signed(n: i128) -> String {
    let g = group(u64::try_from(n.unsigned_abs()).unwrap_or(u64::MAX));
    if n < 0 { format!("−{g}") } else { format!("+{g}") }
}

pub fn day(iso: &str) -> &str {
    if iso.is_empty() { "—" } else { iso.get(..10).unwrap_or(iso) }
}

/// One row of the model-credit table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelRow {
    pub company: String,
    pub model: String,
    pub version: String,
    pub commits: String,
    pub share: String,
    pub lines: String,
}

/// Display rows for the model-credit table. The share is of all commits (or of the most active
/// model when the total is smaller).
pub fn model_rows(models: &[Model], total_commits: u64) -> Vec<ModelRow> {
    let assisted: u64 = models.iter().map(|m| m.commits).max().unwrap_or(0).max(1);
    let total = total_commits.max(assisted).max(1);
    models
        .iter()
        .map(|m| ModelRow {
            company: m.company.to_string(),
            model: m.model.to_string(),
            version: m.version.to_string(),
            commits: group(m.commits),
            share: format!("{:.0}%", 100.0 * m.commits as f64 / total as f64),
            lines: format!("+{} / −{}", group(m.lines_added), group(m.lines_deleted)),
        })
        .collect()
}

/// How the model table's spare width is shared: Company and Model are the text columns.
pub const MODEL_GROW: [f32; 6] = [1.0, 2.0, 0.0, 0.0, 0.0, 0.0];

/// The narrowest a column can be dragged.
pub const MIN_COLUMN: f32 = 28.0;

/// Opening column widths: each column's natural width, with spare room shared by `grow`, so the
/// columns fill `room` exactly. With too little room only growing columns give way, proportionally
/// to their width above [`MIN_COLUMN`], and never below it.
pub fn fit_widths(natural: &[f32], grow: &[f32], room: f32) -> Vec<f32> {
    let spare = room - natural.iter().sum::<f32>();
    let weight = grow.iter().sum::<f32>();
    let slack = |w: f32| (w - MIN_COLUMN).max(0.0);
    let flexible: f32 = natural.iter().zip(grow).filter(|(_, g)| **g > 0.0).map(|(w, _)| slack(*w)).sum();
    natural
        .iter()
        .zip(grow)
        .map(|(w, g)| {
            if *g > 0.0 && spare >= 0.0 {
                w + spare * g / weight
            } else if *g > 0.0 && flexible > 0.0 {
                w - (-spare).min(flexible) * slack(*w) / flexible
            } else {
                *w
            }
        })
        .collect()
}
