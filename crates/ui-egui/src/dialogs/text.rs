//! Host translation and formatting for standalone workspace dialog views.

use lightcraft_workspace_api::dialogs::rules_editor::{FieldCatalog, Problem};
use lightcraft_workspace_ui::text::{FormatArg, Text};

pub(super) struct HostText;

impl Text for HostText {
    fn label<'a>(&'a self, key: &'a str) -> &'a str {
        crate::i18n::tr(key)
    }

    fn format(&self, key: &str, args: &[(&str, FormatArg<'_>)]) -> String {
        match key {
            "{stage}… {:.0}%" => {
                let percent = positional(args, 0).and_then(number).unwrap_or(0.0);
                let stage = named(args, "stage").and_then(text).unwrap_or("");
                crate::i18n::tr_format!("{stage}… {:.0}%", percent, stage = stage)
            }
            "{} frames kept at their original position because alignment failed" => {
                crate::i18n::tr_format!(
                    "{} frames kept at their original position because alignment failed",
                    positional(args, 0).and_then(count).unwrap_or(0)
                )
            }
            "{} frames" => {
                crate::i18n::tr_format!("{} frames", positional(args, 0).and_then(count).unwrap_or(0))
            }
            "{} photos · {} · {:.0}° × {:.0}°" => {
                let photos = positional(args, 0).and_then(count).unwrap_or(0);
                let projection = positional(args, 1).and_then(text).unwrap_or("");
                let width = positional(args, 2).and_then(number).unwrap_or(0.0);
                let height = positional(args, 3).and_then(number).unwrap_or(0.0);
                crate::i18n::tr_format!("{} photos · {} · {:.0}° × {:.0}°", photos, projection, width, height)
            }
            "{} photos · exposures {} EV" => {
                let photos = positional(args, 0).and_then(count).unwrap_or(0);
                let exposures = positional(args, 1).and_then(text).unwrap_or("");
                crate::i18n::tr_format!("{} photos · exposures {} EV", photos, exposures)
            }
            "{} frames disabled" => {
                crate::i18n::tr_format!("{} frames disabled", positional(args, 0).and_then(count).unwrap_or(0))
            }
            "{} brush strokes" => {
                crate::i18n::tr_format!("{} brush strokes", positional(args, 0).and_then(count).unwrap_or(0))
            }
            "{} photos" => {
                crate::i18n::tr_format!("{} photos", positional(args, 0).and_then(count).unwrap_or(0))
            }
            "{used} of {total} photos included" => {
                let used = named(args, "used").and_then(count).unwrap_or(0);
                let total = named(args, "total").and_then(count).unwrap_or(0);
                crate::i18n::tr_format!("{used} of {total} photos included", used = used, total = total)
            }
            "Source · Result at 100% · position {:.1}%, {:.1}%" => {
                let x = positional(args, 0).and_then(number).unwrap_or(0.0);
                let y = positional(args, 1).and_then(number).unwrap_or(0.0);
                crate::i18n::tr_format!("Source · Result at 100% · position {:.1}%, {:.1}%", x, y)
            }
            "Group {n} of {m}: match {mode}, {count} inside. Move with the arrow keys" => {
                let n = named(args, "n").and_then(count).unwrap_or(1);
                let m = named(args, "m").and_then(count).unwrap_or(1);
                let mode = named(args, "mode").and_then(text).unwrap_or("");
                let inside = named(args, "count").and_then(count).unwrap_or(0);
                crate::i18n::tr_format!(
                    "Group {n} of {m}: match {mode}, {count} inside. Move with the arrow keys",
                    n = n,
                    m = m,
                    mode = mode,
                    count = inside
                )
            }
            "Rule {n} of {m}: {what}. Move with the arrow keys" => {
                let n = named(args, "n").and_then(count).unwrap_or(1);
                let m = named(args, "m").and_then(count).unwrap_or(1);
                let what = named(args, "what").and_then(text).unwrap_or("");
                crate::i18n::tr_format!("Rule {n} of {m}: {what}. Move with the arrow keys", n = n, m = m, what = what)
            }
            _ => lightcraft_workspace_ui::text::format_template(crate::i18n::tr(key), args),
        }
    }

    fn choice(&self, _catalog: &FieldCatalog, field: &str, id: &str) -> String {
        crate::i18n::choice_text(field, id).to_owned()
    }

    fn boolean(&self, value: bool) -> String {
        crate::i18n::bool_text(value).to_owned()
    }

    fn problem(&self, _catalog: &FieldCatalog, problem: &Problem) -> String {
        let problem = lightcraft_workspace_runtime::dialogs::rules_editor::problem_to_catalog(problem);
        crate::i18n::problem_text(&problem)
    }
}

fn positional<'a, 'b>(args: &'a [(&str, FormatArg<'b>)], index: usize) -> Option<&'a FormatArg<'b>> {
    args.iter().filter(|(name, _)| name.is_empty()).nth(index).map(|(_, value)| value)
}

fn named<'a, 'b>(args: &'a [(&str, FormatArg<'b>)], name: &str) -> Option<&'a FormatArg<'b>> {
    args.iter().find(|(key, _)| *key == name).map(|(_, value)| value)
}

fn text<'b>(value: &FormatArg<'b>) -> Option<&'b str> {
    match value {
        FormatArg::Text(text) => Some(text),
        _ => None,
    }
}

fn count(value: &FormatArg<'_>) -> Option<usize> {
    match value {
        FormatArg::Count(value) => Some(*value),
        _ => None,
    }
}

fn number(value: &FormatArg<'_>) -> Option<f64> {
    match value {
        FormatArg::Number(value) => Some(*value),
        FormatArg::Count(value) => Some(*value as f64),
        FormatArg::Text(_) => None,
    }
}
