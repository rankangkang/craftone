//! Host adapter for the Smart Album rules editor. The rule tree, edit intents, controls and
//! reordering live in the standalone workspace crates.

#[cfg(test)]
use lightcraft_catalog::Match;
#[cfg(test)]
use lightcraft_catalog::rules::Kind;
use lightcraft_catalog::rules::Problem;
use lightcraft_catalog::{Rule, RuleSet};
use lightcraft_workspace_runtime::dialogs::rules_editor as runtime;
use lightcraft_workspace_ui::dialogs::rules_editor as view;
use serde_json::Value;
#[cfg(test)]
use serde_json::json;

use crate::album_picker::AlbumEntry;
use crate::date_picker::{DatePicker, PickedDate};

mod controls;
pub mod rules_move;
pub mod rules_reorder;

use rules_reorder as reorder;

/// A sensible starting value for `field` / `op`.
pub fn default_value(field: &str, op: &str) -> Value {
    runtime::rule_value_to_json(&runtime::default_value(field, op))
}

/// A new rule (Rating ≥ 3).
pub fn new_rule() -> Rule {
    runtime::rule_from_api(&runtime::new_rule())
}

/// What the editor shows besides the rules: validation problems, today's date and album choices.
pub struct Env {
    pub problems: Vec<Problem>,
    pub today: String,
    pub albums: Vec<AlbumEntry>,
}

impl Default for Env {
    fn default() -> Self {
        Env { problems: Vec::new(), today: lightcraft_catalog::rules::now(), albums: Vec::new() }
    }
}

fn date_picker(ui: &mut egui::Ui, salt: &str, value: &mut Option<String>, min: Option<&str>, max: Option<&str>, today: &str) {
    let mut date = value.as_deref().and_then(PickedDate::parse);
    let min = min.and_then(PickedDate::parse);
    let max = max.and_then(PickedDate::parse);
    let today = PickedDate::parse(today);
    if DatePicker::new(salt, &mut date).min(min).max(max).today(today).show(ui).changed()
        && let Some(date) = date
    {
        *value = Some(date.iso());
    }
}

/// Edit the Smart Rules draft and carry focus to the moved row's next real pass.
pub(crate) fn edit(ui: &mut egui::Ui, rules: &mut RuleSet, env: &Env, refocus: &mut reorder::Refocus) {
    let before = runtime::rule_set_to_api(rules);
    let mut draft = before.clone();
    let problems = runtime::problems_to_api(&env.problems);
    let text = super::text::HostText;
    let catalog = runtime::field_catalog();
    let view_env = view::Env { problems: &problems, today: &env.today, albums: &env.albums, catalog, text: &text, date_picker: Some(date_picker) };
    view::edit(ui, &mut draft, &view_env, refocus);
    if !controls::measuring(ui) && draft != before {
        *rules = runtime::rule_set_from_api(&draft);
    }
}

#[cfg(test)]
mod rules_port155_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use lightcraft_catalog::rules::{FIELDS, ops_for};
    use lightcraft_catalog::{Catalog, Photo, PhotoId, Source};

    /// Every field × operator starts with a known operator and a value of the right shape.
    #[test]
    fn default_values_make_valid_rules() {
        let cat = Catalog::new();
        let p = Photo::new(PhotoId(1), Source::Demo { scene: 0 }, "a.jpg", "JPEG", 10, 10, "2026-10-01T00:00:00");
        for (field, _, kind) in FIELDS {
            for (op, _) in ops_for(*kind) {
                let rs = RuleSet {
                    mode: Match::All,
                    rules: vec![Rule::Field { field: field.to_string(), op: op.to_string(), value: default_value(field, op) }],
                };
                let problems = rs.check(&cat);
                let waits = matches!(kind, Kind::Text | Kind::Keywords) || *field == "album";
                assert!(problems.is_empty() || waits && !matches!(*op, "isEmpty" | "isNotEmpty"), "{field} {op}: {problems:?}");
                let _ = rs.matches(&p, &cat);
                let v = default_value(field, op);
                let one = |v: &Value| match kind {
                    Kind::Choice(c) => v.as_str().is_some_and(|s| c.iter().any(|c| c.0 == s)),
                    Kind::Number if *field == "shutterSpeed" => v.as_str().and_then(lightcraft_catalog::parse_shutter_seconds).is_some(),
                    Kind::Number => v.is_number(),
                    Kind::Bool => v.is_boolean(),
                    Kind::Area => lightcraft_catalog::rules::GpsArea::parse(v).is_ok(),
                    Kind::Circle => lightcraft_catalog::rules::GpsCircle::parse(v).is_ok(),
                    Kind::Album => v.is_null(),
                    Kind::Text | Kind::Keywords | Kind::Date => v.is_string(),
                };
                match *op {
                    "isEmpty" | "isNotEmpty" => assert!(v.is_null(), "{field} {op}: {v}"),
                    "between" => assert!(v.as_array().is_some_and(|a| a.len() == 2 && a.iter().all(one)), "{field} {op}: {v}"),
                    "inLast" | "notInLast" => assert!(v["n"].is_number(), "{field} {op}: {v}"),
                    _ => assert!(one(&v), "{field} {op}: {v}"),
                }
            }
        }
        lightcraft_catalog::rules::set_now(Some("2026-10-09T12:00:00".into()));
        assert_eq!(default_value("captureDate", "is"), json!("2026"));
        assert_eq!(default_value("captureDate", "between"), json!(["2026-01", "2026-12"]));
        lightcraft_catalog::rules::set_now(None);
        assert_eq!(default_value("shutterSpeed", "gte"), json!("1/250"));
        assert_eq!(default_value("shutterSpeed", "between"), json!(["1/1000", "1/125"]));
    }
}
