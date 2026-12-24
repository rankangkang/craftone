//! Pixel readout colour conversion and `view.pixelValues` command mapping.
use lightcraft_engine::{
    Session,
    color::perceptual::{rgb_to_hsl, rgb_to_hsv, srgb_to_cielab},
};
use lightcraft_workspace_api::{
    PhotoRef,
    pixel_values::{PixelFormat, Readout, ReadoutText, Values, accessible},
    scopes::{ScopeSpace, ScopeSpaceId},
};
use serde_json::{Value, json};

/// `v` rounded to a whole number, without a minus on a zero.
fn whole(v: f32) -> f32 {
    v.round() + 0.0
}

/// A hue in whole degrees, 0..360.
fn degrees(h: f32) -> f32 {
    whole(h).rem_euclid(360.0)
}

/// The numeric readout values for `rgb`, encoded in `space`.
pub fn values_in(format: PixelFormat, rgb: [u8; 3], space: &ScopeSpace) -> Values {
    let shown = space.to_srgb8(rgb);
    let c = shown.map(|v| f32::from(v) / 255.0);
    let c_enc = rgb.map(|v| f32::from(v) / 255.0);
    let pct = |v: f32| whole(v * 100.0);
    match format {
        PixelFormat::Rgb => Values::Rgb { r: rgb[0], g: rgb[1], b: rgb[2] },
        PixelFormat::RgbPercent => {
            let [r, g, b] = c_enc.map(|v| v * 100.0);
            Values::RgbPercent { r, g, b }
        }
        PixelFormat::Hsl => {
            let [h, s, l] = rgb_to_hsl(c);
            Values::Hsl { h: degrees(h), s: pct(s), l: pct(l) }
        }
        PixelFormat::Hsb => {
            let [h, s, v] = rgb_to_hsv(c);
            Values::Hsb { h: degrees(h), s: pct(s), v: pct(v) }
        }
        PixelFormat::Lab => {
            let [l, a, b] = srgb_to_cielab(c);
            Values::Lab { l: whole(l), a: whole(a), b: whole(b) }
        }
    }
}

/// Format `rgb` (encoded in `space`) in `format`.
pub fn values_text(format: PixelFormat, rgb: [u8; 3], space: &ScopeSpace, text: &ReadoutText<'_>) -> String {
    values_in(format, rgb, space).format(text)
}

/// Build a full readout: values, swatch colour and accessible sentence.
pub fn readout(format: PixelFormat, rgb: [u8; 3], space: ScopeSpaceId, space_label: &str, text: &ReadoutText<'_>) -> Readout {
    let metrics = crate::scopes::scope_space(space);
    let values = values_text(format, rgb, &metrics, text);
    let swatch = metrics.to_srgb8(rgb);
    let accessible = accessible(&values, space, space_label, text);
    Readout { format, values, swatch, space, accessible }
}

/// Readout tied to the active photo: stale photo or library references are rejected.
pub fn readout_for(
    s: &Session,
    photo: PhotoRef,
    rgb: [u8; 3],
    frame_space: ScopeSpaceId,
    format: PixelFormat,
    space_label: &str,
    text: &ReadoutText<'_>,
) -> Result<Readout, String> {
    crate::scopes::validate_active(s, photo)?;
    Ok(readout(format, rgb, frame_space, space_label, text))
}

/// `view.pixelValues {show?, format?}`: no params toggles the strip; a format alone leaves it as
/// shown or hidden; a bad value changes nothing.
pub fn command(show: bool, format: PixelFormat, params: &Value) -> Result<(bool, PixelFormat, Value), String> {
    let show_param = match params.get("show") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(b)) => Some(*b),
        Some(other) => return Err(format!("view.pixelValues: `show` must be true or false, not {other}")),
    };
    let format_param = match params.get("format") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_str()
                .and_then(PixelFormat::parse)
                .ok_or_else(|| "view.pixelValues: `format` must be one of rgb, rgbPercent, hsl, hsb, lab".to_string())?,
        ),
    };
    let next_show = show_param.unwrap_or(if format_param.is_none() { !show } else { show });
    let next_format = format_param.unwrap_or(format);
    Ok((next_show, next_format, json!({"show": next_show, "format": next_format.id()})))
}

/// The registered `view.pixelValues` params for a format menu choice.
pub fn format_params(format: PixelFormat) -> Value {
    json!({"format": format.id()})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_format_converts_the_orange() {
        let orange = [230u8, 130, 30];
        let space = ScopeSpace::SRGB;
        assert_eq!(values_text(PixelFormat::Rgb, orange, &space, &ReadoutText::default()), "R 230  G 130  B 30");
        assert_eq!(values_text(PixelFormat::RgbPercent, orange, &space, &ReadoutText::default()), "R 90.2%  G 51.0%  B 11.8%");
        assert!(values_text(PixelFormat::Hsl, orange, &space, &ReadoutText::default()).starts_with("H 30\u{b0}"));
        assert!(values_text(PixelFormat::Lab, orange, &space, &ReadoutText::default()).starts_with("L "));
        let gray = values_text(PixelFormat::Lab, [128, 128, 128], &space, &ReadoutText::default());
        assert!(!gray.contains('-'), "{gray}");
    }
}
