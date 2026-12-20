//! Smart-album rules editor: match all / any / none over nested rule groups, with field,
//! operator and value controls, problems and sortable rows.

use craft::ui::contract::{Props as _, ShowContainer as _, Trigger};
use craft::ui::menu::Menu;
use egui::{RichText, Ui};
use lightcraft_workspace_api::dialogs::rules_editor::{
    self as api, FieldCatalog, Kind, Match, Problem, Rule, RuleNumber, RuleSet, RuleValue, album_rule_id, bool_value, rules_move::MAX_GROUP_DEPTH,
};

use crate::album_picker::{AlbumEntry, AlbumPicker};
pub use crate::text::{LabelsText, Text};
use crate::theme::Tokens;

pub mod controls;
pub mod rules_reorder;

/// A host-injected calendar. It receives the text value, optional sibling bounds and today's ISO
/// date, and writes the picked date in the value's precision (`2026`, `2026-08`, `2026-08-14`).
pub type DatePickerFn = fn(&mut Ui, &str, &mut Option<String>, Option<&str>, Option<&str>, &str);

/// What the editor shows besides the rules: validation problems, today's date, the album choices
/// and the host's field catalog and text formatting.
pub struct Env<'a> {
    pub problems: &'a [Problem],
    pub today: &'a str,
    pub albums: &'a [AlbumEntry],
    pub catalog: &'a FieldCatalog,
    pub text: &'a dyn Text,
    pub date_picker: Option<DatePickerFn>,
}

fn register(ui: &Ui, id: impl Into<String>, rect: egui::Rect) {
    if !controls::measuring(ui) {
        crate::registry::register(ui, id, rect);
    }
}

pub fn current_year(today: &str) -> &str {
    today.get(..4).filter(|year| year.len() == 4 && year.bytes().all(|byte| byte.is_ascii_digit())).unwrap_or("2026")
}

/// A sensible starting value for `field` / `op`, in the environment's year.
pub fn default_value(field: &str, op: &str, env: &Env<'_>) -> RuleValue {
    api::default_value(field, op, env.catalog.kind(field), current_year(env.today))
}

fn match_combo(ui: &mut Ui, salt: &str, mode: &mut Match, env: &Env<'_>) {
    let options: Vec<_> = Match::ALL.iter().map(|mode| (mode.as_str().to_owned(), env.text.label(mode.as_str()).to_owned())).collect();
    if let Some(pick) = controls::select(ui, &format!("ruleMatch:{salt}"), "Match", mode.as_str(), &options, 72.0, env.text) {
        *mode = match pick.as_str() {
            "any" => Match::Any,
            "none" => Match::None,
            _ => Match::All,
        };
    }
}

fn text_value(ui: &mut Ui, value: &mut RuleValue, width: f32, hint: &str, salt: &str, env: &Env<'_>) {
    let mut shown = match &*value {
        RuleValue::String(text) => text.clone(),
        RuleValue::Null => String::new(),
        other => other.json_text(),
    };
    let before = shown.clone();
    controls::text(ui, &format!("field:{salt}"), &mut shown, width, hint, env.text);
    if !controls::measuring(ui) && shown != before {
        *value = RuleValue::String(shown);
    }
}

fn number_value(ui: &mut Ui, value: &mut RuleValue, field: &str, salt: &str, env: &Env<'_>) {
    let n = value.as_f64().or_else(|| value.as_str().and_then(|text| text.parse().ok())).unwrap_or(0.0);
    let (lo, hi, speed) = match field {
        "rating" => (0.0, 5.0, 0.05),
        "iso" => (0.0, 409_600.0, 10.0),
        "aperture" => (0.0, 64.0, 0.05),
        "exposureBias" => (-20.0, 20.0, 0.05),
        "keywordCount" | "personCount" => (0.0, 1000.0, 0.05),
        "longEdge" | "shortEdge" => (0.0, 100_000.0, 10.0),
        _ => (0.0, 100_000.0, 0.5),
    };
    let whole = matches!(field, "rating" | "iso" | "keywordCount" | "personCount" | "longEdge" | "shortEdge");
    let label = env.catalog.label(field).unwrap_or(field);
    // The range limits dragging; a stored value outside it is shown as it is until a real edit.
    if let Some(n) = controls::number(ui, &format!("field:{salt}"), label, n, controls::Span { lo, hi, step: speed, whole }, env.text)
        && !controls::measuring(ui)
    {
        *value = RuleValue::Number(if whole { RuleNumber::Int(n.round() as i64) } else { RuleNumber::Float(n) });
    }
}

