//! Pure Import Review models: candidate snapshots, selection policy, sizing, scan notes and XMP
//! warning aggregation.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use crate::files::{ImportDraft, SourceSummary};

/// The review dialog's first size (points). It can be resized; the photo grid takes the height.
pub const DIALOG_SIZE: [f32; 2] = [960.0, 720.0];

pub const THUMB_SIZE_MIN: f32 = 80.0;
pub const THUMB_SIZE_MAX: f32 = 320.0;
pub const THUMB_SIZE_DEFAULT: f32 = 116.0;

/// Room below the grid before it has been measured (more than the options and buttons take).
pub const DEFAULT_BELOW_GRID: f32 = 360.0;

/// Bound values from saved preferences and the control channel before laying out the grid.
pub fn thumb_size(size: f32) -> f32 {
    if size.is_finite() { size.clamp(THUMB_SIZE_MIN, THUMB_SIZE_MAX) } else { THUMB_SIZE_DEFAULT }
}

/// A few physical-pixel sizes avoid decoding on every point of a slider drag. The engine caps
/// candidate previews at 1024 pixels; this covers the largest tile at up to 3x display density.
pub fn thumb_edge(size: f32, pixels_per_point: f32) -> usize {
    let scale = if pixels_per_point.is_finite() && pixels_per_point > 0.0 { pixels_per_point } else { 1.0 };
    let pixels = (thumb_size(size) - 8.0) * scale;
    [192, 384, 512, 768, 1024].into_iter().find(|edge| *edge as f32 >= pixels).unwrap_or(1024)
}

/// Height of the photo grid: what is `available` once `below` (options and buttons) is left free,
/// in whole points so the window never grows by a fraction each frame, and at least one `row`.
pub fn grid_height(available: f32, below: f32, row: f32) -> f32 {
    let h = (available - below.max(0.0)).floor();
    if h.is_finite() { h.max(row) } else { (DIALOG_SIZE[1] - DEFAULT_BELOW_GRID).max(row) }
}

/// One candidate file as the review sees it. Strings stay borrowed from the host's scan result.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Candidate<'a> {
    pub path: &'a str,
    pub name: &'a str,
    pub format: &'a str,
    pub width: u32,
    pub height: u32,
    pub file_size: u64,
    pub captured: Option<&'a str>,
    /// `"path"` (already in the library) or `"content"` (same bytes in the library or earlier in
    /// this list).
    pub duplicate: Option<&'a str>,
    pub existing: Option<u64>,
    pub local: bool,
    pub browsed_twin: Option<&'a str>,
    pub error: Option<&'a str>,
    pub in_trash: bool,
}

/// The review's meaning for a candidate's badge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    WillBeRestored,
    WillBeReplaced,
    InRecentlyDeleted,
    InLibrary,
    Duplicate,
    Unreadable,
}

impl Badge {
    pub const fn label_key(self) -> &'static str {
        match self {
            Badge::WillBeRestored => "Will be restored",
            Badge::WillBeReplaced => "Will be replaced",
            Badge::InRecentlyDeleted => "In Recently Deleted",
            Badge::InLibrary => "In library",
            Badge::Duplicate => "Duplicate",
            Badge::Unreadable => "Unreadable",
        }
    }
}

/// A candidate's file type, as the review groups them: its format, or its extension when the
/// probe named none (`JPEG` and `JPG` are one type).
pub fn file_type(c: Candidate<'_>) -> String {
    let f = if c.format.trim().is_empty() {
        Path::new(c.path).extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default()
    } else {
        c.format.to_string()
    };
    match f.trim().to_uppercase().as_str() {
        "JPEG" => "JPG".into(),
        "TIFF" => "TIF".into(),
        "" => "?".into(),
        other => other.to_string(),
    }
}

