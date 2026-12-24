//! Keyboard-shortcut editor rows, filtering, platform display formatting, recording state and intents.

/// A command that can have a shortcut, supplied by the host command registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bindable {
    pub id: &'static str,
    pub label: &'static str,
    pub default: Option<&'static str>,
}

/// One editable command row in the editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindingRow {
    pub id: String,
    pub label: &'static str,
    pub default: Option<&'static str>,
    /// The effective shortcut: the user's choice, else the declared default when not yielded.
    pub shortcut: Option<String>,
    /// A saved binding exists, or the declared default yields to another command's key.
    pub changed: bool,
    pub recording: bool,
}

impl BindingRow {
    pub fn hover_extra(&self) -> Option<&'static str> {
        match self.id.as_str() {
            "panel.presets" => Some("In Photo Grid and Square Grid: Flag as Pick and advance"),
            "view.softProof" => Some("In Photo Grid and Square Grid: expand or collapse the stack"),
            _ => None,
        }
    }
}

/// A fixed key (not a command's own shortcut): listed, not editable. A key the user gave to a
/// command shows struck through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedKeyRow {
    pub shortcut: String,
    pub label: &'static str,
    pub struck: bool,
}

/// `Cmd+Shift+Z` as menus show it (`⇧⌘Z` on macOS, `Ctrl+Shift+Z` elsewhere).
pub fn menu_text(sc: &str, mac: bool) -> String {
    if mac {
        let (mut ctrl, mut alt, mut shift, mut cmd) = (false, false, false, false);
        let mut key = "";
        for part in sc.split('+') {
            match part {
                "Ctrl" => ctrl = true,
                "Alt" => alt = true,
                "Shift" => shift = true,
                "Cmd" => cmd = true,
                k => key = k,
            }
        }
        let mods: String = [(ctrl, '⌃'), (alt, '⌥'), (shift, '⇧'), (cmd, '⌘')].into_iter().filter_map(|(on, glyph)| on.then_some(glyph)).collect();
        let key = match key {
            "Delete" => "⌫",
            "Escape" => "⎋",
            "Left" => "←",
            "Right" => "→",
            "Up" => "↑",
            "Down" => "↓",
            k => k,
        };
        format!("{mods}{key}")
    } else {
        sc.replace("Cmd", "Ctrl")
    }
}

/// Filter and sort the command rows for the search box and "Show commands without a shortcut".
pub fn visible_rows(rows: &[BindingRow], search: &str, show_all: bool, mac: bool, label: impl Fn(&str) -> String) -> Vec<BindingRow> {
    let needle = search.trim().to_lowercase();
    let mut shown: Vec<BindingRow> = rows
        .iter()
        .filter(|row| show_all || row.shortcut.is_some() || row.recording)
        .filter(|row| {
            needle.is_empty()
                || label(row.label).to_lowercase().contains(&needle)
                || row.id.to_lowercase().contains(&needle)
                || row
                    .shortcut
                    .as_deref()
                    .is_some_and(|sc| sc.to_lowercase().contains(&needle) || menu_text(sc, mac).to_lowercase().contains(&needle))
        })
        .cloned()
        .collect();
    shown.sort_by_cached_key(|row| label(row.label).to_lowercase());
    shown
}

/// Filter the fixed non-command keys by the same search needle.
pub fn visible_fixed(rows: &[FixedKeyRow], search: &str, mac: bool, label: impl Fn(&str) -> String) -> Vec<FixedKeyRow> {
    let needle = search.trim().to_lowercase();
    rows.iter()
        .filter(|row| {
            needle.is_empty() || label(row.label).to_lowercase().contains(&needle) || menu_text(&row.shortcut, mac).to_lowercase().contains(&needle)
        })
        .cloned()
        .collect()
}

/// Fixed keys that belong to no single command: ratings, labels, and grid navigation.
pub const FIXED_KEY_DEFS: &[(&str, &str)] = &[
    ("0", "Clear rating"),
    ("1", "Rate ★"),
    ("2", "Rate ★★"),
    ("3", "Rate ★★★"),
    ("4", "Rate ★★★★"),
    ("5", "Rate ★★★★★"),
    ("Shift+0", "Clear rating and advance"),
    ("Shift+1", "Rate ★ and advance"),
    ("Shift+2", "Rate ★★ and advance"),
    ("Shift+3", "Rate ★★★ and advance"),
    ("Shift+4", "Rate ★★★★ and advance"),
    ("Shift+5", "Rate ★★★★★ and advance"),
    ("6", "Red label"),
    ("7", "Yellow label"),
    ("8", "Green label"),
    ("9", "Blue label"),
    ("Home", "Grid: first photo of the view"),
    ("End", "Grid: last photo of the view"),
    ("Page Up", "Grid: scroll up one page"),
    ("Page Down", "Grid: scroll down one page"),
    ("Shift+Left", "Grid: add the previous photo to the selection"),
    ("Shift+Right", "Grid: add the next photo to the selection"),
];

/// Recording state of the shortcut editor.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Recording {
    #[default]
    Idle,
    Waiting(String),
}

impl Recording {
    pub fn from_id(id: Option<&str>) -> Self {
        id.map_or(Recording::Idle, |id| Recording::Waiting(id.to_owned()))
    }

    pub fn id(&self) -> Option<&str> {
        match self {
            Recording::Idle => None,
            Recording::Waiting(id) => Some(id),
        }
    }

    pub fn is_recording(&self, id: &str) -> bool {
        self.id() == Some(id)
    }

    /// The row button toggles recording for its command.
    pub fn toggle(&self, id: &str) -> (Recording, Option<Intent>) {
        if self.is_recording(id) {
            (Recording::Idle, Some(Intent::StopRecording))
        } else {
            (Recording::Waiting(id.to_owned()), Some(Intent::StartRecording(id.to_owned())))
        }
    }
}

/// What the host saw while a row was waiting for its chord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Capture {
    NotCaptured,
    Cancel,
    Rejected,
    Assign(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureDecision {
    pub recording: Recording,
    pub intent: Option<Intent>,
    pub rejected: bool,
}

/// Turn a captured key or cancellation into the next recording state and assignment intent.
pub fn decide_capture(recording: &Recording, capture: Capture) -> CaptureDecision {
    let Some(id) = recording.id().map(str::to_owned) else {
        return CaptureDecision { recording: Recording::Idle, intent: None, rejected: false };
    };
    match capture {
        Capture::NotCaptured => CaptureDecision { recording: recording.clone(), intent: None, rejected: false },
        Capture::Cancel => CaptureDecision { recording: Recording::Idle, intent: None, rejected: false },
        Capture::Rejected => CaptureDecision { recording: Recording::Idle, intent: None, rejected: true },
        Capture::Assign(shortcut) => CaptureDecision { recording: Recording::Idle, intent: Some(Intent::Assign { id, shortcut }), rejected: false },
    }
}

/// Actions returned by the shortcut editor to its host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Intent {
    StartRecording(String),
    StopRecording,
    Assign { id: String, shortcut: String },
    Clear(String),
    Reset(String),
    ResetAll,
}
