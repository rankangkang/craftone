//! Pure rule-tree, field catalog, validation, and edit-intent models for the Smart Album rules editor.

use std::collections::BTreeMap;

pub mod rules_move;

/// GPS Radius bounds in metres.
pub const MIN_RADIUS_M: f64 = 1.0;
pub const MAX_RADIUS_M: f64 = 1_000_000.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Match {
    #[default]
    All,
    Any,
    None,
}

impl Match {
    pub const ALL: [Self; 3] = [Self::All, Self::Any, Self::None];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Any => "any",
            Self::None => "none",
        }
    }
}

/// A JSON-compatible number, keeping the exact integer / float representation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RuleNumber {
    Int(i64),
    UInt(u64),
    Float(f64),
}

impl RuleNumber {
    pub fn as_f64(self) -> f64 {
        match self {
            Self::Int(n) => n as f64,
            Self::UInt(n) => n as f64,
            Self::Float(n) => n,
        }
    }
}

/// A JSON-compatible rule value with no JSON dependency in the API layer.
#[derive(Clone, Debug, PartialEq)]
pub enum RuleValue {
    Null,
    Bool(bool),
    Number(RuleNumber),
    String(String),
    Array(Vec<RuleValue>),
    Object(BTreeMap<String, RuleValue>),
}

impl RuleValue {
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Number(number) => Some(number.as_f64()),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[RuleValue]> {
        match self {
            Self::Array(values) => Some(values),
            _ => None,
        }
    }

    pub fn as_array_mut(&mut self) -> Option<&mut Vec<RuleValue>> {
        match self {
            Self::Array(values) => Some(values),
            _ => None,
        }
    }

    pub fn get(&self, key: &str) -> Option<&RuleValue> {
        match self {
            Self::Object(values) => values.get(key),
            _ => None,
        }
    }

    pub fn is_number(&self) -> bool {
        matches!(self, Self::Number(_))
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }

    /// Compact JSON form, for displaying a stored value the editor does not recognize.
    pub fn json_text(&self) -> String {
        let mut out = String::new();
        write_json(self, &mut out);
        out
    }
}

fn write_json(value: &RuleValue, out: &mut String) {
    use std::fmt::Write as _;
    match value {
        RuleValue::Null => out.push_str("null"),
        RuleValue::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
        RuleValue::Number(RuleNumber::Int(value)) => {
            let _ = write!(out, "{value}");
        }
        RuleValue::Number(RuleNumber::UInt(value)) => {
            let _ = write!(out, "{value}");
        }
        RuleValue::Number(RuleNumber::Float(value)) => {
            let _ = write!(out, "{value:?}");
        }
        RuleValue::String(value) => write_json_string(value, out),
        RuleValue::Array(values) => {
            out.push('[');
            for (index, value) in values.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_json(value, out);
            }
            out.push(']');
        }
        RuleValue::Object(values) => {
            out.push('{');
            for (index, (key, value)) in values.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_json_string(key, out);
                out.push(':');
                write_json(value, out);
            }
            out.push('}');
        }
    }
}

