//! Catalog conversions and rule defaults for the Smart Album rules editor.

use std::sync::OnceLock;

use lightcraft_engine::catalog::{
    self,
    rules::{self, Issue, Kind, Problem},
};
use lightcraft_workspace_api::dialogs::rules_editor as api;
use serde_json::Value;

fn kind_to_api(kind: Kind) -> api::Kind {
    match kind {
        Kind::Text => api::Kind::Text,
        Kind::Keywords => api::Kind::Keywords,
        Kind::Number => api::Kind::Number,
        Kind::Date => api::Kind::Date,
        Kind::Album => api::Kind::Album,
        Kind::Choice(choices) => api::Kind::Choice(choices),
        Kind::Bool => api::Kind::Bool,
        Kind::Area => api::Kind::Area,
        Kind::Circle => api::Kind::Circle,
    }
}

fn issue_to_api(issue: Issue) -> api::Issue {
    match issue {
        Issue::UnknownField => api::Issue::UnknownField,
        Issue::NoSuchOperator => api::Issue::NoSuchOperator,
        Issue::NotYesNo => api::Issue::NotYesNo,
        Issue::NeedsNumber => api::Issue::NeedsNumber,
        Issue::NeedsShutterSpeed => api::Issue::NeedsShutterSpeed,
        Issue::NeedsDate => api::Issue::NeedsDate,
        Issue::DatesReversed => api::Issue::DatesReversed,
        Issue::NeedsTwoValues => api::Issue::NeedsTwoValues,
        Issue::NeedsCount => api::Issue::NeedsCount,
        Issue::UnknownUnit => api::Issue::UnknownUnit,
        Issue::NotAChoice => api::Issue::NotAChoice,
        Issue::NeedsTextOrEmpty => api::Issue::NeedsTextOrEmpty,
        Issue::NeedsTextOrNotEmpty => api::Issue::NeedsTextOrNotEmpty,
        Issue::NeedsNamesOrEmpty => api::Issue::NeedsNamesOrEmpty,
        Issue::NeedsNamesOrNotEmpty => api::Issue::NeedsNamesOrNotEmpty,
        Issue::NeedsText => api::Issue::NeedsText,
        Issue::NoRatingMatches => api::Issue::NoRatingMatches,
        Issue::ChooseAlbum => api::Issue::ChooseAlbum,
        Issue::NoSuchAlbum => api::Issue::NoSuchAlbum,
        Issue::AlbumLoop => api::Issue::AlbumLoop,
        Issue::FolderAlbum => api::Issue::FolderAlbum,
        Issue::EmptyGroup => api::Issue::EmptyGroup,
        Issue::NeedsArea => api::Issue::NeedsArea,
        Issue::AreaReversed => api::Issue::AreaReversed,
        Issue::NeedsCircle => api::Issue::NeedsCircle,
    }
}

fn issue_from_api(issue: api::Issue) -> Issue {
    match issue {
        api::Issue::UnknownField => Issue::UnknownField,
        api::Issue::NoSuchOperator => Issue::NoSuchOperator,
        api::Issue::NotYesNo => Issue::NotYesNo,
        api::Issue::NeedsNumber => Issue::NeedsNumber,
        api::Issue::NeedsShutterSpeed => Issue::NeedsShutterSpeed,
        api::Issue::NeedsDate => Issue::NeedsDate,
        api::Issue::DatesReversed => Issue::DatesReversed,
        api::Issue::NeedsTwoValues => Issue::NeedsTwoValues,
        api::Issue::NeedsCount => Issue::NeedsCount,
        api::Issue::UnknownUnit => Issue::UnknownUnit,
        api::Issue::NotAChoice => Issue::NotAChoice,
        api::Issue::NeedsTextOrEmpty => Issue::NeedsTextOrEmpty,
        api::Issue::NeedsTextOrNotEmpty => Issue::NeedsTextOrNotEmpty,
        api::Issue::NeedsNamesOrEmpty => Issue::NeedsNamesOrEmpty,
        api::Issue::NeedsNamesOrNotEmpty => Issue::NeedsNamesOrNotEmpty,
        api::Issue::NeedsText => Issue::NeedsText,
        api::Issue::NoRatingMatches => Issue::NoRatingMatches,
        api::Issue::ChooseAlbum => Issue::ChooseAlbum,
        api::Issue::NoSuchAlbum => Issue::NoSuchAlbum,
        api::Issue::AlbumLoop => Issue::AlbumLoop,
        api::Issue::FolderAlbum => Issue::FolderAlbum,
        api::Issue::EmptyGroup => Issue::EmptyGroup,
        api::Issue::NeedsArea => Issue::NeedsArea,
        api::Issue::AreaReversed => Issue::AreaReversed,
        api::Issue::NeedsCircle => Issue::NeedsCircle,
    }
}

