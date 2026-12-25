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
            "Faces are found by {detector} ({size}, included)." => {
                let detector = named(args, "detector").and_then(text).unwrap_or("");
                let size = named(args, "size").and_then(text).unwrap_or("");
                crate::i18n::tr_format!("Faces are found by {detector} ({size}, included).", detector = detector, size = size)
            }
            "{faces} faces learned." => {
                let faces = named(args, "faces").and_then(count).unwrap_or(0);
                crate::i18n::tr_format!("{faces} faces learned.", faces = faces)
            }
            "Scanning photos for faces: {left} left · {faces} faces so far" => {
                let left = named(args, "left").and_then(count).unwrap_or(0);
                let faces = named(args, "faces").and_then(count).unwrap_or(0);
                crate::i18n::tr_format!("Scanning photos for faces: {left} left · {faces} faces so far", left = left, faces = faces)
            }
            "{got} of {total} from {host}" => {
                let got = named(args, "got").and_then(text).unwrap_or("");
                let total = named(args, "total").and_then(text).unwrap_or("");
                let host = named(args, "host").and_then(text).unwrap_or("");
                crate::i18n::tr_format!("{got} of {total} from {host}", got = got, total = total, host = host)
            }
            "Trained on: {provenance}" => {
                let provenance = named(args, "provenance").and_then(text).unwrap_or("");
                crate::i18n::tr_format!("Trained on: {provenance}", provenance = provenance)
            }
            "Restore {}" => {
                let chord = positional(args, 0).and_then(text).unwrap_or("");
                crate::i18n::tr_format!("Restore {}", chord)
            }
            "Keywords ({first}–{last})" => {
                let first = named(args, "first").and_then(text).unwrap_or("");
                let last = named(args, "last").and_then(text).unwrap_or("");
                crate::i18n::tr_format!("Keywords ({first}–{last})", first = first, last = last)
            }
            "Where should the Lightroom catalog “{catalog}” go?" => {
                let catalog = named(args, "catalog").and_then(text).unwrap_or("");
                crate::i18n::tr_format!("Where should the Lightroom catalog “{catalog}” go?", catalog = catalog)
            }
            "Merge into the open library “{library}” ({count} photo{})" => {
                let plural = positional(args, 0).and_then(text).unwrap_or("");
                let library = named(args, "library").and_then(text).unwrap_or("");
                let count = named(args, "count").and_then(count).unwrap_or(0);
                crate::i18n::tr_format!("Merge into the open library “{library}” ({count} photo{})", plural, library = library, count = count)
            }
            "{stage}… {:.0}%" => {
                let percent = positional(args, 0).and_then(number).unwrap_or(0.0);
                let stage = named(args, "stage").and_then(text).unwrap_or("");
                crate::i18n::tr_format!("{stage}… {:.0}%", percent, stage = stage)
            }
            _ => format_merge_or_import(key, args).unwrap_or_else(|| lightcraft_workspace_ui::text::format_template(crate::i18n::tr(key), args)),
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

fn format_merge_or_import(key: &str, args: &[(&str, FormatArg<'_>)]) -> Option<String> {
    let formatted = match key {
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
        _ => return format_import_summary(key, args),
    };
    Some(formatted)
}

fn format_import_summary(key: &str, args: &[(&str, FormatArg<'_>)]) -> Option<String> {
    let formatted = match key {
        "{n} found · {sel} selected" => {
            let n = named(args, "n").and_then(count).unwrap_or(0);
            let sel = named(args, "sel").and_then(count).unwrap_or(0);
            crate::i18n::tr_format!("{n} found · {sel} selected", n = n, sel = sel)
        }
        "· {dups} already in the library" => {
            let dups = named(args, "dups").and_then(count).unwrap_or(0);
            crate::i18n::tr_format!("· {dups} already in the library", dups = dups)
        }
        "· {in_source} identical copies" => {
            let in_source = named(args, "in_source").and_then(count).unwrap_or(0);
            crate::i18n::tr_format!("· {in_source} identical copies", in_source = in_source)
        }
        "· {trashed} in Recently Deleted" => {
            let trashed = named(args, "trashed").and_then(count).unwrap_or(0);
            crate::i18n::tr_format!("· {trashed} in Recently Deleted", trashed = trashed)
        }
        "{n} folder{} could not be read" => {
            let plural = positional(args, 0).and_then(text).unwrap_or("");
            let n = named(args, "n").and_then(count).unwrap_or(0);
            crate::i18n::tr_format!("{n} folder{} could not be read", plural, n = n)
        }
        "{n} file{} skipped (not a supported photo type)" => {
            let plural = positional(args, 0).and_then(text).unwrap_or("");
            let n = named(args, "n").and_then(count).unwrap_or(0);
            crate::i18n::tr_format!("{n} file{} skipped (not a supported photo type)", plural, n = n)
        }
        "Folder “{}” (and its subfolders)" => {
            let name = positional(args, 0).and_then(text).unwrap_or("");
            crate::i18n::tr_format!("Folder “{}” (and its subfolders)", name)
        }
        "{} files" => {
            crate::i18n::tr_format!("{} files", positional(args, 0).and_then(count).unwrap_or(0))
        }
        "{f} folders (and their subfolders)" => {
            let f = named(args, "f").and_then(count).unwrap_or(0);
            crate::i18n::tr_format!("{f} folders (and their subfolders)", f = f)
        }
        "{} files and {f} folder{}" => {
            let files = positional(args, 0).and_then(count).unwrap_or(0);
            let plural = positional(args, 1).and_then(text).unwrap_or("");
            let f = named(args, "f").and_then(count).unwrap_or(0);
            crate::i18n::tr_format!("{} files and {f} folder{}", files, plural, f = f)
        }
        "{} item{}" => {
            let n = positional(args, 0).and_then(count).unwrap_or(0);
            let plural = positional(args, 1).and_then(text).unwrap_or("");
            crate::i18n::tr_format!("{} item{}", n, plural)
        }
        _ => return None,
    };
    Some(formatted)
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
