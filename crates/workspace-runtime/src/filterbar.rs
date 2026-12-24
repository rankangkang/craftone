//! Library filter snapshots, cached picker values and registered-command mapping.

use lightcraft_engine::{
    Session,
    catalog::{Catalog, ColorLabel as CatalogLabel, Filter, Flag as CatalogFlag, MediaKind as CatalogKind, RatingOp as CatalogRatingOp},
};
use lightcraft_workspace_api::filterbar::{
    ColorLabel, FilterField, FilterPatch, FilterValue, Flag, KindChoice, MediaKind, Presentation, RatingOp, Snapshot,
};
use serde_json::{Map, Value, json};

pub type Command = (&'static str, Value);

/// The filter bar's camera, lens and keyword options, built once per catalog revision by the host.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FilterValues {
    pub cameras: Vec<String>,
    pub lenses: Vec<String>,
    pub keywords: Vec<String>,
}

/// Host-supplied presentation and localized label names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub presentation: Option<Presentation>,
    /// Display names for [`ColorLabel::ALL`], in that order. Empty falls back to catalog names.
    pub label_names: Vec<String>,
}

fn distinct(mut values: Vec<String>) -> Vec<String> {
    values.retain(|value| !value.trim().is_empty());
    values.sort_by_key(|value| value.to_lowercase());
    values.dedup();
    values
}

/// Cameras, lenses and keywords in the library (filter bar pickers).
pub fn filter_values(catalog: &Catalog) -> FilterValues {
    let library = || catalog.photos().filter(|photo| photo.in_library());
    FilterValues {
        cameras: distinct(library().map(|photo| photo.meta.camera.clone()).collect()),
        lenses: distinct(library().map(|photo| photo.meta.lens.clone()).collect()),
        keywords: catalog.keywords().into_iter().map(|(keyword, _)| keyword).collect(),
    }
}

fn map_rating_op(op: CatalogRatingOp) -> RatingOp {
    match op {
        CatalogRatingOp::AtLeast => RatingOp::AtLeast,
        CatalogRatingOp::Exactly => RatingOp::Exactly,
        CatalogRatingOp::AtMost => RatingOp::AtMost,
    }
}

fn map_flag(flag: CatalogFlag) -> Flag {
    match flag {
        CatalogFlag::None => Flag::None,
        CatalogFlag::Pick => Flag::Pick,
        CatalogFlag::Reject => Flag::Reject,
    }
}

fn map_label(label: CatalogLabel) -> ColorLabel {
    match label {
        CatalogLabel::Red => ColorLabel::Red,
        CatalogLabel::Yellow => ColorLabel::Yellow,
        CatalogLabel::Green => ColorLabel::Green,
        CatalogLabel::Blue => ColorLabel::Blue,
        CatalogLabel::Purple => ColorLabel::Purple,
    }
}

fn map_kind(kind: CatalogKind) -> MediaKind {
    match kind {
        CatalogKind::Image => MediaKind::Image,
        CatalogKind::Raw => MediaKind::Raw,
        CatalogKind::Video => MediaKind::Video,
    }
}

fn default_label_names(catalog: &Catalog) -> Vec<String> {
    CatalogLabel::ALL.into_iter().map(|label| catalog.label_name(label)).collect()
}

pub fn snapshot(session: &Session, state: State, values: &FilterValues) -> Snapshot {
    let filter: &Filter = &session.filter;
    let label_names = if state.label_names.len() == ColorLabel::ALL.len() { state.label_names } else { default_label_names(&session.catalog) };
    Snapshot {
        library: session.library_generation(),
        rating: filter.rating,
        rating_op: map_rating_op(filter.rating_op),
        flags: filter.flags_shown().unwrap_or_default().into_iter().map(map_flag).collect(),
        labels: filter.labels_shown().unwrap_or_default().into_iter().map(map_label).collect(),
        unlabeled: filter.unlabeled_shown(),
        kind: filter.kind.map(map_kind),
        merged: filter.merged.clone(),
        edited: filter.edited,
        virtual_copy: filter.virtual_copy,
        camera: filter.camera.clone(),
        lens: filter.lens.clone(),
        keyword: filter.keyword.clone(),
        cameras: values.cameras.clone(),
        lenses: values.lenses.clone(),
        keywords: values.keywords.clone(),
        presets: session.filter_presets.iter().map(|preset| preset.name.clone()).collect(),
        filtering: *filter != Filter::default(),
        label_names,
        presentation: state.presentation.unwrap_or(Presentation::Classic),
    }
}