fn date_picker(ui: &mut Ui, value: &mut RuleValue, salt: &str, min: Option<&str>, max: Option<&str>, env: &Env<'_>) {
    let Some(pick) = env.date_picker else { return };
    let mut shown = value.as_str().map(str::to_owned);
    let before = shown.clone();
    pick(ui, salt, &mut shown, min, max, env.today);
    if !controls::measuring(ui)
        && shown != before
        && let Some(date) = shown
    {
        *value = RuleValue::String(date);
    }
}

fn album_value(ui: &mut Ui, value: &mut RuleValue, salt: &str, env: &Env<'_>) {
    let mut chosen = album_rule_id(value);
    let labels = crate::album_picker::Labels {
        choose: env.text.label("Choose an album…"),
        albums: env.text.label("Albums"),
        search: env.text.label("Search albums"),
        empty: env.text.label("No albums yet"),
        no_match: env.text.label("No albums match"),
        menu: [env.text.label("Cut"), env.text.label("Copy"), env.text.label("Paste"), env.text.label("Select All")],
        edges: None,
    };
    if AlbumPicker::new(salt, &mut chosen, env.albums).width(200.0).labels(labels).show(ui).changed()
        && let Some(id) = chosen
        && !controls::measuring(ui)
    {
        *value = RuleValue::Number(RuleNumber::UInt(id));
    }
}

/// A GPS Area rule's value: south, west, north, east in degrees. A stored edge out of range is
/// shown as it is, not clamped (and saved) on sight, so the rule check can still mark it; a value
/// that isn't an area shows the whole world and is written only when an edge is changed.
fn area_value(ui: &mut Ui, value: &mut RuleValue, text: &dyn Text) {
    let edge = |key: &str, default: f64| value.get(key).and_then(RuleValue::as_f64).filter(|x| x.is_finite()).unwrap_or(default);
    let mut edges = [edge("south", -90.0), edge("west", -180.0), edge("north", 90.0), edge("east", 180.0)];
    let mut changed = false;
    for (index, (name, max)) in [("South", 90.0), ("West", 180.0), ("North", 90.0), ("East", 180.0)].into_iter().enumerate() {
        let caption = ui.label(text.label(name));
        if let Some(edge) = edges.get_mut(index) {
            changed |= ui
                .add(egui::DragValue::new(edge).range(-max..=max).clamp_existing_to_range(false).speed(0.1).max_decimals(6))
                .labelled_by(caption.id)
                .changed();
        }
    }
    if changed && !controls::measuring(ui) {
        let [south, west, north, east] = edges;
        *value = RuleValue::Object(
            [
                ("south", RuleValue::Number(RuleNumber::Float(south))),
                ("west", RuleValue::Number(RuleNumber::Float(west))),
                ("north", RuleValue::Number(RuleNumber::Float(north))),
                ("east", RuleValue::Number(RuleNumber::Float(east))),
            ]
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
        );
    }
}

