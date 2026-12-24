//! Engine-free launch planning and library-problem/chooser state.

use std::path::PathBuf;

use crate::host::{Launch, Unavailable};

pub const ERROR_WINDOW_ID: &str = "library-problem";
pub const CHOOSER_WINDOW_ID: &str = "library-chooser";
pub const ERROR_TITLE_KEY: &str = "Your library couldn't be opened";
pub const CHOOSER_TITLE_KEY: &str = "Open a Library";
pub const ERROR_MISSING_HOME_KEY: &str = "Craftone couldn't find where to keep your library.";
pub const ERROR_AT_KEY: &str = "Craftone couldn't open the library at";
pub const EXPLANATION: &str = "Your photos and edits in it are untouched. You can try again (e.g. after closing another program that has it open or reconnecting its drive), open a different library or create a new one, or continue without a library — then nothing you do is saved.";
pub const CHOOSER_PROMPT_KEY: &str = "Choose the library to open.";
pub const NO_RECENT_KEY: &str = "No recent libraries. Open one from a folder, or make a new one.";
pub const CHECKING_KEY: &str = "Checking…";
pub const SLOW_CHECK_KEY: &str = "Not answering yet: the drive may be asleep or offline";
pub const OPEN_NOW_KEY: &str = "Open now";
pub const LAST_OPENED_KEY: &str = "Last opened";
pub const LIBRARY_STAYS_KEY: &str = "The library itself stays where it is.";
pub const TEMPORARY_SESSION_KEY: &str = "Temporary session — your library isn't open, and nothing you do here is saved.";