fn field_from_key(key: &str) -> Option<FilterField> {
    Some(match key {
        "text" => FilterField::Text,
        "rating" => FilterField::Rating,
        "ratingOp" => FilterField::RatingOp,
        "flag" => FilterField::Flag,
        "flags" => FilterField::Flags,
        "label" => FilterField::Label,
        "labels" => FilterField::Labels,
        "unlabeled" => FilterField::Unlabeled,
        "kind" => FilterField::Kind,
        "merged" => FilterField::Merged,
        "edited" => FilterField::Edited,
        "virtualCopy" => FilterField::VirtualCopy,
        "camera" => FilterField::Camera,
        "lens" => FilterField::Lens,
        "keyword" => FilterField::Keyword,
        "person" => FilterField::Person,
        "date" => FilterField::Date,
        "libraryFolder" => FilterField::LibraryFolder,
        "imported" => FilterField::Imported,
        "dateFrom" => FilterField::DateFrom,
        "dateTo" => FilterField::DateTo,
        "ruleSet" => FilterField::RuleSet,
        "only" => FilterField::Only,
        "onlyNone" => FilterField::OnlyNone,
        _ => return None,
    })
}

fn json_value(field: FilterField, value: &Value) -> FilterValue {
    if value.is_null() {
        return FilterValue::Null;
    }
    if let Some(boolean) = value.as_bool() {
        return FilterValue::Bool(boolean);
    }
    if let Some(number) = value.as_u64() {
        if field == FilterField::Rating {
            return FilterValue::Count(u8::try_from(number).unwrap_or(u8::MAX));
        }
        return FilterValue::Text(number.to_string());
    }
    if let Some(text) = value.as_str() {
        if field == FilterField::RatingOp {
            let op = match text {
                "atLeast" => Some(RatingOp::AtLeast),
                "exactly" => Some(RatingOp::Exactly),
                "atMost" => Some(RatingOp::AtMost),
                _ => None,
            };
            if let Some(op) = op {
                return FilterValue::RatingOp(op);
            }
        }
        if field == FilterField::Kind {
            let kind = match text {
                "image" => Some(MediaKind::Image),
                "raw" => Some(MediaKind::Raw),
                "video" => Some(MediaKind::Video),
                _ => None,
            };
            if let Some(kind) = kind {
                return FilterValue::Kind(kind);
            }
        }
        return FilterValue::Text(text.to_owned());
    }
    if let Some(items) = value.as_array() {
        if field == FilterField::Only {
            return FilterValue::PhotoIds(items.iter().filter_map(Value::as_u64).collect());
        }
        if field == FilterField::Flags
            && let Some(flags) = items
                .iter()
                .map(|item| match item.as_str()? {
                    "none" => Some(Flag::None),
                    "pick" => Some(Flag::Pick),
                    "reject" => Some(Flag::Reject),
                    _ => None,
                })
                .collect::<Option<Vec<_>>>()
        {
            return FilterValue::Flags(flags);
        }
        if field == FilterField::Labels
            && let Some(labels) = items
                .iter()
                .map(|item| match item.as_str()? {
                    "red" => Some(ColorLabel::Red),
                    "yellow" => Some(ColorLabel::Yellow),
                    "green" => Some(ColorLabel::Green),
                    "blue" => Some(ColorLabel::Blue),
                    "purple" => Some(ColorLabel::Purple),
                    _ => None,
                })
                .collect::<Option<Vec<_>>>()
        {
            return FilterValue::Labels(labels);
        }
        if items.iter().all(|item| item.is_string()) {
            return FilterValue::Strings(items.iter().filter_map(Value::as_str).map(str::to_owned).collect());
        }
        return FilterValue::PhotoIds(items.iter().filter_map(Value::as_u64).collect());
    }
    // Smart-album rules and other rich filters are only ever cleared by a chip; their clear patch is null.
    FilterValue::Null
}