/// A GPS Radius rule's centre (degrees) and radius (metres).
fn circle_value(ui: &mut Ui, value: &mut RuleValue, text: &dyn Text) {
    let number = |key: &str, default: f64| value.get(key).and_then(RuleValue::as_f64).filter(|x| x.is_finite()).unwrap_or(default);
    let (mut lat, mut lon, mut radius) = (number("lat", 0.0), number("lon", 0.0), number("radius", 1000.0));
    let mut changed = false;
    let latitude = ui.label(text.label("Latitude"));
    changed |= ui
        .add(egui::DragValue::new(&mut lat).range(-90.0..=90.0).clamp_existing_to_range(false).speed(0.01).max_decimals(6))
        .labelled_by(latitude.id)
        .changed();
    let longitude = ui.label(text.label("Longitude"));
    changed |= ui
        .add(egui::DragValue::new(&mut lon).range(-180.0..=180.0).clamp_existing_to_range(false).speed(0.01).max_decimals(6))
        .labelled_by(longitude.id)
        .changed();
    let radius_label = ui.label(text.label("Radius (m)"));
    changed |= ui
        .add(
            egui::DragValue::new(&mut radius).range(api::MIN_RADIUS_M..=api::MAX_RADIUS_M).clamp_existing_to_range(false).speed(10.0).max_decimals(0),
        )
        .labelled_by(radius_label.id)
        .changed();
    if changed && !controls::measuring(ui) {
        *value = RuleValue::Object(
            [
                ("lat", RuleValue::Number(RuleNumber::Float(lat))),
                ("lon", RuleValue::Number(RuleNumber::Float(lon))),
                ("radius", RuleValue::Number(RuleNumber::Float(radius))),
            ]
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
        );
    }
}

