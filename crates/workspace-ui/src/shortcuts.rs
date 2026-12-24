//! Reusable shortcut parsing, canonical spelling and keymap conflict resolution.
//!
//! Command registries, reserved menu keys and contextual key-sharing rules are explicit inputs.

use std::collections::{BTreeMap, HashMap};

use egui::{Key, Modifiers};

/// The user's changes to the keymap: command id → shortcut (`""` = no shortcut).
pub type Keymap = BTreeMap<String, String>;

/// A command that can have a shortcut.
#[derive(Clone, Copy, Debug)]
pub struct Bindable {
    pub id: &'static str,
    pub label: &'static str,
    pub default: Option<&'static str>,
}

/// Host policy for assigning and resolving shortcuts.
#[derive(Clone)]
pub struct Policy<'a> {
    commands: &'a [Bindable],
    contextual: &'a [(&'a str, &'a str)],
    reserved: &'a [&'a str],
    by_id: HashMap<&'static str, &'a Bindable>,
}

impl<'a> Policy<'a> {
    pub fn new(commands: &'a [Bindable], contextual: &'a [(&'a str, &'a str)], reserved: &'a [&'a str]) -> Self {
        Self { commands, contextual, reserved, by_id: commands.iter().map(|command| (command.id, command)).collect() }
    }

    /// Index the immutable registry once; saved bindings remain live on every lookup.
    pub fn find(&self, id: &str) -> Option<&'a Bindable> {
        self.by_id.get(id).copied()
    }
}

fn shares_context(policy: &Policy<'_>, a: &str, b: &str) -> bool {
    policy.contextual.iter().any(|(x, y)| (*x == a && *y == b) || (*x == b && *y == a))
}

/// The shortcut `id` has now: the user's choice (`""` = none), else the declared one. An entry
/// that doesn't parse is ignored. The declared shortcut yields to a saved entry that gives its key
/// to another known command other than its contextual partner.
pub fn binding<'a>(keymap: &'a Keymap, id: &str, default: Option<&'a str>, policy: &Policy<'_>) -> Option<&'a str> {
    match keymap.get(id) {
        Some(sc) if sc.is_empty() => None,
        Some(sc) if parse(sc).is_some() => Some(sc.as_str()),
        _ => default.filter(|sc| !assigned_elsewhere(keymap, id, sc, policy)),
    }
}

fn assigned_elsewhere(keymap: &Keymap, id: &str, sc: &str, policy: &Policy<'_>) -> bool {
    let Some(key) = parse(sc) else { return false };
    saved_keys(keymap, policy).any(|(other, k)| other != id && k == key && !shares_context(policy, id, other))
}

