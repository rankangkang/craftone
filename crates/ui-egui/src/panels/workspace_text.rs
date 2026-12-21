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
