//! Information needed by browser storage. No catalog objects escape.
pub struct BackupRequest<'a> {
    pub unsaved: Option<(usize, &'a str)>,
    pub photos: usize,
    pub originals: Box<dyn Iterator<Item = (&'a str, &'a str)> + 'a>,
}
/// Hosts may include a count when they can report it at handoff.
pub struct BackupStarted {
    pub photos: Option<usize>,
}

use std::path::PathBuf;
/// What the desktop app opens at launch (issue #1290).
#[derive(Clone, Debug, PartialEq)]
pub enum Launch {
    /// Open this library folder (`None`: there is nowhere to keep one; the problem window says
    /// so). `alt_asks`: holding Alt/Option as the window appears offers the recent libraries.
    /// `remembered`: `dir` is the library last opened (Settings), not the default location, so a
    /// missing one is reported instead of created anew (issue #3239).
    Open { dir: Option<PathBuf>, alt_asks: bool, remembered: bool },
    /// Open nothing yet: the window lists the recent libraries ([`LibraryProblem::choose`]).
    Ask,
}

/// Why a recent library can't be opened, found on a worker and put into words on the UI thread
/// (the interface language is per thread).
#[derive(Clone, Debug, PartialEq)]
pub enum Unavailable {
    /// Nothing at that path (moved, renamed, or on a disconnected drive).
    NotFound,
    /// A file, not a folder.
    NotAFolder,
    /// The folder can't be listed (the system's reason).
    Unreadable(String),
    /// The folder holds no LightCraft library any more.
    NoLibrary,
    /// The library's catalog file can't be opened (the system's reason).
    CatalogUnreadable(String),
    /// The check itself failed (its worker stopped, or couldn't start).
    CheckFailed(String),
    /// Looking at the path failed without saying it is gone (a parent folder it may not read, a
    /// share that timed out; the system's reason).
    LookupFailed(String),
}

impl Unavailable {
    /// The folder isn't a library that is there to open (gone, a file, or not a library any more):
    /// what greys out File ▸ Open Recent Library and makes `app.recentLibraries` say `exists: false`.
    /// A folder that can't be listed, an unreadable catalog or a check that failed doesn't say the
    /// library is gone (the launch window still shows why, and offers Open only for one it checked).
    pub fn is_missing(&self) -> bool {
        // a folder that refuses to list is there (permissions, macOS privacy): opening it says why
        matches!(self, Unavailable::NotFound | Unavailable::NotAFolder | Unavailable::NoLibrary)
    }
}
#[derive(Debug, PartialEq, Eq)]
pub enum Close {
    Ready,
    Tasks(Vec<String>),
    Unsaved { count: usize, error: String },
}

pub struct Space {
    pub available: u64,
    pub total: u64,
    pub cache: u64,
}
/// What a library warning is about, so the UI can give it the right heading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    Upgraded,
    Unlocked,
    Settings,
    MapSource,
    Sidecars,
}
/// A library warning at the workspace boundary: its category and text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub kind: NoticeKind,
    pub text: String,
}
pub struct Notices {
    pub library: u64,
    pub warnings: Vec<Notice>,
    pub disk: Option<Space>,
    pub poll: Option<std::time::Duration>,
    pub gpu: Option<Option<String>>,
}