/// The value editor for one rule.
fn value_editor(ui: &mut Ui, field: &str, op: &str, value: &mut RuleValue, salt: &str, env: &Env<'_>) {
    match (env.catalog.kind(field), op) {
        (_, "isEmpty" | "isNotEmpty") => {}
        (Some(Kind::Album), _) => album_value(ui, value, salt, env),
        (Some(Kind::Area), _) => area_value(ui, value, env.text),
        (Some(Kind::Circle), _) => circle_value(ui, value, env.text),
        (Some(Kind::Date), "inLast" | "notInLast") => {
            // Drawing never rewrites a stored count or unit; an edit writes `{n, unit}`.
            let (stored_n, stored_unit) = match &*value {
                RuleValue::Object(object) => (
                    object.get("n").and_then(|n| n.as_f64().or_else(|| n.as_str().and_then(|text| text.trim().parse().ok()))),
                    object.get("unit").and_then(RuleValue::as_str).unwrap_or("days").to_owned(),
                ),
                RuleValue::Number(n) => (Some(n.as_f64()), "days".to_owned()),
                _ => (None, "days".to_owned()),
            };
            let mut n = stored_n.unwrap_or(30.0);
            let mut unit = stored_unit.to_lowercase();
            let number = controls::number(
                ui,
                &format!("field:{salt}-n"),
                "Value",
                n,
                controls::Span { lo: 1.0, hi: 10_000.0, step: 1.0, whole: true },
                env.text,
            );
            let options: Vec<_> =
                ["hours", "days", "weeks", "months", "years"].into_iter().map(|unit| (unit.to_owned(), env.text.label(unit).to_owned())).collect();
            let selected = options
                .iter()
                .find(|option| unit.trim_end_matches('s') == option.0.trim_end_matches('s'))
                .map_or(unit.as_str(), |option| option.0.as_str());
            let picked = controls::select(ui, &format!("ruleUnit:{salt}"), "Unit", selected, &options, 88.0, env.text);
            let changed = number.is_some() || picked.is_some();
            if let Some(value) = number {
                n = value;
            }
            if let Some(value) = picked {
                unit = value;
            }
            if changed && !controls::measuring(ui) {
                *value = RuleValue::Object(
                    [("n", RuleValue::Number(RuleNumber::Float(n.round()))), ("unit", RuleValue::String(unit))]
                        .into_iter()
                        .map(|(k, v)| (k.to_owned(), v))
                        .collect(),
                );
            }
        }
        (Some(kind), "between") => {
            // A malformed stored pair is shown as the default pair but kept until one part is edited.
            let mut pair = match &*value {
                RuleValue::Array(items) if items.len() == 2 => RuleValue::Array(items.clone()),
                _ => default_value(field, op, env),
            };
            let before = pair.clone();
            if let RuleValue::Array(items) = &mut pair
                && let [lo, hi] = items.as_mut_slice()
            {
                if field == "shutterSpeed" {
                    text_value(ui, lo, 60.0, "1/1000", &format!("{salt}-a"), env);
                    ui.label(env.text.label("and"));
                    text_value(ui, hi, 60.0, "1/125", &format!("{salt}-b"), env);
                } else if kind == Kind::Number {
                    number_value(ui, lo, field, &format!("{salt}-a"), env);
                    ui.label(env.text.label("and"));
                    number_value(ui, hi, field, &format!("{salt}-b"), env);
                } else if kind == Kind::Date {
                    text_value(ui, lo, 86.0, "2026-01-01", &format!("{salt}-a"), env);
                    date_picker(ui, lo, &format!("{salt}-a"), None, hi.as_str(), env);
                    ui.label(env.text.label("and"));
                    text_value(ui, hi, 86.0, "2026-12", &format!("{salt}-b"), env);
                    date_picker(ui, hi, &format!("{salt}-b"), lo.as_str(), None, env);
                } else {
                    text_value(ui, lo, 86.0, "", &format!("{salt}-a"), env);
                    ui.label(env.text.label("and"));
                    text_value(ui, hi, 86.0, "", &format!("{salt}-b"), env);
                }
            }
            if pair != before && !controls::measuring(ui) {
                *value = pair;
            }
        }
        // Camera notation: 1/250, 0.5, 2".
        (Some(Kind::Number), _) if field == "shutterSpeed" => text_value(ui, value, 70.0, "1/250", salt, env),
        (Some(Kind::Number), _) => number_value(ui, value, field, salt, env),
        (Some(Kind::Choice(choices)), _) => {
            let current = value.as_str().unwrap_or("").to_owned();
            let options: Vec<_> = choices.iter().map(|(id, _)| ((*id).to_owned(), env.text.choice(env.catalog, field, id))).collect();
            if let Some(picked) =
                controls::select(ui, &format!("ruleChoice:{salt}"), env.catalog.label(field).unwrap_or(field), &current, &options, 120.0, env.text)
                && !controls::measuring(ui)
            {
                *value = RuleValue::String(picked);
            }
        }
        (Some(Kind::Bool), _) => {
            // A value that is neither yes nor no stays as written until a choice replaces it.
            let current = bool_value(value);
            let shown = current.map_or_else(|| value.json_text(), |value| env.text.boolean(value));
            let options: Vec<_> = [true, false].into_iter().map(|value| (value.to_string(), env.text.boolean(value))).collect();
            let key = current.map_or(shown.clone(), |value| value.to_string());
            if let Some(picked) =
                controls::select(ui, &format!("ruleBool:{salt}"), env.catalog.label(field).unwrap_or(field), &key, &options, 72.0, env.text)
                && !controls::measuring(ui)
            {
                *value = RuleValue::Bool(picked == "true");
            }
        }
        (Some(Kind::Date), _) => {
            text_value(ui, value, 120.0, "2026-04 or 2026-04-12", salt, env);
            date_picker(ui, value, salt, None, None, env);
        }
        _ => text_value(ui, value, 140.0, "", salt, env),
    }
}