/// The file types among the candidates (`ARW`, `JPG`..., upper case, sorted) and how many of each.
pub fn file_types(candidates: &[Candidate<'_>]) -> Vec<(String, usize)> {
    let mut types: BTreeMap<String, usize> = Default::default();
    for c in candidates {
        *types.entry(file_type(*c)).or_default() += 1;
    }
    types.into_iter().collect()
}

/// Candidate `i` is a file whose photo is only browsed (Local): the scan offers it (it isn't in
/// the library).
pub fn is_browsed(c: Candidate<'_>) -> bool {
    c.error.is_none() && c.duplicate.is_none() && c.local
}

/// Copying leaves a browsed photo out, so a file with the same bytes that no library photo has
/// is what brings that content in.
pub fn is_copy_twin(c: Candidate<'_>, copy: bool) -> bool {
    copy && c.browsed_twin.is_some() && !c.local && c.error.is_none() && c.duplicate == Some("content") && c.existing.is_none()
}

/// A readable file the library doesn't have, or one whose photo is in Recently Deleted.
pub fn importable(c: Candidate<'_>, trashed: bool, copy: bool) -> bool {
    (c.error.is_none() && (c.duplicate.is_none() || trashed) && !(copy && c.local)) || is_copy_twin(c, copy)
}

/// Candidate `i` is checked by Check All and the file type toggles: with "Leave them", a file in
/// Recently Deleted is only checked by hand.
pub fn checked_by_default(c: Candidate<'_>, trashed: bool, copy: bool, on_deleted: &str) -> bool {
    importable(c, trashed, copy) && !(trashed && on_deleted.is_empty())
}

/// Importing a checked browsed file as it stands joins the library with its record (Promote).
pub fn promotes_browsed(c: Candidate<'_>, checked: bool, copy: bool, trashed: bool, on_deleted: &str) -> bool {
    !copy && checked && c.local && c.error.is_none() && (is_browsed(c) || (trashed && on_deleted == "fresh"))
}

/// Whether keywords, a preset or a metadata preset are set for this import.
pub fn has_options(keywords: &str, preset: &str, metadata_preset: &str) -> bool {
    keywords.split(',').any(|keyword| !keyword.trim().is_empty()) || !preset.is_empty() || !metadata_preset.is_empty()
}

/// Keywords or a preset are set while a checked browsed photo would join the library as it is.
pub fn options_skip_browsed<'a, I>(candidates: I, checked: &[bool], trashed: &[bool], copy: bool, on_deleted: &str, has_options: bool) -> bool
where
    I: IntoIterator<Item = Candidate<'a>>,
{
    has_options
        && candidates
            .into_iter()
            .enumerate()
            .any(|(i, c)| promotes_browsed(c, checked.get(i).copied().unwrap_or(false), copy, trashed.get(i).copied().unwrap_or(false), on_deleted))
}

/// Skipped candidates: (already in the library, identical copies within the source, in Recently
/// Deleted).
pub fn dup_counts<'a, I>(candidates: I, trashed: &[bool], copy: bool) -> (usize, usize, usize)
where
    I: IntoIterator<Item = Candidate<'a>>,
{
    let trashed_count = trashed.iter().filter(|t| **t).count();
    let (mut duplicates, mut content, mut twins, mut browsed) = (0, 0, 0, 0);
    for c in candidates {
        duplicates += usize::from(c.duplicate.is_some());
        content += usize::from(c.duplicate == Some("content") && c.existing.is_none());
        twins += usize::from(is_copy_twin(c, copy));
        browsed += usize::from(copy && is_browsed(c));
    }
    let in_source = content.saturating_sub(twins);
    let dups = (duplicates + browsed).saturating_sub(trashed_count + twins).saturating_sub(in_source);
    (dups, in_source, trashed_count)
}

/// A cell's tooltip: path, size, format and capture time, after, for an unreadable file, the error
/// the scan hit, so "Unreadable" says why. The error comes first, without the path a scan error
/// starts with: a tooltip doesn't scroll, so what a deep path pushes past the window's edge is lost.
pub fn candidate_tip(c: &Candidate<'_>) -> String {
    let reason = |e: &'_ str| e.strip_prefix(c.path).and_then(|r| r.strip_prefix(':')).map(str::to_owned).unwrap_or_else(|| e.to_owned());
    let error = c.error.map(reason);
    let error = error.as_deref().map(str::trim).filter(|e| !e.is_empty());
    format!(
        "{}{}\n{} × {} · {} · {:.1} MB{}",
        error.map(|e| format!("{e}\n")).unwrap_or_default(),
        c.path,
        c.width,
        c.height,
        c.format,
        c.file_size as f64 / 1e6,
        c.captured.map(|d| format!("\n{}", d.replace('T', " "))).unwrap_or_default()
    )
}

/// The badge a candidate shows in the grid, when it has one.
pub fn badge(c: Candidate<'_>, on: bool, copy: bool, on_deleted: &str) -> Option<Badge> {
    match (c.duplicate, c.error) {
        // checked with "Leave them", the file goes without `onDeleted`: the engine restores it
        (Some(_), _) if c.in_trash && on => Some(if on_deleted == "fresh" { Badge::WillBeReplaced } else { Badge::WillBeRestored }),
        (Some(_), _) if is_copy_twin(c, copy) => None,
        (Some(_), _) if c.in_trash => Some(Badge::InRecentlyDeleted),
        (Some("path"), _) => Some(Badge::InLibrary),
        (Some(_), _) => Some(Badge::Duplicate),
        (None, None) if copy && is_browsed(c) => Some(Badge::InLibrary),
        (None, Some(_)) => Some(Badge::Unreadable),
        _ => None,
    }
}

/// The one line that says what the scan left out, for the review's header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScanNote {
    pub limited: bool,
    pub unreadable: usize,
    pub unsupported: usize,
}