/// Convert an engine `FilterChip::clear` JSON object into the API's typed patch.
pub fn patch_from_json(value: &Value) -> FilterPatch {
    let Some(map) = value.as_object() else { return FilterPatch::default() };
    let mut patch = FilterPatch::new();
    for (key, value) in map {
        if let Some(field) = field_from_key(key) {
            patch = patch.set(field, json_value(field, value));
        }
    }
    patch
}

fn value_json(value: &FilterValue) -> Value {
    match value {
        FilterValue::Null => Value::Null,
        FilterValue::Bool(value) => json!(value),
        FilterValue::Count(value) => json!(value),
        FilterValue::Text(value) => json!(value),
        FilterValue::Strings(values) => json!(values),
        FilterValue::Flags(flags) => json!(flags.iter().map(|flag| flag.id()).collect::<Vec<_>>()),
        FilterValue::Labels(labels) => json!(labels.iter().map(|label| label.id()).collect::<Vec<_>>()),
        FilterValue::Kind(kind) => json!(kind.id()),
        FilterValue::RatingOp(op) => json!(op.id()),
        FilterValue::PhotoIds(ids) => json!(ids),
    }
}

pub fn patch_to_json(patch: &FilterPatch) -> Value {
    let mut map = Map::new();
    for (field, value) in patch.entries() {
        map.insert(field.key().to_owned(), value_json(value));
    }
    Value::Object(map)
}

fn check_library(session: &Session, snapshot: &Snapshot) -> Result<(), String> {
    if session.library_generation() != snapshot.library { Err("The library changed before the filter action".into()) } else { Ok(()) }
}

/// Map one typed filter-bar intent to its registered command, validating the library generation.
pub fn command(session: &Session, snapshot: &Snapshot, intent: &lightcraft_workspace_api::filterbar::Intent) -> Result<Command, String> {
    use lightcraft_workspace_api::filterbar::Intent;
    check_library(session, snapshot)?;
    Ok(match intent {
        Intent::Filter(patch) => {
            if patch.is_empty() {
                return Err("A filter action must change at least one field".into());
            }
            ("library.filter", patch_to_json(patch))
        }
        Intent::SaveSmartAlbum => ("dialog.newSmartAlbum", json!({})),
        Intent::Clear => ("library.clearFilter", json!({})),
        Intent::ApplyPreset(name) => ("filter.applyPreset", json!({"name": name})),
        Intent::DeletePreset(name) => ("filter.deletePreset", json!({"name": name})),
        Intent::SavePreset => ("filter.savePreset", json!({})),
    })
}

pub fn kind_patch(choice: KindChoice) -> FilterPatch {
    choice.patch()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lightcraft_engine::Session;
    use lightcraft_workspace_api::filterbar::{FilterField, FilterValue, Intent};

    #[test]
    fn snapshot_reads_filter_values_and_maps_typed_patches_back_to_json() {
        let mut session = Session::with_demo();
        session.execute("library.filter", &json!({"rating": 4, "ratingOp": "exactly", "flags": ["pick"], "labels": ["red"]})).unwrap();
        let values = filter_values(&session.catalog);
        let model = snapshot(&session, State::default(), &values);
        assert_eq!(model.rating, 4);
        assert_eq!(model.rating_op, RatingOp::Exactly);
        assert_eq!(model.flags, [Flag::Pick]);
        assert_eq!(model.labels, [ColorLabel::Red]);
        let cmd = command(&session, &model, &Intent::Filter(FilterPatch::kind(Some(MediaKind::Raw)))).unwrap();
        assert_eq!(cmd.0, "library.filter");
        assert_eq!(cmd.1, json!({"kind": "raw", "merged": null}));
        assert!(command(&session, &model, &Intent::Filter(FilterPatch::new())).is_err());
        let json = patch_to_json(&FilterPatch::default().set(FilterField::Flag, FilterValue::Null));
        assert_eq!(json, json!({"flag": null}));
    }
}
