//! Active-filter chips under the grid header: one removable chip per constraint (search, rating,
//! date, keyword…), "+N more" for what does not fit, and "Clear all". The count next to them says
//! how many of the source's photos match, so an empty grid never looks like an empty folder.

#[cfg(test)]
use egui::{Rect, pos2, vec2};
use lightcraft_engine::FilterChip;
#[cfg(test)]
use serde_json::json;

use super::workspace_text::HostText;
use crate::LightcraftApp;
#[cfg(test)]
use crate::theme::Tokens;

pub const HEIGHT: f32 = lightcraft_workspace_api::chips::HEIGHT;

/// "14 of 120 photos" when a filter narrows the source, else "14 photos".
pub fn count_text(matching: usize, total: Option<usize>, filtering: bool) -> String {
    lightcraft_workspace_ui::chips::count_text(matching, total, filtering, &HostText)
}

/// The colour labels a label chip names, in words ("Red or Blue").
fn label_names(filter: &lightcraft_catalog::Filter, catalog: &lightcraft_catalog::Catalog) -> String {
    use crate::i18n::tr;
    let shown = filter.labels_shown().unwrap_or_default();
    let name = |label: &lightcraft_catalog::ColorLabel| crate::i18n::color_label(catalog, *label);
    // the colours, then "No label" when the photos without one pass too
    let or = |labels: &[lightcraft_catalog::ColorLabel], none: bool| {
        labels.iter().map(name).chain(none.then(|| tr("No label").to_string())).collect::<Vec<_>>().join(&format!(" {} ", tr("or")))
    };
    if !shown.is_empty() || filter.unlabeled_shown() {
        return or(&shown, filter.unlabeled_shown());
    }
    let n = filter.labels.len() + usize::from(filter.unlabeled);
    let plural = if n > 1 { format!("({})", or(&filter.labels, filter.unlabeled)) } else { or(&filter.labels, filter.unlabeled) };
    format!("{} {} {plural}", filter.label.as_ref().map(name).unwrap_or_default(), tr("and"))
}

/// The value of a `prefix: value` chip, localised.
fn prefixed_value(prefix: &str, value: &str, filter: &lightcraft_catalog::Filter) -> String {
    use crate::i18n::{date_group_label, tr};
    let date = match prefix {
        "Type" => return tr(value).to_string(),
        "Date" => &filter.date,
        "Imported" => &filter.imported,
        _ => return value.to_string(),
    };
    date.as_ref().map_or_else(|| value.to_string(), |date| date_group_label(date, false))
}

/// Localise generated chip labels without rewriting search text or metadata values.
pub(crate) fn display_label(chip: &FilterChip, filter: &lightcraft_catalog::Filter, catalog: &lightcraft_catalog::Catalog) -> String {
    use crate::i18n::{date_group_label, rules_label, tr};
    if crate::i18n::language() == crate::i18n::Locale::En {
        return chip.label.clone();
    }
    if chip.clear.get("ruleSet").is_some()
        && let Some(rules) = &filter.rule_set
    {
        return format!("{}: {}", tr("Rules"), rules_label(rules, catalog));
    }
    if chip.clear.get("label").is_some() {
        return format!("{}: {}", tr("Label"), label_names(filter, catalog));
    }
    if chip.clear.get("flags").is_some() {
        let shown = filter.flags_shown().unwrap_or_default();
        let name = |flag: &lightcraft_catalog::Flag| tr(&format!("{flag:?}").to_lowercase()).to_string();
        let or = |flags: &[lightcraft_catalog::Flag]| flags.iter().map(name).collect::<Vec<_>>().join(&format!(" {} ", tr("or")));
        let names = if shown.is_empty() {
            let plural = if filter.flags.len() > 1 { format!("({})", or(&filter.flags)) } else { or(&filter.flags) };
            format!("{} {} {plural}", filter.flag.as_ref().map(name).unwrap_or_default(), tr("and"))
        } else {
            or(&shown)
        };
        return format!("{}: {names}", tr("Flag"));
    }
    if chip.clear.get("dateFrom").is_some() || chip.clear.get("dateTo").is_some() {
        return match (&filter.date_from, &filter.date_to) {
            (Some(from), Some(to)) => format!("{} {} – {}", tr("Captured"), date_group_label(from, false), date_group_label(to, false)),
            (Some(from), None) => format!("{} {}", tr("Captured from"), date_group_label(from, false)),
            (None, Some(to)) => format!("{} {}", tr("Captured until"), date_group_label(to, false)),
            _ => chip.label.clone(),
        };
    }
    if chip.clear.get("only").is_some() {
        return format!("{} {}", tr("Only"), crate::i18n::tr_format!("{n} photos", n = if filter.only_none { 0 } else { filter.only.len() }));
    }
    if let Some((prefix, value)) = chip.label.split_once(": ") {
        return format!("{}: {}", tr(prefix), prefixed_value(prefix, value, filter));
    }
    if let Some(value) = chip.label.strip_prefix("Rating ") {
        return format!("{} {value}", tr("Rating"));
    }
    tr(&chip.label).to_string()
}

/// Draws the strip; does nothing without chips.
pub fn show(app: &mut LightcraftApp, ui: &mut egui::Ui, chips: &[FilterChip]) {
    let snapshot = lightcraft_workspace_runtime::chips::snapshot_from(app.runtime().session(), chips, display_label);
    let Some(intent) = lightcraft_workspace_ui::chips::show(ui, &snapshot, &HostText) else { return };
    if lightcraft_workspace_runtime::chips::clears_text(&snapshot, &intent) {
        app.ui.search.clear();
    }
    if let Ok((command, params)) = lightcraft_workspace_runtime::chips::command(app.runtime().session(), &snapshot, &intent) {
        let _ = app.run(command, params);
    }
}

#[cfg(test)]
#[path = "filter_chip_removal_port_tests.rs"]
mod filter_chip_removal_port_tests;

#[cfg(test)]
mod tests {
    use super::count_text;

    #[test]
    fn count_says_matching_of_total_only_when_a_filter_narrows() {
        assert_eq!(count_text(0, Some(14), true), "0 of 14 photos");
        assert_eq!(count_text(14, Some(14), true), "14 photos");
        assert_eq!(count_text(5, Some(14), false), "5 photos");
        assert_eq!(count_text(3, None, true), "3 photos");
    }
}
