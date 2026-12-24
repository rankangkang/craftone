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
                && let Some((name, after)) = tail.split_once('}')
            {
                let value = if name.is_empty() {
                    let i = position;
                    position += 1;
                    args.iter().filter(|(key, _)| key.is_empty()).nth(i)
                } else if let Ok(i) = name.parse::<usize>() {
                    args.iter().filter(|(key, _)| key.is_empty()).nth(i)
                } else {
                    args.iter().find(|(key, _)| *key == name)
                };
                if let Some((_, value)) = value {
                    result.push_str(value)
                } else {
                    result.push('{');
                    result.push_str(name);
                    result.push('}')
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