/// The keys the keymap gives to known commands. Entries for unknown commands and entries that
/// don't parse are ignored.
pub fn saved_keys<'a>(keymap: &'a Keymap, policy: &'a Policy<'_>) -> impl Iterator<Item = (&'a str, (Modifiers, Key))> + 'a {
    keymap.iter().filter(move |(id, _)| policy.find(id).is_some()).filter_map(|(id, sc)| Some((id.as_str(), parse(sc)?)))
}

/// The effective shortcut of command `id` (`None` for unknown commands).
pub fn shortcut_of<'a>(keymap: &'a Keymap, id: &str, policy: &Policy<'_>) -> Option<&'a str> {
    policy.find(id).and_then(|command| binding(keymap, id, command.default, policy))
}

/// Commands other than `id` whose shortcut is the key `sc` (contextual partners excepted).
pub fn conflicts(keymap: &Keymap, id: &str, sc: &str, policy: &Policy<'_>) -> Vec<&'static str> {
    let Some(key) = parse(sc) else { return vec![] };
    policy
        .commands
        .iter()
        .filter(|command| command.id != id && !shares_context(policy, id, command.id))
        .filter(|command| binding(keymap, command.id, command.default, policy).and_then(parse) == Some(key))
        .map(|command| command.id)
        .collect()
}

/// Give `id` the shortcut `sc` (`None` = no shortcut), taking it away from commands that had the
/// same key. Returns the commands that lost it.
pub fn assign(keymap: &mut Keymap, id: &str, sc: Option<&str>, policy: &Policy<'_>) -> Result<Vec<&'static str>, String> {
    let command = policy.find(id).ok_or_else(|| format!("unknown command: {id}"))?;
    let sc = match sc.map(str::trim).filter(|s| !s.is_empty()) {
        None => None,
        Some(s) => {
            let key = parse(s).ok_or_else(|| format!("not a shortcut: {s}"))?;
            let canonical = format(key.0, key.1).unwrap_or_else(|| s.to_string());
            if policy.reserved.iter().any(|reserved| parse(reserved) == Some(key)) {
                return Err(format!("{canonical} is reserved for the app menu"));
            }
            Some(canonical)
        }
    };
    let lost = sc.as_deref().map(|s| conflicts(keymap, id, s, policy)).unwrap_or_default();
    for other in &lost {
        set(keymap, other, None, policy);
    }
    set(keymap, command.id, sc.as_deref(), policy);
    Ok(lost)
}

fn set(keymap: &mut Keymap, id: &str, sc: Option<&str>, policy: &Policy<'_>) {
    let default = policy.find(id).and_then(|command| command.default);
    let same = match (sc, default) {
        (None, None) => true,
        (Some(a), Some(b)) => parse(a) == parse(b),
        _ => false,
    };
    if same {
        keymap.remove(id);
    } else {
        keymap.insert(id.to_string(), sc.unwrap_or_default().to_string());
    }
}

/// Restore the declared shortcut of `id`, taking it away from a command the user gave it to.
pub fn reset(keymap: &mut Keymap, id: &str, policy: &Policy<'_>) -> Result<Vec<&'static str>, String> {
    let command = policy.find(id).ok_or_else(|| format!("unknown command: {id}"))?;
    assign(keymap, id, command.default, policy)
}

/// ⌘ / ⇧ / ⌥ / ⌃ themselves: they modify a shortcut's key, they can't be it.
pub fn is_modifier(k: Key) -> bool {
    matches!(
        k,
        Key::ShiftLeft | Key::ShiftRight | Key::ControlLeft | Key::ControlRight | Key::AltLeft | Key::AltRight | Key::SuperLeft | Key::SuperRight
    )
}

/// The shortcut text for a key press (`Cmd+Shift+K`), or `None` for keys a shortcut can't name.
pub fn format(m: Modifiers, k: Key) -> Option<String> {
    if is_modifier(k) {
        return None;
    }
    let key = match k {
        Key::Backspace | Key::Delete => "Delete",
        Key::Slash => "/",
        Key::Backslash => "\\",
        Key::Equals => "=",
        Key::Minus => "-",
        Key::OpenBracket => "[",
        Key::CloseBracket => "]",
        Key::Quote => "'",
        Key::Comma => ",",
        Key::Period => ".",
        Key::Backtick => "`",
        k => k.name(),
    };
    let mut s = String::new();
    if m.command || m.mac_cmd {
        s.push_str("Cmd+");
    }
    if m.ctrl && (m.mac_cmd || !m.command) {
        s.push_str("Ctrl+");
    }
    if m.alt {
        s.push_str("Alt+");
    }
    if m.shift {
        s.push_str("Shift+");
    }
    s.push_str(key);
    let back = parse(&s)?;
    let want = if k == Key::Delete { Key::Backspace } else { k };
    (back.1 == want).then_some(s)
}

/// Parse a canonical shortcut string such as `Cmd+Shift+K`.
pub fn parse(s: &str) -> Option<(Modifiers, Key)> {
    let mut m = Modifiers::NONE;
    let mut key = None;
    for part in s.split('+') {
        match part {
            "Cmd" => m.command = true,
            "Shift" => m.shift = true,
            "Alt" => m.alt = true,
            "Ctrl" => m.ctrl = true,
            "Delete" => key = Some(Key::Backspace),
            k => {
                key = Some(
                    Key::from_name(k)
                        .or(match k {
                            "Page Up" => Some(Key::PageUp),
                            "Page Down" => Some(Key::PageDown),
                            "Right" => Some(Key::ArrowRight),
                            "Left" => Some(Key::ArrowLeft),
                            "Up" => Some(Key::ArrowUp),
                            "Down" => Some(Key::ArrowDown),
                            "\\" => Some(Key::Backslash),
                            "/" => Some(Key::Slash),
                            "=" => Some(Key::Equals),
                            "-" => Some(Key::Minus),
                            "[" => Some(Key::OpenBracket),
                            "]" => Some(Key::CloseBracket),
                            "'" => Some(Key::Quote),
                            "," => Some(Key::Comma),
                            "." => Some(Key::Period),
                            _ => None,
                        })
                        .filter(|k| !is_modifier(*k))?,
                )
            }
        }
    }
    key.map(|k| (m, k))
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMANDS: &[Bindable] = &[
        Bindable { id: "view.detail", label: "Detail", default: Some("D") },
        Bindable { id: "view.survey", label: "Survey", default: Some("N") },
        Bindable { id: "photo.reject", label: "Reject", default: Some("X") },
        Bindable { id: "crop.rotateAspect", label: "Rotate Aspect", default: Some("X") },
    ];
    const CONTEXTUAL: &[(&str, &str)] = &[("photo.reject", "crop.rotateAspect")];
    const RESERVED: &[&str] = &["Cmd+Q"];

    fn policy() -> Policy<'static> {
        Policy::new(COMMANDS, CONTEXTUAL, RESERVED)
    }

    #[test]
    fn formatting_round_trips_only_canonical_names() {
        let chord = format(Modifiers::COMMAND | Modifiers::SHIFT, Key::K).expect("a shortcut");
        assert_eq!(chord, "Cmd+Shift+K");
        assert_eq!(parse(&chord), Some((Modifiers::COMMAND | Modifiers::SHIFT, Key::K)));
        assert_eq!(parse("cmd+shift+k"), None);
        assert_eq!(format(Modifiers::COMMAND, Key::ShiftLeft), None);
        assert_eq!(parse("Delete"), Some((Modifiers::NONE, Key::Backspace)));
    }

    #[test]
    fn assigning_moves_a_key_and_respects_contextual_and_reserved_policy() {
        let policy = policy();
        let mut keymap = Keymap::new();
        assert_eq!(assign(&mut keymap, "view.survey", Some("D"), &policy), Ok(vec!["view.detail"]));
        assert_eq!(shortcut_of(&keymap, "view.detail", &policy), None);
        assert_eq!(shortcut_of(&keymap, "view.survey", &policy), Some("D"));
        assert_eq!(conflicts(&keymap, "view.survey", "N", &policy), Vec::<&str>::new());
        assert_eq!(assign(&mut keymap, "view.survey", Some("cmd+d"), &policy), Err("not a shortcut: cmd+d".into()));
        assert!(assign(&mut keymap, "view.survey", Some("Cmd+Q"), &policy).is_err());
        assert!(conflicts(&Keymap::new(), "photo.reject", "X", &policy).is_empty());
        assert_eq!(reset(&mut keymap, "view.survey", &policy), Ok(vec![]));
        assert_eq!(reset(&mut keymap, "view.detail", &policy), Ok(vec![]));
        assert_eq!(shortcut_of(&keymap, "view.detail", &policy), Some("D"));
        assert_eq!(shortcut_of(&keymap, "view.survey", &policy), Some("N"));
    }

    #[test]
    fn unknown_and_invalid_saved_bindings_leave_declared_keys_available() {
        let policy = policy();
        let mut keymap = Keymap::from([("retired.command".into(), "D".into()), ("view.survey".into(), "Hyper+D".into())]);
        assert_eq!(shortcut_of(&keymap, "view.detail", &policy), Some("D"));
        assert_eq!(shortcut_of(&keymap, "view.survey", &policy), Some("N"));
        assert!(saved_keys(&keymap, &policy).next().is_none());
        keymap.insert("view.survey".into(), "D".into());
        assert_eq!(shortcut_of(&keymap, "view.detail", &policy), None);
        assert_eq!(shortcut_of(&keymap, "view.survey", &policy), Some("D"));
    }
}