fn write_json_string(value: &str, out: &mut String) {
    use std::fmt::Write as _;
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if ch.is_control() => {
                let _ = write!(out, "\\u{:04x}", ch as u32);
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RuleSet {
    pub mode: Match,
    pub rules: Vec<Rule>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Rule {
    Group { group: RuleSet },
    Field { field: String, op: String, value: RuleValue },
}

pub type Choice = (&'static str, &'static str);
pub type Operator = (&'static str, &'static str);
pub type FieldGroup = (&'static str, &'static [&'static str]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Keywords,
    Number,
    Date,
    Album,
    Choice(&'static [Choice]),
    Bool,
    Area,
    Circle,
}

#[derive(Clone, Copy, Debug)]
pub struct FieldMeta {
    pub id: &'static str,
    pub label: &'static str,
    pub kind: Kind,
    pub operators: &'static [Operator],
}

/// Field menu metadata supplied by the host's catalog adapter.
#[derive(Clone, Debug)]
pub struct FieldCatalog {
    pub top_level: &'static [&'static str],
    pub groups: &'static [FieldGroup],
    pub fields: Vec<FieldMeta>,
    pub text_operators: &'static [Operator],
}

impl FieldCatalog {
    pub fn field(&self, id: &str) -> Option<&FieldMeta> {
        self.fields.iter().find(|field| field.id == id)
    }

    pub fn kind(&self, id: &str) -> Option<Kind> {
        self.field(id).map(|field| field.kind)
    }

    pub fn label(&self, id: &str) -> Option<&'static str> {
        self.field(id).map(|field| field.label)
    }

    pub fn operators(&self, field: &str) -> &'static [Operator] {
        self.field(field).map_or(self.text_operators, |field| field.operators)
    }

    pub fn operator_label(&self, field: &str, op: &str) -> Option<&'static str> {
        self.field(field)?.operators.iter().find(|operator| operator.0 == op).map(|operator| operator.1)
    }

    pub fn choice_label(&self, field: &str, id: &str) -> Option<&'static str> {
        match self.kind(field) {
            Some(Kind::Choice(choices)) => choices.iter().find(|choice| choice.0 == id).map(|choice| choice.1),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Issue {
    UnknownField,
    NoSuchOperator,
    NotYesNo,
    NeedsNumber,
    NeedsShutterSpeed,
    NeedsDate,
    DatesReversed,
    NeedsTwoValues,
    NeedsCount,
    UnknownUnit,
    NotAChoice,
    NeedsTextOrEmpty,
    NeedsTextOrNotEmpty,
    NeedsNamesOrEmpty,
    NeedsNamesOrNotEmpty,
    NeedsText,
    NoRatingMatches,
    ChooseAlbum,
    NoSuchAlbum,
    AlbumLoop,
    FolderAlbum,
    EmptyGroup,
    NeedsArea,
    AreaReversed,
    NeedsCircle,
}

impl Issue {
    pub const ALL: [Issue; 25] = [
        Issue::UnknownField,
        Issue::NoSuchOperator,
        Issue::NotYesNo,
        Issue::NeedsNumber,
        Issue::NeedsShutterSpeed,
        Issue::NeedsDate,
        Issue::DatesReversed,
        Issue::NeedsTwoValues,
        Issue::NeedsCount,
        Issue::UnknownUnit,
        Issue::NotAChoice,
        Issue::NeedsTextOrEmpty,
        Issue::NeedsTextOrNotEmpty,
        Issue::NeedsNamesOrEmpty,
        Issue::NeedsNamesOrNotEmpty,
        Issue::NeedsText,
        Issue::NoRatingMatches,
        Issue::ChooseAlbum,
        Issue::NoSuchAlbum,
        Issue::AlbumLoop,
        Issue::FolderAlbum,
        Issue::EmptyGroup,
        Issue::NeedsArea,
        Issue::AreaReversed,
        Issue::NeedsCircle,
    ];

    pub fn text(self) -> &'static str {
        match self {
            Issue::UnknownField => "isn't a field rules know",
            Issue::NoSuchOperator => "can't be tested that way",
            Issue::NotYesNo => "is yes or no",
            Issue::NeedsNumber => "needs a number",
            Issue::NeedsShutterSpeed => "needs a time like 1/250 or 2",
            Issue::NeedsDate => "needs a date like 2026, 2026-08 or 2026-08-14",
            Issue::DatesReversed => "has the first date after the second",
            Issue::NeedsTwoValues => "needs two values",
            Issue::NeedsCount => "needs a number more than 0",
            Issue::UnknownUnit => "needs hours, days, weeks, months or years",
            Issue::NotAChoice => "isn't one of the choices",
            Issue::NeedsTextOrEmpty => "needs something to look for (or use “is empty”)",
            Issue::NeedsTextOrNotEmpty => "needs something to look for (or use “isn't empty”)",
            Issue::NeedsNamesOrEmpty => "needs something to look for (or use “are empty”)",
            Issue::NeedsNamesOrNotEmpty => "needs something to look for (or use “aren't empty”)",
            Issue::NeedsText => "needs text",
            Issue::NoRatingMatches => "can't match any rating from 0 to 5",
            Issue::ChooseAlbum => "needs an album",
            Issue::NoSuchAlbum => "names an album that no longer exists",
            Issue::AlbumLoop => "would make this album include itself through other smart albums",
            Issue::FolderAlbum => "can't test a folder; choose an album in it",
            Issue::EmptyGroup => "This group is empty: add a rule or remove it.",
            Issue::NeedsArea => "needs south, west, north and east in degrees (latitude −90…90, longitude −180…180)",
            Issue::AreaReversed => "has its south edge north of its north edge",
            Issue::NeedsCircle => "needs a centre (latitude −90…90, longitude −180…180) and a radius of 1 m to 1000 km",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub path: Vec<usize>,
    pub field: Option<String>,
    pub issue: Issue,
    pub message: String,
}

/// Whether a value means yes or no, as rules interpret it.
pub fn bool_value(value: &RuleValue) -> Option<bool> {
    match value {
        RuleValue::Bool(value) => Some(*value),
        RuleValue::Null => Some(true),
        RuleValue::Number(number) => match number.as_f64() {
            1.0 => Some(true),
            0.0 => Some(false),
            _ => None,
        },
        RuleValue::String(value) => match value.trim().to_lowercase().as_str() {
            "true" | "yes" | "1" => Some(true),
            "false" | "no" | "0" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

pub fn bool_label(value: bool) -> &'static str {
    if value { "Yes" } else { "No" }
}

fn numeric(value: &RuleValue) -> Option<f64> {
    match value {
        RuleValue::Number(number) => Some(number.as_f64()),
        RuleValue::String(value) => value.trim().trim_start_matches("f/").trim_end_matches("mm").trim().parse().ok(),
        _ => None,
    }
}

/// The album an Album rule names: a whole number or numeric string.
pub fn album_rule_id(value: &RuleValue) -> Option<u64> {
    let n = numeric(value)?;
    (n.is_finite() && n >= 0.0 && n.fract() == 0.0).then_some(n as u64)
}

fn object(entries: impl IntoIterator<Item = (&'static str, RuleValue)>) -> RuleValue {
    RuleValue::Object(entries.into_iter().map(|(key, value)| (key.to_owned(), value)).collect())
}

/// A sensible starting value for `field` / `op`, without reading a clock or catalog.
pub fn default_value(field: &str, op: &str, kind: Option<Kind>, year: &str) -> RuleValue {
    use RuleNumber::{Float, Int};
    use RuleValue as V;
    match (kind, op) {
        (_, "isEmpty" | "isNotEmpty") => V::Null,
        (Some(Kind::Date), "inLast" | "notInLast") => object([("n", V::Number(Int(30))), ("unit", V::String("days".into()))]),
        (Some(Kind::Date), "between") => V::Array(vec![V::String(format!("{year}-01")), V::String(format!("{year}-12"))]),
        (Some(Kind::Date), _) => V::String(year.to_owned()),
        (Some(Kind::Number), "between") if field == "shutterSpeed" => V::Array(vec![V::String("1/1000".into()), V::String("1/125".into())]),
        (Some(Kind::Number), _) if field == "shutterSpeed" => V::String("1/250".into()),
        (Some(Kind::Number), "between") => V::Array(vec![V::Number(Int(0)), V::Number(Int(0))]),
        (Some(Kind::Number), _) => V::Number(Int(if field == "rating" { 3 } else { 0 })),
        (Some(Kind::Choice(choices)), _) => V::String(choices.first().map_or("", |choice| choice.0).to_owned()),
        (Some(Kind::Bool), _) => V::Bool(true),
        (Some(Kind::Area), _) => object([
            ("south", V::Number(Float(-90.0))),
            ("west", V::Number(Float(-180.0))),
            ("north", V::Number(Float(90.0))),
            ("east", V::Number(Float(180.0))),
        ]),
        (Some(Kind::Circle), _) => object([("lat", V::Number(Float(0.0))), ("lon", V::Number(Float(0.0))), ("radius", V::Number(Float(1000.0)))]),
        (Some(Kind::Album), _) => V::Null,
        _ => V::String(String::new()),
    }
}

/// A new rule (Rating ≥ 3).
pub fn new_rule() -> Rule {
    Rule::Field { field: "rating".into(), op: "gte".into(), value: RuleValue::Number(RuleNumber::Int(3)) }
}

/// A draft-only edit the rules editor can express.
#[derive(Clone, Debug, PartialEq)]
pub enum Intent {
    SetMatch { path: Vec<usize>, mode: Match },
    SetField { path: Vec<usize>, field: String },
    SetOperator { path: Vec<usize>, op: String },
    SetValue { path: Vec<usize>, value: RuleValue },
    Remove { path: Vec<usize> },
    Insert { path: Vec<usize>, rule: Rule },
    Move { from: Vec<usize>, dest: Vec<usize> },
}

fn list_at_mut<'a>(rs: &'a mut RuleSet, path: &[usize]) -> Option<&'a mut RuleSet> {
    let mut list = rs;
    for &index in path {
        match list.rules.get_mut(index)? {
            Rule::Group { group } => list = group,
            Rule::Field { .. } => return None,
        }
    }
    Some(list)
}

fn field_at_mut<'a>(rs: &'a mut RuleSet, path: &[usize]) -> Option<&'a mut Rule> {
    let (last, parent) = path.split_last()?;
    list_at_mut(rs, parent)?.rules.get_mut(*last)
}

impl Intent {
    pub fn apply(&self, rs: &mut RuleSet) -> bool {
        match self {
            Self::SetMatch { path, mode } => list_at_mut(rs, path).is_some_and(|list| {
                if list.mode == *mode {
                    false
                } else {
                    list.mode = *mode;
                    true
                }
            }),
            Self::SetField { path, field } => field_at_mut(rs, path).is_some_and(|rule| match rule {
                Rule::Field { field: current, .. } if current == field => false,
                Rule::Field { field: current, .. } => {
                    *current = field.clone();
                    true
                }
                Rule::Group { .. } => false,
            }),
            Self::SetOperator { path, op } => field_at_mut(rs, path).is_some_and(|rule| match rule {
                Rule::Field { op: current, .. } if current == op => false,
                Rule::Field { op: current, .. } => {
                    *current = op.clone();
                    true
                }
                Rule::Group { .. } => false,
            }),
            Self::SetValue { path, value } => field_at_mut(rs, path).is_some_and(|rule| match rule {
                Rule::Field { value: current, .. } if current == value => false,
                Rule::Field { value: current, .. } => {
                    *current = value.clone();
                    true
                }
                Rule::Group { .. } => false,
            }),
            Self::Remove { path } => {
                let Some((last, parent)) = path.split_last() else { return false };
                let Some(list) = list_at_mut(rs, parent) else { return false };
                (*last < list.rules.len()).then(|| list.rules.remove(*last)).is_some()
            }
            Self::Insert { path, rule } => {
                let Some((last, parent)) = path.split_last() else { return false };
                let Some(list) = list_at_mut(rs, parent) else { return false };
                if *last > list.rules.len() {
                    return false;
                }
                list.rules.insert(*last, rule.clone());
                true
            }
            Self::Move { from, dest } => rules_move::move_node(rs, from, dest).is_some(),
        }
    }
}