/// The field menu metadata, built once from the catalog's source of truth.
pub fn field_catalog() -> &'static api::FieldCatalog {
    static CATALOG: OnceLock<api::FieldCatalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let fields = rules::FIELDS
            .iter()
            .map(|(id, label, kind)| api::FieldMeta { id, label, kind: kind_to_api(*kind), operators: rules::ops_for(*kind) })
            .collect();
        api::FieldCatalog { top_level: rules::TOP_LEVEL_FIELDS, groups: rules::FIELD_GROUPS, fields, text_operators: rules::ops_for(Kind::Text) }
    })
}

pub fn rule_value_from_json(value: &Value) -> api::RuleValue {
    match value {
        Value::Null => api::RuleValue::Null,
        Value::Bool(value) => api::RuleValue::Bool(*value),
        Value::Number(number) => {
            let number = if let Some(value) = number.as_i64() {
                api::RuleNumber::Int(value)
            } else if let Some(value) = number.as_u64() {
                api::RuleNumber::UInt(value)
            } else {
                api::RuleNumber::Float(number.as_f64().unwrap_or(0.0))
            };
            api::RuleValue::Number(number)
        }
        Value::String(value) => api::RuleValue::String(value.clone()),
        Value::Array(values) => api::RuleValue::Array(values.iter().map(rule_value_from_json).collect()),
        Value::Object(values) => api::RuleValue::Object(values.iter().map(|(key, value)| (key.clone(), rule_value_from_json(value))).collect()),
    }
}

pub fn rule_value_to_json(value: &api::RuleValue) -> Value {
    match value {
        api::RuleValue::Null => Value::Null,
        api::RuleValue::Bool(value) => Value::Bool(*value),
        api::RuleValue::Number(api::RuleNumber::Int(value)) => Value::Number((*value).into()),
        api::RuleValue::Number(api::RuleNumber::UInt(value)) => Value::Number((*value).into()),
        api::RuleValue::Number(api::RuleNumber::Float(value)) => serde_json::Number::from_f64(*value).map_or(Value::Null, Value::Number),
        api::RuleValue::String(value) => Value::String(value.clone()),
        api::RuleValue::Array(values) => Value::Array(values.iter().map(rule_value_to_json).collect()),
        api::RuleValue::Object(values) => Value::Object(values.iter().map(|(key, value)| (key.clone(), rule_value_to_json(value))).collect()),
    }
}

fn match_to_api(mode: catalog::Match) -> api::Match {
    match mode {
        catalog::Match::All => api::Match::All,
        catalog::Match::Any => api::Match::Any,
        catalog::Match::None => api::Match::None,
    }
}

fn match_from_api(mode: api::Match) -> catalog::Match {
    match mode {
        api::Match::All => catalog::Match::All,
        api::Match::Any => catalog::Match::Any,
        api::Match::None => catalog::Match::None,
    }
}

pub fn rule_set_to_api(rules: &catalog::RuleSet) -> api::RuleSet {
    api::RuleSet { mode: match_to_api(rules.mode), rules: rules.rules.iter().map(rule_to_api).collect() }
}

pub fn rule_set_from_api(rules: &api::RuleSet) -> catalog::RuleSet {
    catalog::RuleSet { mode: match_from_api(rules.mode), rules: rules.rules.iter().map(rule_from_api).collect() }
}

pub fn rule_to_api(rule: &catalog::Rule) -> api::Rule {
    match rule {
        catalog::Rule::Group { group } => api::Rule::Group { group: rule_set_to_api(group) },
        catalog::Rule::Field { field, op, value } => api::Rule::Field { field: field.clone(), op: op.clone(), value: rule_value_from_json(value) },
    }
}

pub fn rule_from_api(rule: &api::Rule) -> catalog::Rule {
    match rule {
        api::Rule::Group { group } => catalog::Rule::Group { group: rule_set_from_api(group) },
        api::Rule::Field { field, op, value } => catalog::Rule::Field { field: field.clone(), op: op.clone(), value: rule_value_to_json(value) },
    }
}

pub fn problems_to_api(problems: &[Problem]) -> Vec<api::Problem> {
    problems
        .iter()
        .map(|problem| api::Problem {
            path: problem.path.clone(),
            field: problem.field.clone(),
            issue: issue_to_api(problem.issue),
            message: problem.message.clone(),
        })
        .collect()
}

pub fn problem_to_catalog(problem: &api::Problem) -> Problem {
    Problem { path: problem.path.clone(), field: problem.field.clone(), issue: issue_from_api(problem.issue), message: problem.message.clone() }
}

/// A sensible starting value for `field` / `op`.
pub fn default_value(field: &str, op: &str) -> api::RuleValue {
    let now = rules::now();
    let year = now.get(..4).unwrap_or("2026");
    api::default_value(field, op, rules::field_kind(field).map(kind_to_api), year)
}

/// A new rule (Rating ≥ 3).
pub fn new_rule() -> api::Rule {
    api::new_rule()
}
