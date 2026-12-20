//! Edit Keyword Set draft, pure validation and submit/cancel intents.

/// The nine keywords of a keyword set.
pub const SLOT_COUNT: usize = 9;

/// Built-in set name, reserved for the recent-keywords list.
pub const RECENT_KEYWORDS: &str = "Recent Keywords";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Draft {
    pub name: String,
    pub slots: Vec<String>,
    pub as_new: bool,
}

impl Draft {
    pub fn new(name: impl Into<String>, slots: &[String], as_new: bool) -> Self {
        Self { name: name.into(), slots: slots.to_vec(), as_new }
    }

    /// A copy with exactly [`SLOT_COUNT`] slots: missing ones are empty and extras are dropped.
    pub fn normalized(&self) -> Draft {
        let mut slots = self.slots.clone();
        slots.resize(SLOT_COUNT, String::new());
        slots.truncate(SLOT_COUNT);
        Draft { name: self.name.clone(), slots, as_new: self.as_new }
    }

    pub fn normalize(&mut self) {
        self.slots.resize(SLOT_COUNT, String::new());
        self.slots.truncate(SLOT_COUNT);
    }

    pub fn trimmed_name(&self) -> &str {
        self.name.trim()
    }

    pub fn is_replacing(replaces: Option<&str>) -> bool {
        replaces.is_some()
    }
}

/// The same name, whatever the case of any of its letters (matching catalog keyword identity).
pub fn same_name(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim(), b.trim());
    a == b || a.to_lowercase() == b.to_lowercase()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameError {
    Empty,
    BuiltIn,
    Duplicate(String),
}

impl NameError {
    /// Translation keys used by the host's toast/error path.
    pub fn key(&self) -> &'static str {
        match self {
            NameError::Empty => "A keyword set needs a name",
            NameError::BuiltIn => "Recent Keywords is built in: choose another name",
            NameError::Duplicate(_) => "There is a keyword set “{name}” already",
        }
    }

    pub fn name(&self) -> Option<&str> {
        match self {
            NameError::Duplicate(name) => Some(name),
            _ => None,
        }
    }
}

/// A validated save request: the runtime turns it into `keyword.saveSet` parameters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavePlan {
    pub name: String,
    pub slots: Vec<String>,
    /// `Some(old)`: rename/edit the existing set. `None`: save a new set.
    pub replace: Option<String>,
    pub as_new: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intent {
    Submit,
    Cancel,
}

/// Validate the draft against the existing named sets. A set that was deleted while its dialog was
/// open is saved anew rather than refused; "Save as a new set" leaves the edited set untouched.
pub fn validate(draft: &Draft, existing: &[String], replaces: Option<&str>) -> Result<SavePlan, NameError> {
    let name = draft.name.trim();
    if name.is_empty() {
        return Err(NameError::Empty);
    }
    if same_name(name, RECENT_KEYWORDS) {
        return Err(NameError::BuiltIn);
    }
    let replaced = if draft.as_new { None } else { replaces.filter(|old| existing.iter().any(|set| same_name(set, old))) };
    if existing.iter().any(|set| same_name(set, name) && !replaced.is_some_and(|old| same_name(set, old))) {
        return Err(NameError::Duplicate(name.to_owned()));
    }
    let slots = draft.normalized().slots;
    Ok(SavePlan { name: name.to_owned(), slots, replace: replaced.map(str::to_owned), as_new: draft.as_new })
}
