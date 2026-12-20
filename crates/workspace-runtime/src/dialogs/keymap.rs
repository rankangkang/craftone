//! Keyboard-shortcut row snapshots and command payloads.

use std::collections::BTreeMap;

use lightcraft_workspace_api::dialogs::keymap::{Bindable, BindingRow, FIXED_KEY_DEFS, FixedKeyRow};
use serde_json::{Value, json};

/// Build editable rows from the host's command registry and saved keymap. The host supplies the
/// effective-binding resolver because conflict rules depend on the live parsed key chords.
pub fn rows(
    bindable: &[Bindable],
    keymap: &BTreeMap<String, String>,
    recording: Option<&str>,
    binding: impl Fn(&str, Option<&str>) -> Option<String>,
) -> Vec<BindingRow> {
    bindable
        .iter()
        .map(|command| {
            let shortcut = binding(command.id, command.default);
            BindingRow {
                id: command.id.to_owned(),
                label: command.label,
                default: command.default,
                changed: keymap.contains_key(command.id) || (shortcut.is_none() && command.default.is_some()),
                recording: recording == Some(command.id),
                shortcut,
            }
        })
        .collect()
}

/// Build the fixed non-command key rows: alias labels from the host, then ratings, labels and
/// grid navigation from the API. `is_taken` reports whether a saved binding already uses the key.
pub fn fixed_rows(aliases: &[(&'static str, &'static str)], is_taken: impl Fn(&str) -> bool) -> Vec<FixedKeyRow> {
    aliases
        .iter()
        .copied()
        .chain(FIXED_KEY_DEFS.iter().copied())
        .map(|(shortcut, label)| FixedKeyRow { shortcut: shortcut.to_owned(), label, struck: is_taken(shortcut) })
        .collect()
}

pub fn set_shortcut_params(id: &str, shortcut: Option<&str>) -> Value {
    json!({"id": id, "shortcut": shortcut})
}

pub fn reset_shortcut_params(id: &str) -> Value {
    json!({"id": id, "reset": true})
}

pub fn reset_all_params() -> Value {
    json!({})
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShortcutResponse {
    pub id: String,
    pub shortcut: Option<String>,
    pub removed_from: Vec<String>,
}

pub fn parse_set_response(value: &Value) -> ShortcutResponse {
    ShortcutResponse {
        id: value["id"].as_str().unwrap_or("").to_owned(),
        shortcut: value["shortcut"].as_str().map(str::to_owned),
        removed_from: value["removedFrom"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect(),
    }
}