/// `None` when the scan left nothing out.
pub fn scan_note(limited: bool, unreadable: usize, unsupported: usize) -> Option<ScanNote> {
    (limited || unreadable > 0 || unsupported > 0).then_some(ScanNote { limited, unreadable, unsupported })
}

/// How the source is described in the review, independent of the filesystem.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceLabel {
    Folder(String),
    File(String),
    Files(usize),
    Folders(usize),
    FilesAndFolders { files: usize, folders: usize },
}

/// The import source in a few words.
pub fn source_summary(summary: &SourceSummary) -> SourceLabel {
    match summary {
        SourceSummary::Folder(name) => SourceLabel::Folder(name.clone()),
        SourceSummary::File(name) => SourceLabel::File(name.clone()),
        SourceSummary::Many { files, folders } => match (*files, *folders) {
            (_, 0) => SourceLabel::Files(*files),
            (0, f) => SourceLabel::Folders(f),
            (files, folders) => SourceLabel::FilesAndFolders { files, folders },
        },
    }
}

/// Pure selection state for one Import Review. Every method takes the candidate snapshot so the
/// host and the UI apply one policy.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    pub checked: Vec<bool>,
    pub trashed: Vec<bool>,
    pub copy: bool,
    pub move_files: bool,
    pub on_deleted: String,
    pub last_clicked: Option<usize>,
}