pub const ALT_SECONDS: f64 = 2.0;
pub const RECHECK_AFTER: std::time::Duration = std::time::Duration::from_secs(30);
pub const SLOW_AFTER: std::time::Duration = std::time::Duration::from_secs(5);
pub const CHECK_LABEL: &str = "Checking recent libraries";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RecentLibrary {
    pub path: String,
    /// When it was last opened (ISO 8601), if known.
    pub opened: Option<String>,
    /// Why it can't be opened (`None`: it can, or it is still being checked).
    pub unavailable: Option<String>,
    /// Its check hasn't answered yet.
    pub checking: bool,
    /// Its check has gone on longer than [`SLOW_AFTER`].
    pub slow: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chooser {
    pub libraries: Vec<RecentLibrary>,
    pub selected: Option<usize>,
    pub touched: bool,
    pub asked: bool,
    pub over: Option<u64>,
}

/// The row first selected: the last library opened if it can be opened, else the first one that
/// can, else the first row.
pub fn initial_selection(libraries: &[RecentLibrary], last: &str) -> Option<usize> {
    let can = |library: &RecentLibrary| library.unavailable.is_none();
    libraries
        .iter()
        .position(|library| library.path == last && can(library))
        .or_else(|| libraries.iter().position(can))
        .or((!libraries.is_empty()).then_some(0))
}

pub fn choose_later(recent: &[(String, Option<String>)], last: &str) -> Chooser {
    let libraries: Vec<RecentLibrary> = recent
        .iter()
        .map(|(path, opened)| RecentLibrary { path: path.clone(), opened: opened.clone(), unavailable: None, checking: true, slow: false })
        .collect();
    let selected = libraries.iter().position(|library| library.path == last).or((!libraries.is_empty()).then_some(0));
    Chooser { libraries, selected, touched: false, asked: false, over: None }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Availability {
    Checking { slow: bool },
    Available,
    Missing(String),
}

impl Availability {
    pub fn can_open(&self) -> bool {
        !matches!(self, Self::Missing(_))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowSnapshot {
    pub index: usize,
    pub path: String,
    pub name: String,
    pub parent: String,
    /// Last-opened date, already formatted for the interface language when supplied by a host.
    pub last_opened: Option<String>,
    pub status: Availability,
    pub open_now: bool,
}

impl RowSnapshot {
    pub fn can_open(&self) -> bool {
        self.status.can_open()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErrorSnapshot {
    pub path: String,
    pub error: String,
    pub can_retry: bool,
    pub can_pick: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChooserSnapshot {
    pub rows: Vec<RowSnapshot>,
    pub selected: Option<usize>,
    pub error: String,
    pub can_pick: bool,
    pub over: Option<u64>,
}

impl ChooserSnapshot {
    pub fn selected_row(&self) -> Option<&RowSnapshot> {
        self.selected.and_then(|index| self.rows.get(index))
    }

    pub fn selected_can_open(&self) -> bool {
        self.selected_row().is_some_and(RowSnapshot::can_open)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WindowSnapshot {
    Error(ErrorSnapshot),
    Chooser(ChooserSnapshot),
}

impl WindowSnapshot {
    pub fn dialog_id(&self) -> &'static str {
        match self {
            Self::Error(_) => ERROR_WINDOW_ID,
            Self::Chooser(_) => CHOOSER_WINDOW_ID,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Intent {
    Select(usize),
    Open(usize),
    Retry,
    Choose,
    Temporary,
    Quit,
    New,
    Forget(usize),
    Keep,
    Reopen,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChooserKey {
    Up,
    Down,
    Enter,
    Escape,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyOutcome {
    pub selected: Option<usize>,
    pub intent: Option<Intent>,
}

/// Arrow keys move the highlight, Return opens the highlighted row (host validates availability),
/// and Escape keeps an open library behind the chooser or quits when none is open.
pub fn chooser_key(count: usize, selected: Option<usize>, over: Option<u64>, key: ChooserKey) -> KeyOutcome {
    match key {
        ChooserKey::Up | ChooserKey::Down => {
            let next = if count == 0 {
                None
            } else {
                match selected {
                    Some(at) if key == ChooserKey::Up => Some(at.saturating_sub(1)),
                    Some(at) => Some((at + 1).min(count - 1)),
                    None => Some(0),
                }
            };
            KeyOutcome { selected: next, intent: None }
        }
        ChooserKey::Enter => KeyOutcome { selected: None, intent: selected.map(Intent::Open) },
        ChooserKey::Escape => KeyOutcome { selected: None, intent: Some(if over.is_some() { Intent::Keep } else { Intent::Quit }) },
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BannerSnapshot {
    pub visible: bool,
}

impl BannerSnapshot {
    pub fn new(problem_dismissed: bool) -> Self {
        Self { visible: problem_dismissed }
    }
}

/// A library that could not be opened at launch, before the workspace UI state is attached.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupProblem {
    pub path: String,
    pub error: String,
    pub can_retry: bool,
    pub existing_only: bool,
}

impl StartupProblem {
    pub fn new(path: impl Into<String>, error: impl Into<String>) -> Self {
        Self { path: path.into(), error: error.into(), can_retry: true, existing_only: false }
    }
}

/// Whether dropped photos wait for a library when an active launch problem is shown.
pub fn holds_drops(library_open: bool, problem_active: bool) -> bool {
    !library_open && problem_active
}

/// Whether a blocking library window keeps file drops behind it.
pub fn blocks_file_drops(library_open: bool, problem_active: bool, dialog_open: bool, choosing_library: bool) -> bool {
    if !problem_active {
        return false;
    }
    if library_open {
        return true;
    }
    dialog_open || choosing_library
}

/// Pure launch decision shared by every host.
pub fn launch_plan(memory: bool, flag: Option<PathBuf>, env: Option<PathBuf>, ask: bool, last: Option<&str>, default: Option<PathBuf>) -> Launch {
    if memory {
        return Launch::Open { dir: None, alt_asks: false, remembered: false };
    }
    if let Some(dir) = flag.or(env) {
        return Launch::Open { dir: Some(dir), alt_asks: false, remembered: false };
    }
    if ask {
        return Launch::Ask;
    }
    let last = last.filter(|path| !path.is_empty()).map(PathBuf::from);
    let remembered = last.as_ref().is_some_and(|library| default.as_ref() != Some(library));
    Launch::Open { dir: last.or(default), alt_asks: true, remembered }
}

pub fn unavailable_is_openable(reason: &Unavailable) -> bool {
    !reason.is_missing()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chooser_keys_and_launch_plan_are_pure() {
        let up = chooser_key(3, Some(2), None, ChooserKey::Up);
        assert_eq!(up.selected, Some(1));
        assert_eq!(chooser_key(3, Some(2), None, ChooserKey::Enter).intent, Some(Intent::Open(2)));
        assert_eq!(chooser_key(3, Some(2), Some(7), ChooserKey::Escape).intent, Some(Intent::Keep));
        assert_eq!(chooser_key(3, Some(2), None, ChooserKey::Escape).intent, Some(Intent::Quit));

        let ask = launch_plan(false, None, None, true, Some("/last"), Some(PathBuf::from("/default")));
        assert_eq!(ask, Launch::Ask);
        let last = launch_plan(false, None, None, false, Some("/last"), Some(PathBuf::from("/default")));
        assert_eq!(last, Launch::Open { dir: Some(PathBuf::from("/last")), alt_asks: true, remembered: true });

        let problem = StartupProblem { existing_only: true, ..StartupProblem::new("/gone", "missing") };
        assert!(problem.can_retry && problem.existing_only);
        assert!(holds_drops(false, true));
        assert!(!holds_drops(true, true));
        assert!(!blocks_file_drops(false, false, true, true));
        assert!(blocks_file_drops(false, true, true, false));
        assert!(blocks_file_drops(false, true, false, true));
        assert!(blocks_file_drops(true, true, false, false));
    }
}
