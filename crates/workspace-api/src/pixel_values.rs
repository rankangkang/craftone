//! Pixel-value formats, display patterns and formatted readouts.
use crate::scopes::ScopeSpaceId;

/// How the pixel readout writes a colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PixelFormat {
    /// 0..255 per channel.
    #[default]
    Rgb,
    /// 0..100 % per channel.
    RgbPercent,
    /// Hue, saturation, lightness.
    Hsl,
    /// Hue, saturation, brightness.
    Hsb,
    /// CIE L*a*b* (D65).
    Lab,
}

impl PixelFormat {
    pub const ALL: [Self; 5] = [Self::Rgb, Self::RgbPercent, Self::Hsl, Self::Hsb, Self::Lab];

    /// The camelCase id automation uses.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Rgb => "rgb",
            Self::RgbPercent => "rgbPercent",
            Self::Hsl => "hsl",
            Self::Hsb => "hsb",
            Self::Lab => "lab",
        }
    }

    /// The English menu label, also the key of its translation.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Rgb => "RGB",
            Self::RgbPercent => "RGB %",
            Self::Hsl => "HSL",
            Self::Hsb => "HSB",
            Self::Lab => "Lab",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|format| format.id() == s)
    }
}

/// The translated format strings for the readout. Placeholders match the English defaults:
/// `{r}`, `{g}`, `{b}`, `{g:.1}`, `{h:.0}`, `{values}`, `{space}`.
#[derive(Clone, Copy, Debug)]
pub struct ReadoutText<'a> {
    pub rgb: &'a str,
    pub rgb_percent: &'a str,
    pub hsl: &'a str,
    pub hsb: &'a str,
    pub lab: &'a str,
    pub in_space: &'a str,
}

impl Default for ReadoutText<'static> {
    fn default() -> Self {
        Self {
            rgb: "R {r}  G {g}  B {b}",
            rgb_percent: "R {r:.1}%  G {g:.1}%  B {b:.1}%",
            hsl: "H {h:.0}\u{b0}  S {s:.0}%  L {l:.0}%",
            hsb: "H {h:.0}\u{b0}  S {s:.0}%  B {v:.0}%",
            lab: "L {l:.0}  a {a:.0}  b {b:.0}",
            in_space: "{values} in {space}",
        }
    }
}

/// The numeric parts of one readout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Values {
    Rgb { r: u8, g: u8, b: u8 },
    RgbPercent { r: f32, g: f32, b: f32 },
    Hsl { h: f32, s: f32, l: f32 },
    Hsb { h: f32, s: f32, v: f32 },
    Lab { l: f32, a: f32, b: f32 },
}

#[derive(Clone, Copy)]
enum Num {
    Int(u8),
    Float(f32),
}

fn substitute(pattern: &str, pairs: &[(&str, Num)]) -> String {
    let mut out = String::with_capacity(pattern.len() + 8);
    let mut rest = pattern;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let tail = &rest[start + 1..];
        let Some(end) = tail.find('}') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let token = &tail[..end];
        let (name, spec) = token.split_once(':').unwrap_or((token, ""));
        let Some((_, value)) = pairs.iter().find(|(key, _)| *key == name) else {
            out.push('{');
            out.push_str(token);
            out.push('}');
            rest = &tail[end + 1..];
            continue;
        };
        match (value, spec) {
            (Num::Int(v), "") => out.push_str(&v.to_string()),
            (Num::Int(v), _) => out.push_str(&format_number(f32::from(*v), spec)),
            (Num::Float(v), spec) => out.push_str(&format_number(*v, spec)),
        }
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    out
}

fn format_number(v: f32, spec: &str) -> String {
    let precision = spec.strip_prefix('.').and_then(|p| p.parse::<usize>().ok());
    match precision {
        Some(n) => format!("{v:.n$}"),
        None => {
            if v.fract() == 0.0 {
                format!("{v:.0}")
            } else {
                v.to_string()
            }
        }
    }
}

impl Values {
    /// Write these values with `text`'s translated patterns.
    pub fn format(self, text: &ReadoutText<'_>) -> String {
        match self {
            Self::Rgb { r, g, b } => substitute(text.rgb, &[("r", Num::Int(r)), ("g", Num::Int(g)), ("b", Num::Int(b))]),
            Self::RgbPercent { r, g, b } => substitute(text.rgb_percent, &[("r", Num::Float(r)), ("g", Num::Float(g)), ("b", Num::Float(b))]),
            Self::Hsl { h, s, l } => substitute(text.hsl, &[("h", Num::Float(h)), ("s", Num::Float(s)), ("l", Num::Float(l))]),
            Self::Hsb { h, s, v } => substitute(text.hsb, &[("h", Num::Float(h)), ("s", Num::Float(s)), ("v", Num::Float(v))]),
            Self::Lab { l, a, b } => substitute(text.lab, &[("l", Num::Float(l)), ("a", Num::Float(a)), ("b", Num::Float(b))]),
        }
    }
}

/// A formatted pixel readout: values, swatch colour and accessible text.
#[derive(Clone, Debug, PartialEq)]
pub struct Readout {
    pub format: PixelFormat,
    pub values: String,
    /// The swatch colour as sRGB 8-bit.
    pub swatch: [u8; 3],
    /// The colour space the values were encoded in.
    pub space: ScopeSpaceId,
    /// The full values sentence for screen readers.
    pub accessible: String,
}

/// Combine `values` with the space name when the readout isn't sRGB.
pub fn accessible(values: &str, space: ScopeSpaceId, space_label: &str, text: &ReadoutText<'_>) -> String {
    if space == ScopeSpaceId::Srgb {
        return values.to_owned();
    }
    text.in_space.replace("{values}", values).replace("{space}", space_label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_follow_the_translated_pattern() {
        let text = ReadoutText::default();
        let values = Values::RgbPercent { r: 50.0, g: 25.5, b: 0.0 };
        assert_eq!(values.format(&text), "R 50.0%  G 25.5%  B 0.0%");
        let hsl = Values::Hsl { h: 30.0, s: 50.0, l: 25.0 };
        assert_eq!(hsl.format(&text), "H 30\u{b0}  S 50%  L 25%");
        assert_eq!(
            accessible("R 1  G 2  B 3", ScopeSpaceId::AdobeRgb, "Adobe RGB (1998) compatible", &text),
            "R 1  G 2  B 3 in Adobe RGB (1998) compatible"
        );
    }
}
