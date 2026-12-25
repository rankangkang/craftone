//! Host-translated text and numeric format arguments for standalone dialog views.

use lightcraft_workspace_api::dialogs::rules_editor::{FieldCatalog, Problem, bool_label};

use crate::labels::Labels;

/// One value substituted into a formatted message.
#[derive(Clone, Copy, Debug)]
pub enum FormatArg<'a> {
    Text(&'a str),
    Number(f64),
    Count(usize),
}

/// Display strings supplied by the host. The default formatter covers the English sources in
/// this crate; a translated host overrides [`Text::format`] with its checked format catalog.
pub trait Text {
    fn label<'a>(&'a self, key: &'a str) -> &'a str;

    fn format(&self, key: &str, args: &[(&str, FormatArg<'_>)]) -> String {
        format_template(self.label(key), args)
    }

    fn choice(&self, catalog: &FieldCatalog, field: &str, id: &str) -> String {
        catalog.choice_label(field, id).map_or_else(|| id.to_owned(), |label| self.label(label).to_owned())
    }

    fn boolean(&self, value: bool) -> String {
        self.label(bool_label(value)).to_owned()
    }

    fn problem(&self, catalog: &FieldCatalog, problem: &Problem) -> String {
        let issue = self.label(problem.issue.text());
        match problem.field.as_deref() {
            Some(field) => {
                let name = catalog.label(field).map_or(field, |label| self.label(label));
                format!("{name}: {issue}")
            }
            None => issue.to_owned(),
        }
    }
}

/// English labels over an explicit [`Labels`] map.
#[derive(Clone, Copy)]
pub struct LabelsText<'a>(pub &'a Labels);

impl Text for LabelsText<'_> {
    fn label<'a>(&'a self, key: &'a str) -> &'a str {
        self.0.text(key)
    }
}

/// Substitute named, positional and precision placeholders in `template`.
pub fn format_template(template: &str, args: &[(&str, FormatArg<'_>)]) -> String {
    let mut result = String::new();
    let mut rest = template;
    let mut position = 0;
    while !rest.is_empty() {
        if let Some(tail) = rest.strip_prefix("{{") {
            result.push('{');
            rest = tail;
            continue;
        }
        if let Some(tail) = rest.strip_prefix("}}") {
            result.push('}');
            rest = tail;
            continue;
        }
        if let Some(tail) = rest.strip_prefix('{')
            && let Some(end) = tail.find('}')
        {
            let field = &tail[..end];
            let (selector, spec) = field.split_once(':').map_or((field, ""), |(selector, spec)| (selector, spec));
            let found = if selector.is_empty() {
                let found = positional(args, position);
                position += 1;
                found
            } else if let Ok(index) = selector.parse::<usize>() {
                positional(args, index)
            } else {
                args.iter().find(|(name, _)| *name == selector).map(|(_, value)| value)
            };
            if let Some(value) = found {
                format_arg(&mut result, *value, spec);
            } else {
                result.push('{');
                result.push_str(field);
                result.push('}');
            }
            rest = &tail[end + 1..];
            continue;
        }
        let Some(ch) = rest.chars().next() else { break };
        result.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
    result
}

fn positional<'a, 'b>(args: &'a [(&str, FormatArg<'b>)], index: usize) -> Option<&'a FormatArg<'b>> {
    args.iter().filter(|(name, _)| name.is_empty()).nth(index).map(|(_, value)| value)
}

fn format_arg(out: &mut String, arg: FormatArg<'_>, spec: &str) {
    match arg {
        FormatArg::Text(value) => match precision(spec) {
            Some(limit) => out.extend(value.chars().take(limit)),
            None => out.push_str(value),
        },
        FormatArg::Count(value) => match precision(spec) {
            Some(digits) => push_number(out, value as f64, spec.starts_with('+'), digits),
            None => out.push_str(&value.to_string()),
        },
        FormatArg::Number(value) => {
            if let Some(digits) = precision(spec) {
                push_number(out, value, spec.starts_with('+'), digits);
            } else if spec.starts_with('+') {
                use std::fmt::Write as _;
                let _ = write!(out, "{value:+}");
            } else {
                out.push_str(&value.to_string());
            }
        }
    }
}

fn precision(spec: &str) -> Option<usize> {
    spec.trim_start_matches('+').strip_prefix('.').and_then(|digits| digits.parse().ok())
}

fn push_number(out: &mut String, value: f64, plus: bool, digits: usize) {
    let formatted = if plus { format!("{value:+.*}", digits) } else { format!("{value:.digits$}") };
    out.push_str(&formatted);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_template_keeps_specs_ordering_and_escaped_braces() {
        let args = [("", FormatArg::Number(42.6)), ("", FormatArg::Count(3)), ("stage", FormatArg::Text("Aligning"))];
        assert_eq!(format_template("{stage}… {:.0}%", &args), "Aligning… 43%");
        assert_eq!(format_template("{} photos", &args[1..]), "3 photos");
        assert_eq!(format_template("{0:.1}° × {1}", &[("", FormatArg::Number(12.34)), ("", FormatArg::Text("wide"))]), "12.3° × wide");
        assert_eq!(format_template("{{literal}} {missing}", &args), "{literal} {missing}");
        assert_eq!(
            format_template(
                "已选 {n} 张照片{:.0} · {pages} 页{:.0}",
                &[("", FormatArg::Text("s")), ("", FormatArg::Text("s")), ("n", FormatArg::Count(5)), ("pages", FormatArg::Count(2))]
            ),
            "已选 5 张照片 · 2 页"
        );
        assert_eq!(
            format_template(
                "将“{keyword}”添加到 {n} 张照片{s:.0}",
                &[("keyword", FormatArg::Text("旅行")), ("n", FormatArg::Count(3)), ("s", FormatArg::Text("s"))]
            ),
            "将“旅行”添加到 3 张照片"
        );
    }
}
