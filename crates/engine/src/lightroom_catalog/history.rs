//! Lightroom develop-history rows mapped into native LightCraft history steps.

use std::cmp::Ordering;
use std::sync::Arc;

use lightcraft_catalog::{HistoryStep, Op, Photo};
use lightcraft_develop::DevelopSettings;
use lightcraft_geom::Orientation;
use serde_json::Value;

use super::{Row, mapped_settings, number, text};

/// The photo frame and rendering target used for every step of one photo.
#[derive(Clone, Copy)]
pub(super) struct Mapping {
    pub(super) target: crate::crs::Target,
    pub(super) aspect: f64,
    pub(super) orientation: Orientation,
    pub(super) stored_aspect: f64,
    pub(super) user: Orientation,
}

/// How many history rows could not be parsed into native steps.
pub(super) fn skipped_unparseable(rows: &[Row], mapping: &Mapping) -> usize {
    rows.iter()
        .filter(|row| {
            let settings_text = text(row, "text");
            !settings_text.is_empty()
                && mapped_settings(settings_text, mapping.target, mapping.aspect, mapping.orientation, mapping.stored_aspect, mapping.user).is_err()
        })
        .count()
}

/// Warning text for skipped unparseable history steps.
pub(super) fn skip_warning(image: i64, skipped: usize) -> Option<String> {
    (skipped > 0).then(|| {
        if skipped == 1 {
            format!("image {image}: 1 unparseable history step was skipped")
        } else {
            format!("image {image}: {skipped} unparseable history steps were skipped")
        }
    })
}

/// Replace `photo.history` with the mapped Lightroom steps, ending at the photo's current settings.
/// Records a warning when non-empty history rows cannot be parsed, and returns how many native steps were installed.
pub(super) fn install(
    photo: &mut Photo,
    source_id: i64,
    rows: &[Row],
    base: &Arc<DevelopSettings>,
    keep_existing: bool,
    mapping: &Mapping,
    warnings: &mut Vec<String>,
) -> usize {
    if keep_existing || rows.is_empty() {
        return 0;
    }
    if let Some(warning) = skip_warning(source_id, skipped_unparseable(rows, mapping)) {
        warnings.push(warning);
    }
    let steps = steps(rows, base, &photo.develop, mapping);
    let count = steps.len();
    if count == 0 {
        return 0;
    }
    photo.history = steps;
    photo.history_cursor = None;
    photo.earlier_edits.clear();
    count
}

/// Add the ops that replace an existing photo's history without adding a new edit step.
pub(super) fn append_reset_ops(old: &Photo, photo: &Photo, ops: &mut Vec<Op>) {
    if old.history == photo.history {
        return;
    }
    ops.push(Op::SetHistory { id: photo.id, history: photo.history.clone() });
    if !old.earlier_edits.is_empty() {
        ops.push(Op::SetEarlierEdits { id: photo.id, steps: Vec::new() });
    }
    if old.history_cursor.is_some() {
        ops.push(Op::SetHistoryCursor { id: photo.id, cursor: None });
    }
}

fn steps(rows: &[Row], base: &Arc<DevelopSettings>, current: &Arc<DevelopSettings>, mapping: &Mapping) -> Vec<HistoryStep> {
    let mut ordered: Vec<&Row> = rows.iter().collect();
    ordered.sort_by(|a, b| step_order(a, b));
    let mut steps: Vec<HistoryStep> = Vec::new();
    for row in ordered {
        let settings_text = text(row, "text");
        if settings_text.is_empty() {
            continue;
        }
        let Ok((partial, _)) =
            mapped_settings(settings_text, mapping.target, mapping.aspect, mapping.orientation, mapping.stored_aspect, mapping.user)
        else {
            // Counted by [`skipped_unparseable`] so the import report can warn.
            continue;
        };
        let settings = Arc::new(lightcraft_develop::apply_partial(base, &partial, 1.0));
        if steps.last().is_some_and(|previous| previous.settings.as_ref() == settings.as_ref()) {
            continue;
        }
        let name = text(row, "name").trim();
        let label = if name.is_empty() { "Lightroom step" } else { name };
        steps.push(HistoryStep { label: label.to_string(), settings });
    }
    if steps.is_empty() {
        return steps;
    }
    if steps.last().is_none_or(|last| last.settings.as_ref() != current.as_ref()) {
        steps.push(HistoryStep { label: "Lightroom current".into(), settings: current.clone() });
    }
    let over = steps.len().saturating_sub(lightcraft_catalog::HISTORY_LIMIT);
    if over > 0 {
        steps.drain(..over);
    }
    steps
}

fn step_order(a: &Row, b: &Row) -> Ordering {
    step_time(a).total_cmp(&step_time(b)).then_with(|| number(a, "id_local").cmp(&number(b, "id_local")))
}

fn step_time(row: &Row) -> f64 {
    match row.get("dateCreated") {
        Some(Value::Number(value)) => value.as_f64().filter(|value| value.is_finite()).unwrap_or(f64::NEG_INFINITY),
        Some(Value::String(value)) => lightcraft_catalog::dates::iso_seconds(value).map(|seconds| seconds as f64).unwrap_or(f64::NEG_INFINITY),
        _ => f64::NEG_INFINITY,
    }
}
