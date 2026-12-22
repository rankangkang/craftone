//! UI locale identities, endonyms and lenient BCP-47 matching.
//!
//! Message catalogs, serde and formatting stay with the host; this module only owns the
//! standard-library locale metadata and lookup rules.

/// A UI language. The source language is English; every other variant has a translation catalog
/// in the host.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Locale {
    #[default]
    En,
    ZhHans,
    ZhHant,
    Ja,
    PtBr,
    Es,
    De,
    Ru,
    Fr,
    Uk,
    Pl,
    Cs,
    It,
    Ka,
    Sv,
    Fi,
    Id,
    Vi,
}

impl Locale {
    /// Every language, in menu order (the source language first).
    pub const ALL: &'static [Self] = &[
        Self::En,
        Self::ZhHans,
        Self::ZhHant,
        Self::Ja,
        Self::PtBr,
        Self::Es,
        Self::De,
        Self::Ru,
        Self::Fr,
        Self::Uk,
        Self::Pl,
        Self::Cs,
        Self::It,
        Self::Ka,
        Self::Sv,
        Self::Fi,
        Self::Id,
        Self::Vi,
    ];

    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::ZhHans => "zh-hans",
            Self::ZhHant => "zh-hant",
            Self::Ja => "ja",
            Self::PtBr => "pt-br",
            Self::Es => "es",
            Self::De => "de",
            Self::Ru => "ru",
            Self::Fr => "fr",
            Self::Uk => "uk",
            Self::Pl => "pl",
            Self::Cs => "cs",
            Self::It => "it",
            Self::Ka => "ka",
            Self::Sv => "sv",
            Self::Fi => "fi",
            Self::Id => "id",
            Self::Vi => "vi",
        }
    }

    /// The language's own name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::ZhHans => "简体中文",
            Self::ZhHant => "繁體中文（台灣）",
            Self::Ja => "日本語",
            Self::PtBr => "Português (Brasil)",
            Self::Es => "Español",
            Self::De => "Deutsch",
            Self::Ru => "Русский",
            Self::Fr => "Français",
            Self::Uk => "Українська",
            Self::Pl => "Polski",
            Self::Cs => "Čeština",
            Self::It => "Italiano",
            Self::Ka => "ქართული",
            Self::Sv => "Svenska",
            Self::Fi => "Suomi",
            Self::Id => "Bahasa Indonesia",
            Self::Vi => "Tiếng Việt",
        }
    }

    /// The ISO 15924 script this language is written in.
    pub const fn script(self) -> &'static str {
        match self {
            Self::En | Self::PtBr | Self::Es | Self::De | Self::Fr | Self::Pl | Self::Cs | Self::It | Self::Sv | Self::Fi | Self::Id | Self::Vi => {
                "Latn"
            }
            Self::ZhHans => "Hans",
            Self::ZhHant => "Hant",
            Self::Ja => "Jpan",
            Self::Ru | Self::Uk => "Cyrl",
            Self::Ka => "Geor",
        }
    }

    pub fn parse(code: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|language| language.code() == code)
    }

    /// Lenient lookup: `zh`, `zh-CN`, `zh_Hans`, `en-US`, `ja_JP.UTF-8`… all reach a shipped
    /// language. A region or script the table does not ship falls back to the language itself.
    pub fn parse_tag(tag: &str) -> Option<Self> {
        let tag = tag.split(['.', '@']).next().unwrap_or(tag).replace('_', "-");
        let lower = tag.to_ascii_lowercase();
        if let Some(exact) = Self::ALL.iter().find(|language| language.code().eq_ignore_ascii_case(&lower)) {
            return Some(*exact);
        }
        let mut parts = lower.split('-');
        let language = parts.next()?;
        let script = parts.next().and_then(|part| match part {
            "hans" | "cn" | "sg" => Some("Hans"),
            "hant" | "tw" | "hk" | "mo" => Some("Hant"),
            _ => None,
        });
        Self::ALL.iter().copied().find(|candidate| {
            let base = candidate.code().split('-').next().unwrap_or_default();
            base == language && script.is_none_or(|script| candidate.script() == script)
        })
    }

    /// Languages in picker order: English first, then names alphabetically with Latin accents folded.
    pub fn for_picker() -> Vec<Self> {
        let mut rest: Vec<Self> = Self::ALL.iter().copied().filter(|locale| *locale != Self::En).collect();
        rest.sort_by_cached_key(|locale| name_sort_key(locale.name()));
        std::iter::once(Self::En).chain(rest).collect()
    }
}

/// `name` lowercased with the Latin accents that occur in language names folded away.
pub fn name_sort_key(name: &str) -> String {
    name.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
            'ç' | 'ć' | 'č' => 'c',
            'è'..='ë' | 'ē' | 'ě' | 'ę' | 'ế' | 'ệ' => 'e',
            'ì'..='ï' | 'ī' => 'i',
            'ñ' | 'ń' | 'ň' => 'n',
            'ò'..='ö' | 'ø' | 'ő' => 'o',
            'ś' | 'š' => 's',
            'ù'..='ü' | 'ū' | 'ů' | 'ű' => 'u',
            'ý' | 'ÿ' => 'y',
            'ź' | 'ż' | 'ž' => 'z',
            c => c,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regional_tags_pick_the_shipped_script_variant() {
        assert_eq!(Locale::parse_tag("zh_TW.UTF-8"), Some(Locale::ZhHant));
        assert_eq!(Locale::parse_tag("zh-Hans-SG"), Some(Locale::ZhHans));
        assert_eq!(Locale::parse_tag("pt"), Some(Locale::PtBr));
        assert_eq!(Locale::parse_tag("xx-CN"), None);
    }

    #[test]
    fn picker_order_starts_with_source_and_folds_latin_accents() {
        let order = Locale::for_picker();
        assert_eq!(order.first(), Some(&Locale::En));
        let keys: Vec<String> = order[1..].iter().map(|locale| name_sort_key(locale.name())).collect();
        assert!(keys.windows(2).all(|pair| pair[0] <= pair[1]), "{keys:?}");
        assert!(order.iter().position(|locale| *locale == Locale::Cs) < order.iter().position(|locale| *locale == Locale::De));
    }
}