impl Selection {
    pub fn new(candidates: &[Candidate<'_>]) -> Self {
        Self {
            checked: candidates.iter().map(|c| c.duplicate.is_none() && c.error.is_none()).collect(),
            on_deleted: "restore".into(),
            ..Default::default()
        }
    }

    pub fn is_trashed(&self, i: usize) -> bool {
        self.trashed.get(i).copied().unwrap_or(false)
    }

    pub fn is_browsed(&self, candidates: &[Candidate<'_>], i: usize) -> bool {
        candidates.get(i).is_some_and(|c| is_browsed(*c))
    }

    pub fn importable(&self, candidates: &[Candidate<'_>], i: usize) -> bool {
        candidates.get(i).is_some_and(|c| importable(*c, self.is_trashed(i), self.copy))
    }

    pub fn is_copy_twin(&self, candidates: &[Candidate<'_>], i: usize) -> bool {
        candidates.get(i).is_some_and(|c| is_copy_twin(*c, self.copy))
    }

    pub fn checked_by_default(&self, candidates: &[Candidate<'_>], i: usize) -> bool {
        candidates.get(i).is_some_and(|c| checked_by_default(*c, self.is_trashed(i), self.copy, &self.on_deleted))
    }

    pub fn set_trashed(&mut self, candidates: &[Candidate<'_>], trashed: Vec<bool>) {
        self.trashed = trashed;
        for i in 0..candidates.len() {
            if !self.is_trashed(i) {
                continue;
            }
            let on = self.checked_by_default(candidates, i);
            if let Some(c) = self.checked.get_mut(i) {
                *c = on;
            }
        }
    }

    pub fn set_transfer(&mut self, candidates: &[Candidate<'_>], copy: bool, move_files: bool) {
        let switched = copy != self.copy;
        self.copy = copy;
        self.move_files = copy && move_files;
        for i in (0..candidates.len()).filter(|_| switched) {
            if candidates[i].browsed_twin.is_some() && !candidates[i].local {
                let twin = self.is_copy_twin(candidates, i);
                if let Some(checked) = self.checked.get_mut(i) {
                    *checked = twin;
                }
            }
        }
    }

    pub fn set_on_deleted(&mut self, candidates: &[Candidate<'_>], choice: &str) {
        let changed = self.on_deleted.is_empty() != choice.is_empty();
        self.on_deleted = choice.to_string();
        for i in (0..candidates.len()).filter(|_| changed) {
            if self.is_trashed(i)
                && let Some(c) = self.checked.get_mut(i)
            {
                *c = !choice.is_empty();
            }
        }
    }

    /// A click toggles candidate `i`; with `shift`, the range from the last click takes `i`'s state.
    pub fn click(&mut self, candidates: &[Candidate<'_>], i: usize, shift: bool) {
        if !self.importable(candidates, i) {
            return;
        }
        let Some((range, on)) = check_range(&self.checked, self.last_clicked, i, shift) else { return };
        for k in range {
            if self.importable(candidates, k)
                && let Some(c) = self.checked.get_mut(k)
            {
                *c = on;
            }
        }
        self.last_clicked = Some(i);
    }

    pub fn check_all(&mut self, candidates: &[Candidate<'_>]) {
        if self.checked.len() < candidates.len() {
            self.checked.resize(candidates.len(), false);
        }
        for i in 0..candidates.len() {
            self.checked[i] = self.checked_by_default(candidates, i);
        }
    }

    pub fn uncheck_all(&mut self) {
        self.checked.iter_mut().for_each(|c| *c = false);
    }

    /// Any file of type `ty` is checked.
    pub fn type_checked(&self, candidates: &[Candidate<'_>], ty: &str) -> bool {
        candidates.iter().zip(&self.checked).enumerate().any(|(i, (c, on))| *on && self.importable(candidates, i) && file_type(*c) == ty)
    }

    /// Check (the importable ones) or uncheck every file of type `ty`.
    pub fn check_type(&mut self, candidates: &[Candidate<'_>], ty: &str, on: bool) {
        for i in 0..candidates.len() {
            let same = candidates.get(i).is_some_and(|c| file_type(*c) == ty);
            let importable = self.checked_by_default(candidates, i);
            if same && let Some(c) = self.checked.get_mut(i) {
                *c = on && importable;
            }
        }
    }

    pub fn restored_count(&self, candidates: &[Candidate<'_>]) -> usize {
        let restoring = self.on_deleted != "fresh";
        self.checked
            .iter()
            .enumerate()
            .filter(|(i, on)| **on && self.importable(candidates, *i))
            .filter(|(i, _)| restoring && self.is_trashed(*i))
            .count()
    }

    pub fn selected_count(&self, candidates: &[Candidate<'_>]) -> usize {
        (0..candidates.len()).filter(|&i| self.checked.get(i).copied().unwrap_or(false) && self.importable(candidates, i)).count()
    }

    pub fn selected_paths(&self, candidates: &[Candidate<'_>]) -> Vec<String> {
        (0..candidates.len())
            .filter(|&i| self.checked.get(i).copied().unwrap_or(false) && self.importable(candidates, i))
            .filter_map(|i| candidates.get(i).map(|c| c.path.to_string()))
            .collect()
    }

    pub fn first_selected<'a>(&self, candidates: &[Candidate<'a>]) -> Option<Candidate<'a>> {
        (0..candidates.len())
            .find(|&i| self.checked.get(i).copied().unwrap_or(false) && self.importable(candidates, i))
            .and_then(|i| candidates.get(i).copied())
    }

    pub fn options_skip_browsed(&self, candidates: &[Candidate<'_>], has_options: bool) -> bool {
        options_skip_browsed(candidates.iter().copied(), &self.checked, &self.trashed, self.copy, &self.on_deleted, has_options)
    }

    /// Reconcile the transfer and Recently Deleted choices the form edited with the selection
    /// policy, then keep both halves in agreement.
    pub fn sync_draft(&mut self, candidates: &[Candidate<'_>], draft: &mut ImportDraft) {
        self.set_transfer(candidates, draft.copy, draft.move_files);
        self.set_on_deleted(candidates, &draft.on_deleted);
        draft.copy = self.copy;
        draft.move_files = self.move_files;
        draft.on_deleted = self.on_deleted.clone();
    }
}

/// Return the range and new check state for a click. With `shift` and a live anchor, the range
/// runs from that anchor to `item`; otherwise it is just `item`. The host applies the change only
/// to eligible candidates, leaving duplicates and unavailable files alone.
pub fn check_range(checked: &[bool], anchor: Option<usize>, item: usize, shift: bool) -> Option<(std::ops::RangeInclusive<usize>, bool)> {
    let on = !*checked.get(item)?;
    let from = anchor.filter(|a| shift && *a < checked.len()).unwrap_or(item);
    Some((from.min(item)..=from.max(item), on))
}

/// The Import Review view model: candidate snapshots, selection state, the options draft and the
/// scan limits.
#[derive(Clone, Debug, PartialEq)]
pub struct Review<'a> {
    pub candidates: &'a [Candidate<'a>],
    pub selection: Selection,
    pub draft: ImportDraft,
    pub scan_limited: bool,
    pub unreadable: usize,
    pub unsupported: usize,
}

impl<'a> Review<'a> {
    pub fn dup_counts(&self) -> (usize, usize, usize) {
        dup_counts(self.candidates.iter().copied(), &self.selection.trashed, self.selection.copy)
    }

    pub fn scan_note(&self) -> Option<ScanNote> {
        scan_note(self.scan_limited, self.unreadable, self.unsupported)
    }

    pub fn first_selected(&self) -> Option<Candidate<'a>> {
        self.selection.first_selected(self.candidates)
    }
}

/// Closed intents emitted by the dialog to its host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Intent {
    PickDestination,
    PickBackup,
    SaveRecipe,
    SetThumbSize(f32),
}

pub const MAX_WARNING_LINES: usize = 6;
pub const MAX_WARNING_FIELDS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WarningCode {
    CameraProfile,
    UprightGeometry,
    UnmappedXmp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UprightMode {
    Off,
    Auto,
    Level,
    Vertical,
    Full,
    Guided,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    pub path: String,
    pub code: WarningCode,
    pub profile: Option<String>,
    pub mode: Option<UprightMode>,
    pub fields: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WarningGroup {
    pub warning: Warning,
    pub count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WarningSummary {
    pub total: usize,
    pub lines: Vec<WarningGroup>,
    pub more: usize,
}

/// Warnings that say the same thing about different photos, one entry per distinct message in
/// first-seen order.
pub fn grouped_warnings(warnings: &[Warning]) -> Vec<WarningGroup> {
    let mut by_key: HashMap<String, usize> = HashMap::new();
    let mut groups: Vec<WarningGroup> = Vec::new();
    for w in warnings {
        let key = warning_key(w);
        match by_key.get(&key) {
            Some(&i) => groups[i].count = groups[i].count.saturating_add(1),
            None => {
                by_key.insert(key, groups.len());
                groups.push(WarningGroup { warning: w.clone(), count: 1 });
            }
        }
    }
    groups
}

fn warning_key(w: &Warning) -> String {
    match w.code {
        WarningCode::CameraProfile => format!("profile:{}", w.profile.as_deref().unwrap_or_default()),
        WarningCode::UprightGeometry => match w.mode.unwrap_or(UprightMode::Unknown) {
            mode @ (UprightMode::Auto | UprightMode::Level | UprightMode::Vertical | UprightMode::Full) => {
                format!("upright:{mode:?}")
            }
            _ => "upright:unsupported".to_owned(),
        },
        WarningCode::UnmappedXmp => {
            let mut fields = w.fields.clone();
            fields.sort_unstable();
            format!("xmp:{}", fields.join("\u{1f}"))
        }
    }
}

/// The field names one warning line lists, in canonical order and capped, plus how many were left
/// out.
pub fn warning_fields(fields: &[String]) -> (Vec<String>, usize) {
    let mut fields = fields.to_vec();
    fields.sort_unstable();
    let omitted = fields.len().saturating_sub(MAX_WARNING_FIELDS);
    fields.truncate(MAX_WARNING_FIELDS);
    (fields, omitted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::{ImportDraft, SourceSummary};

    #[test]
    fn selection_shift_click_and_twins_follow_the_review_policy() {
        let a = Candidate { path: "a.png", name: "a.png", local: true, existing: Some(1), ..Default::default() };
        let twin = |path, local, stands_in: bool| Candidate {
            path,
            name: path,
            local,
            duplicate: Some("content"),
            browsed_twin: stands_in.then_some("a.png"),
            ..Default::default()
        };
        let candidates = [a, twin("b.png", true, false), twin("c.png", false, true), twin("d.png", false, false)];
        let mut selection = Selection::new(&candidates);
        assert_eq!(selection.selected_paths(&candidates), ["a.png"]);
        assert_eq!(dup_counts(candidates.iter().copied(), &selection.trashed, selection.copy), (0, 3, 0));
        selection.set_transfer(&candidates, true, false);
        assert_eq!(selection.selected_paths(&candidates), ["c.png"]);
        assert_eq!(dup_counts(candidates.iter().copied(), &selection.trashed, selection.copy), (1, 2, 0));
        selection.set_transfer(&candidates, false, false);
        assert_eq!(selection.selected_paths(&candidates), ["a.png"]);

        let mut candidates: Vec<Candidate> =
            (0..6).map(|_| Candidate { path: "img.jpg", name: "img.jpg", format: "JPG", ..Default::default() }).collect();
        candidates[3].duplicate = Some("content");
        let mut selection = Selection::new(&candidates);
        selection.click(&candidates, 1, false);
        selection.click(&candidates, 4, true);
        assert_eq!(selection.checked, [true, false, false, false, false, true]);
    }

    #[test]
    fn scan_note_and_source_summary_are_pure_models() {
        assert_eq!(scan_note(false, 0, 0), None);
        assert_eq!(scan_note(true, 2, 1), Some(ScanNote { limited: true, unreadable: 2, unsupported: 1 }));
        assert_eq!(source_summary(&SourceSummary::Folder("Trip".into())), SourceLabel::Folder("Trip".into()));
        assert_eq!(source_summary(&SourceSummary::Many { files: 2, folders: 0 }), SourceLabel::Files(2));
        assert_eq!(source_summary(&SourceSummary::Many { files: 0, folders: 3 }), SourceLabel::Folders(3));
        assert_eq!(source_summary(&SourceSummary::Many { files: 2, folders: 3 }), SourceLabel::FilesAndFolders { files: 2, folders: 3 });
    }

    #[test]
    fn warning_groups_collapse_equivalent_messages_and_cap_fields() {
        let profile =
            Warning { path: "a.ARW".into(), code: WarningCode::CameraProfile, profile: Some("Faithful".into()), mode: None, fields: vec![] };
        let many: Vec<String> = (0..10).map(|i| format!("F{i:02}")).collect();
        let fields = Warning { path: "b.ARW".into(), code: WarningCode::UnmappedXmp, profile: None, mode: None, fields: many.clone() };
        let unsupported =
            |mode| Warning { path: "c.ARW".into(), code: WarningCode::UprightGeometry, profile: None, mode: Some(mode), fields: vec![] };
        let warnings = vec![profile.clone(), profile, fields.clone(), unsupported(UprightMode::Off), unsupported(UprightMode::Guided)];
        let groups = grouped_warnings(&warnings);
        assert_eq!(groups.iter().map(|g| g.count).collect::<Vec<_>>(), [2, 1, 2]);
        let (names, omitted) = warning_fields(&fields.fields);
        assert_eq!(omitted, 2);
        assert_eq!(names.len(), MAX_WARNING_FIELDS);
        assert!(names.windows(2).all(|pair| pair[0] <= pair[1]));
    }

    #[test]
    fn badge_and_options_reconcile_copy_and_recently_deleted() {
        let browsed = Candidate { path: "a.png", name: "a.png", local: true, ..Default::default() };
        assert_eq!(badge(browsed, false, true, "restore"), Some(Badge::InLibrary));
        let trashed = Candidate { path: "b.png", name: "b.png", duplicate: Some("content"), in_trash: true, ..Default::default() };
        assert_eq!(badge(trashed, false, false, "restore"), Some(Badge::InRecentlyDeleted));
        assert_eq!(badge(trashed, true, false, "fresh"), Some(Badge::WillBeReplaced));
        let candidates = [browsed];
        let selection = Selection::new(&candidates);
        assert!(selection.options_skip_browsed(&candidates, true));
        let mut draft = ImportDraft { keywords: "beach".into(), ..Default::default() };
        assert!(has_options(&draft.keywords, &draft.preset, &draft.metadata_preset));
        draft.keywords.clear();
        assert!(!has_options(&draft.keywords, &draft.preset, &draft.metadata_preset));
    }

    #[test]
    fn sizing_helpers_keep_bounds_and_grid_floor() {
        assert_eq!(thumb_size(f32::NAN), THUMB_SIZE_DEFAULT);
        assert_eq!(thumb_size(1.0), THUMB_SIZE_MIN);
        assert_eq!(thumb_size(500.0), THUMB_SIZE_MAX);
        assert_eq!(thumb_edge(116.0, 1.0), 192);
        assert_eq!(thumb_edge(320.0, 3.0), 1024);
        assert_eq!(grid_height(700.0, 300.0, 142.0), 400.0);
        assert_eq!(grid_height(200.0, 300.0, 142.0), 142.0);
    }
}
