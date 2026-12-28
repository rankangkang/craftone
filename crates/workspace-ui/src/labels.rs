//! Translated display strings supplied by the composition layer.
#[derive(Default)]
pub struct Labels(std::collections::HashMap<String, String>);
impl Labels {
    pub fn new(entries: impl IntoIterator<Item = (&'static str, String)>) -> Self {
        Self(entries.into_iter().map(|(key, value)| (key.to_owned(), value)).collect())
    }
    pub fn set(&mut self, key: impl Into<String>, value: String) {
        self.0.insert(key.into(), value);
    }
    pub fn text<'a>(&'a self, key: &'a str) -> &'a str {
        self.0.get(key).map_or(key, String::as_str)
    }
    /// Substitute display values once. A filename containing braces is never interpreted as another argument.
    pub fn format(&self, key: &str, args: &[(&str, String)]) -> String {
        let mut rest = self.text(key);
        let mut result = String::new();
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
                && let Some((field, after)) = tail.split_once('}')
            {
                let preformatted = if field.contains(':') { args.iter().find(|(key, _)| *key == field) } else { None };
                let (value, limit) = if let Some((_, value)) = preformatted {
                    (Some(value), None)
                } else {
                    let (name, spec) = field.split_once(':').map_or((field, ""), |(name, spec)| (name, spec));
                    let value = if name.is_empty() {
                        let i = position;
                        position += 1;
                        args.iter().filter(|(key, _)| key.is_empty()).nth(i)
                    } else if let Ok(i) = name.parse::<usize>() {
                        args.iter().filter(|(key, _)| key.is_empty()).nth(i)
                    } else {
                        args.iter().find(|(key, _)| *key == name)
                    };
                    (value.map(|(_, value)| value), spec.strip_prefix('.').and_then(|digits| digits.parse::<usize>().ok()))
                };
                if let Some(value) = value {
                    match limit {
                        Some(limit) => result.extend(value.chars().take(limit)),
                        None => result.push_str(value),
                    }
                } else {
                    result.push('{');
                    result.push_str(field);
                    result.push('}');
                }
                rest = after;
                continue;
            }
            let Some(ch) = rest.chars().next() else { break };
            result.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::Labels;

    #[test]
    fn format_honors_zero_precision_for_plural_suppression() {
        let labels = Labels::new([
            ("Add {n} photo{} to “{}”", "将 {n} 张照片{:.0}添加到“{}”".to_owned()),
            ("Add “{keyword}” to {n} photo{s}", "将“{keyword}”添加到 {n} 张照片{s:.0}".to_owned()),
        ]);
        assert_eq!(
            labels.format("Add {n} photo{} to “{}”", &[("", "s".to_owned()), ("", "旅行".to_owned()), ("n", "4".to_owned())]),
            "将 4 张照片添加到“旅行”",
        );
        assert_eq!(
            labels.format("Add “{keyword}” to {n} photo{s}", &[("keyword", "人像".to_owned()), ("n", "3".to_owned()), ("s", "s".to_owned())]),
            "将“人像”添加到 3 张照片",
        );
    }

    #[test]
    fn format_keeps_preformatted_precision_arguments() {
        let labels = Labels::new([("{:.1} MB", "{:.1} Mo".to_owned())]);
        assert_eq!(labels.format("{:.1} MB", &[(":.1", "1.5".to_owned())]), "1.5 Mo");
    }
}