/// The field menu of one rule: the top-level fields, then one submenu per field group. Picking a
/// field keeps the operator when the new field has it, else takes the field's first operator.
fn field_menu(ui: &mut Ui, salt: &str, field: &mut String, op: &mut String, value: &mut RuleValue, env: &Env<'_>) {
    let label = env.catalog.label(field).unwrap_or(field.as_str());
    let current = field.clone();
    let face = controls::face(ui, &format!("ruleField:{salt}"), "Field", env.text.label(label), 150.0, env.text);
    let mut pick = None;
    Menu::new(env.text.label("Field").to_owned()).id_salt((salt, "field-menu")).values().opened_by(&face, Trigger::Click).show(ui, |ui, _| {
        let mut item = |ui: &mut Ui, id: &'static str| {
            let label = env.catalog.label(id).unwrap_or(id);
            if controls::item(ui, &format!("ruleFieldItem:{id}:{salt}"), env.text.label(label), current == id) {
                pick = Some(id);
            }
        };
        for &id in env.catalog.top_level {
            item(ui, id);
        }
        ui.separator();
        for &(group, ids) in env.catalog.groups {
            let row = Menu::submenu_row(ui, env.text.label(group).to_owned(), |ui, _| {
                for &id in ids {
                    item(ui, id);
                }
            });
            controls::register(ui, format!("ruleFieldGroup:{group}:{salt}"), &row.response);
        }
    });
    let Some(id) = pick else { return };
    if field == id {
        return;
    }
    *field = id.to_owned();
    let ops = env.catalog.operators(id);
    if !ops.iter().any(|operator| operator.0 == op.as_str()) {
        *op = ops.first().map_or("is", |operator| operator.0).to_owned();
    }
    *value = default_value(field, op, env);
}

fn action_width(ui: &Ui, label: &str, env: &Env<'_>) -> f32 {
    controls::button_width(ui, label, label, 72.0, env.text)
}

/// A rule's problem, shown under it in the caution colour.
fn problem_note(ui: &mut Ui, problem: Option<&Problem>, salt: &str, env: &Env<'_>) {
    let Some(problem) = problem else { return };
    let tokens = Tokens::get(ui.ctx());
    let row = ui.label(RichText::new(format!("⚠ {}", env.text.problem(env.catalog, problem))).color(tokens.caution).small());
    register(ui, format!("ruleProblem:{salt}"), row.rect);
}

/// Edit the Smart Rules draft and carry focus to the moved row's next real pass.
pub fn edit(ui: &mut Ui, rules: &mut RuleSet, env: &Env<'_>, refocus: &mut rules_reorder::Refocus) {
    edit_group(ui, rules, "rules", &[], env, refocus);
}

