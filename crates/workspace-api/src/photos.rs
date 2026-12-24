use crate::PhotoRef;

/// Identifies the ordered query a viewport was measured against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Order {
    pub library: u64,
    pub generation: u64,
    pub len: usize,
    pub active: Option<PhotoRef>,
    pub position: Option<usize>,
    pub selected: usize,
    pub filtered: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Flag {
    #[default]
    None,
    Pick,
    Reject,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Label {
    Red,
    Yellow,
    Green,
    Blue,
    Purple,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Marks {
    pub rating: u8,
    pub flag: Flag,
    pub label: Option<Label>,
    pub mixed: bool,
    pub mixed_flags: bool,
}

/// One borrowed row. No source paths, editable parameters or image buffers.
#[derive(Clone, Copy, Debug)]
pub struct Photo<'a> {
    pub key: PhotoRef,
    pub name: &'a str,
    pub format: &'a str,
    pub copy: Option<&'a str>,
    pub selected: bool,
    pub active: bool,
    pub marks: Marks,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionMode {
    Replace,
    Toggle,
    Range,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Rating(u8),
    Flag(Flag),
    Label(Option<Label>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Select(PhotoRef, SelectionMode),
    All,
    None,
    Mark { active: PhotoRef, batch: bool, value: Mark },
    Step { forward: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Reference,
    Candidate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewAction {
    PreviousStack,
    NextStack,
    FinishStack,
    Scope,
    Link,
    Fit,
    ActualSize,
    Activate(PhotoRef),
    Swap,
    Promote,
}

/// Identity of the collection for scroll restoration. No folder path is exposed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    All,
    Recent,
    Album(u64),
    Deleted,
    Picks,
    Folder,
    Missing,
    LibraryFolder,
}
