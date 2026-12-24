//! Host translation and formatting for the standalone top, bottom and tool-strip surfaces.

use lightcraft_workspace_ui::text::{FormatArg, Text};

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct HostText;

fn named<'a>(args: &'a [(&str, FormatArg<'a>)], name: &str) -> Option<FormatArg<'a>> {
    args.iter().find(|(key, _)| *key == name).map(|(_, value)| *value)
}

fn positional<'a>(args: &'a [(&str, FormatArg<'a>)], index: usize) -> Option<FormatArg<'a>> {
    args.iter().filter(|(key, _)| key.is_empty()).nth(index).map(|(_, value)| *value)
}

fn text<'a>(arg: FormatArg<'a>) -> Option<&'a str> {
    match arg {
        FormatArg::Text(value) => Some(value),
        _ => None,
    }
}

fn count(arg: FormatArg<'_>) -> Option<usize> {
    match arg {
        FormatArg::Count(value) => Some(value),
        _ => None,
    }
}

impl Text for HostText {
    fn label<'a>(&'a self, key: &'a str) -> &'a str {
        crate::i18n::tr(key)
    }

    fn format(&self, key: &str, args: &[(&str, FormatArg<'_>)]) -> String {
        match key {
            "Filter bar — {active} active filter{}" => {
                let active = named(args, "active").and_then(count).unwrap_or(0);
                let plural = positional(args, 0).and_then(text).unwrap_or("");
                crate::i18n::tr_format!("Filter bar — {active} active filter{}", plural, active = active)
            }
            "Click {}:1" => {
                let ratio = positional(args, 0).and_then(count).unwrap_or(0);
                crate::i18n::tr_format!("Click {}:1", ratio)
            }
            "{matching} of {t} photos" => {
                let matching = named(args, "matching").and_then(count).unwrap_or(0);
                let t = named(args, "t").and_then(count).unwrap_or(0);
                crate::i18n::tr_format!("{matching} of {t} photos", matching = matching, t = t)
            }
            "{matching} photos" => {
                let matching = named(args, "matching").and_then(count).unwrap_or(0);
                crate::i18n::tr_format!("{matching} photos", matching = matching)
            }
            "+{} more" => {
                let n = positional(args, 0).and_then(count).unwrap_or(0);
                crate::i18n::tr_format!("+{} more", n)
            }
            "{} label (click more labels to show any of them)" => {
                let label = positional(args, 0).and_then(text).unwrap_or("");
                crate::i18n::tr_format!("{} label (click more labels to show any of them)", label)
            }
            "1 task is still running: {names}. Quitting stops it." => {
                let names = named(args, "names").and_then(text).unwrap_or("");
                crate::i18n::tr_format!("1 task is still running: {names}. Quitting stops it.", names = names)
            }
            "{n} tasks are still running: {names}. Quitting stops them." => {
                let n = named(args, "n").and_then(count).unwrap_or(0);
                let names = named(args, "names").and_then(text).unwrap_or("");
                crate::i18n::tr_format!("{n} tasks are still running: {names}. Quitting stops them.", n = n, names = names)
            }
            "{n} change{} couldn't be written to disk: {e}\nIf you quit now, {} lost." => {
                let n = named(args, "n").and_then(count).unwrap_or(0);
                let error = named(args, "e").and_then(text).unwrap_or("");
                let plural = positional(args, 0).and_then(text).unwrap_or("");
                let lost = positional(args, 1).and_then(text).unwrap_or("");
                crate::i18n::tr_format!("{n} change{} couldn't be written to disk: {e}\nIf you quit now, {} lost.", plural, lost, n = n, e = error)
            }
            "The drive with this library's previews is almost full: {free} free of {total}. The preview cache takes {cache} and grows as the library does. To keep it smaller, set a size limit in Settings → Performance." =>
            {
                let free = named(args, "free").and_then(text).unwrap_or("");
                let total = named(args, "total").and_then(text).unwrap_or("");
                let cache = named(args, "cache").and_then(text).unwrap_or("");
                crate::i18n::tr_format!(
                    "The drive with this library's previews is almost full: {free} free of {total}. The preview cache takes {cache} and grows as the library does. To keep it smaller, set a size limit in Settings → Performance.",
                    free = free,
                    total = total,
                    cache = cache
                )
            }
            "{n} change{} saved in memory but not written to disk: {e}\nCraftone retries automatically; quitting now would lose {}." => {
                let n = named(args, "n").and_then(count).unwrap_or(0);
                let error = named(args, "e").and_then(text).unwrap_or("");
                let plural = positional(args, 0).and_then(text).unwrap_or("");
                let it = positional(args, 1).and_then(text).unwrap_or("");
                crate::i18n::tr_format!(
                    "{n} change{} saved in memory but not written to disk: {e}\nCraftone retries automatically; quitting now would lose {}.",
                    plural,
                    it,
                    e = error,
                    n = n
                )
            }
            _ => lightcraft_workspace_ui::text::format_template(crate::i18n::tr(key), args),
        }
    }
}