/// `salt` keeps widget IDs apart between groups, and `path` locates each row's problem.
fn edit_group(ui: &mut Ui, rules: &mut RuleSet, salt: &str, path: &[usize], env: &Env<'_>, refocus: &mut rules_reorder::Refocus) {
    let depth = path.len();
    let measuring = controls::measuring(ui);
    let tokens = Tokens::get(ui.ctx());
    if depth == 0 && !measuring {
        rules_reorder::begin(ui.ctx());
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new(env.text.label("Match")).color(tokens.text_label));
        match_combo(ui, salt, &mut rules.mode, env);
        ui.label(RichText::new(env.text.label("of the following rules:")).color(tokens.text_label));
    });
    let mut remove = None;
    let mut insert: Option<(usize, Rule)> = None;
    let count = rules.rules.len();
    for (index, rule) in rules.rules.iter_mut().enumerate() {
        let row_salt = format!("{salt}-{index}");
        let here: Vec<usize> = path.iter().copied().chain([index]).collect();
        let problem = env.problems.iter().find(|problem| problem.path == here);
        match rule {
            Rule::Group { group } => {
                let frame = egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        let mode = group.mode;
                        rules_reorder::grip(
                            ui,
                            &rules_reorder::Row {
                                salt: &row_salt,
                                path: &here,
                                count,
                                group: Some((mode, group.rules.len())),
                                label: &|| rules_reorder::group_heading(mode, env.text),
                            },
                            refocus,
                            env.text,
                        );
                        if controls::button(ui, &format!("button:ruleRemoveGroup-{row_salt}"), "−", "Remove this group", 24.0, env.text) {
                            remove = Some(index);
                        }
                        ui.vertical(|ui| edit_group(ui, group, &row_salt, &here, env, refocus));
                    });
                    problem_note(ui, problem, &row_salt, env);
                });
                if !measuring {
                    rules_reorder::record(ui.ctx(), &here, frame.response.rect, true);
                }
            }
            Rule::Field { field, op, value } => {
                let (row_area, row_top) = (ui.available_rect_before_wrap(), ui.cursor().top());
                ui.horizontal(|ui| {
                    let label = || rules_reorder::rule_text(field, op, value, env.albums, env.catalog, env.text);
                    rules_reorder::grip(
                        ui,
                        &rules_reorder::Row { salt: &row_salt, path: &here, count, group: None, label: &label },
                        refocus,
                        env.text,
                    );
                    field_menu(ui, &row_salt, field, op, value, env);
                    let options: Vec<_> =
                        env.catalog.operators(field).iter().map(|(id, label)| ((*id).to_owned(), env.text.label(label).to_owned())).collect();
                    if let Some(id) = controls::select(ui, &format!("ruleOp:{row_salt}"), "Operator", op, &options, 110.0, env.text)
                        && *op != id
                        && !measuring
                    {
                        let was_special = matches!(op.as_str(), "between" | "inLast" | "notInLast" | "isEmpty" | "isNotEmpty");
                        *op = id;
                        if was_special || matches!(op.as_str(), "between" | "inLast" | "notInLast" | "isEmpty" | "isNotEmpty") {
                            *value = default_value(field, op, env);
                        }
                    }
                    value_editor(ui, field, op, value, &row_salt, env);
                    let buttons = controls::button_width(ui, "−", "Remove this rule", 24.0, env.text)
                        + controls::button_width(ui, "+", "Add a rule (⌥-click: a group)", 24.0, env.text)
                        + ui.spacing().item_spacing.x;
                    ui.add_space((ui.available_width() - buttons).max(0.0));
                    if controls::button(ui, &format!("button:ruleRemove-{row_salt}"), "−", "Remove this rule", 24.0, env.text) {
                        remove = Some(index);
                    }
                    if controls::button(ui, &format!("button:ruleAdd-{row_salt}"), "+", "Add a rule (⌥-click: a group)", 24.0, env.text) {
                        let group = ui.input(|input| input.modifiers.alt) && depth < MAX_GROUP_DEPTH;
                        insert = Some((
                            index + 1,
                            if group { Rule::Group { group: RuleSet { mode: Match::Any, rules: vec![api::new_rule()] } } } else { api::new_rule() },
                        ));
                    }
                });
                problem_note(ui, problem, &row_salt, env);
                if !measuring {
                    let row = egui::Rect::from_min_max(egui::pos2(row_area.left(), row_top), egui::pos2(row_area.right(), ui.min_rect().bottom()));
                    rules_reorder::record(ui.ctx(), &here, row, false);
                }
            }
        }
    }
    if let Some(index) = remove {
        rules.rules.remove(index);
    }
    if let Some((index, rule)) = insert {
        rules.rules.insert(index.min(rules.rules.len()), rule);
    }
    if rules.rules.is_empty() || depth == 0 {
        ui.horizontal(|ui| {
            let rule_width = action_width(ui, "+ Rule", env);
            if controls::button(ui, &format!("button:ruleAddEnd-{salt}"), "+ Rule", "+ Rule", rule_width, env.text) {
                rules.rules.push(api::new_rule());
            }
            let group_width = action_width(ui, "+ Group", env);
            if depth < MAX_GROUP_DEPTH && controls::button(ui, &format!("button:ruleAddGroup-{salt}"), "+ Group", "+ Group", group_width, env.text) {
                rules.rules.push(Rule::Group { group: RuleSet { mode: Match::Any, rules: vec![api::new_rule()] } });
            }
        });
    }
    if depth == 0 {
        rules_reorder::finish(ui, rules, salt, refocus, env.text);
    }
}

#[cfg(test)]
pub(crate) fn test_catalog() -> FieldCatalog {
    const TEXT_OPS: &[api::Operator] = &[
        ("contains", "contains"),
        ("notContains", "doesn't contain"),
        ("is", "is"),
        ("isNot", "isn't"),
        ("startsWith", "starts with"),
        ("endsWith", "ends with"),
        ("isEmpty", "is empty"),
        ("isNotEmpty", "isn't empty"),
    ];
    const NUMBER_OPS: &[api::Operator] =
        &[("is", "is"), ("isNot", "isn't"), ("gte", "is ≥"), ("lte", "is ≤"), ("gt", "is >"), ("lt", "is <"), ("between", "is between")];
    const DATE_OPS: &[api::Operator] = &[
        ("is", "is"),
        ("after", "is after"),
        ("before", "is before"),
        ("between", "is between"),
        ("inLast", "is in the last"),
        ("notInLast", "isn't in the last"),
        ("isEmpty", "is unknown"),
    ];
    const BOOL_OPS: &[api::Operator] = &[("is", "is")];
    const GEO_OPS: &[api::Operator] = &[("inside", "is inside"), ("outside", "is outside")];
    const FLAG_CHOICES: &[api::Choice] = &[("pick", "Picked"), ("reject", "Rejected"), ("none", "Unflagged")];
    FieldCatalog {
        top_level: &["rating", "flag", "edited", "album", "captureDate", "aperture", "shutterSpeed", "gpsArea", "gpsRadius"],
        groups: &[("Date", &["captureDate"]), ("Keywords & People", &["keyword"])],
        fields: vec![
            api::FieldMeta { id: "rating", label: "Rating", kind: Kind::Number, operators: NUMBER_OPS },
            api::FieldMeta { id: "flag", label: "Pick Flag", kind: Kind::Choice(FLAG_CHOICES), operators: BOOL_OPS },
            api::FieldMeta { id: "edited", label: "Has Edits", kind: Kind::Bool, operators: BOOL_OPS },
            api::FieldMeta { id: "album", label: "Album", kind: Kind::Album, operators: BOOL_OPS },
            api::FieldMeta { id: "captureDate", label: "Capture Date", kind: Kind::Date, operators: DATE_OPS },
            api::FieldMeta { id: "aperture", label: "Aperture", kind: Kind::Number, operators: NUMBER_OPS },
            api::FieldMeta { id: "shutterSpeed", label: "Shutter Speed", kind: Kind::Number, operators: NUMBER_OPS },
            api::FieldMeta { id: "gpsArea", label: "GPS Area", kind: Kind::Area, operators: GEO_OPS },
            api::FieldMeta { id: "gpsRadius", label: "GPS Radius", kind: Kind::Circle, operators: GEO_OPS },
            api::FieldMeta { id: "keyword", label: "Keywords", kind: Kind::Keywords, operators: TEXT_OPS },
        ],
        text_operators: TEXT_OPS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An area whose stored edge is out of range stays as stored when the editor draws it, so
    /// the rule check can still mark it (the editor doesn't fix it up unasked).
    #[test]
    fn an_out_of_range_area_is_not_rewritten_by_drawing_it() {
        let ctx = egui::Context::default();
        let stored = RuleValue::Object(
            [
                ("south", RuleValue::Number(RuleNumber::Float(95.0))),
                ("west", RuleValue::Number(RuleNumber::Float(-200.0))),
                ("north", RuleValue::Number(RuleNumber::Float(10.0))),
                ("east", RuleValue::Number(RuleNumber::Float(10.0))),
            ]
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
        );
        let mut value = stored.clone();
        for _ in 0..3 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                egui::CentralPanel::default().show(ui, |ui| area_value(ui, &mut value, &crate::text::LabelsText(&crate::labels::Labels::default())));
            });
            out.textures_delta.clear();
        }
        assert_eq!(value, stored);
        let world = api::default_value("gpsArea", "inside", Some(Kind::Area), "2026");
        let edge = |name| world.get(name).and_then(RuleValue::as_f64);
        assert_eq!([edge("south"), edge("west"), edge("north"), edge("east")], [Some(-90.0), Some(-180.0), Some(90.0), Some(180.0)]);
    }
}
