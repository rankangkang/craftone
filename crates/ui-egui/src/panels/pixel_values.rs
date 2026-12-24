//! Host adapter for the pixel-values strip under the histogram.
//!
//! The strip's layout, format menu, swatch and colour-space line live in
//! `lightcraft-workspace-ui`; colour conversion and command mapping live in
//! `lightcraft-workspace-runtime`. This module reads the hovered frame colour and routes choices.

use std::sync::Arc;

use lightcraft_catalog::PhotoId;
#[cfg(test)]
use lightcraft_raster::scope::ScopeSpace;
use lightcraft_workspace_api::{
    PhotoRef,
    pixel_values::{PixelFormat as ApiPixelFormat, ReadoutText},
    scopes::ScopeSpaceId,
};
use lightcraft_workspace_runtime::{pixel_values as pixel_runtime, scopes as scope_runtime};
use lightcraft_workspace_ui::{labels::Labels, pixel_values as pixel_view};

use crate::LightcraftApp;
use crate::state::PixelFormat;

pub(crate) fn api_format(format: PixelFormat) -> ApiPixelFormat {
    match format {
        PixelFormat::Rgb => ApiPixelFormat::Rgb,
        PixelFormat::RgbPercent => ApiPixelFormat::RgbPercent,
        PixelFormat::Hsl => ApiPixelFormat::Hsl,
        PixelFormat::Hsb => ApiPixelFormat::Hsb,
        PixelFormat::Lab => ApiPixelFormat::Lab,
    }
}

pub(crate) fn state_format(format: ApiPixelFormat) -> PixelFormat {
    match format {
        ApiPixelFormat::Rgb => PixelFormat::Rgb,
        ApiPixelFormat::RgbPercent => PixelFormat::RgbPercent,
        ApiPixelFormat::Hsl => PixelFormat::Hsl,
        ApiPixelFormat::Hsb => PixelFormat::Hsb,
        ApiPixelFormat::Lab => PixelFormat::Lab,
    }
}

fn readout_text() -> ReadoutText<'static> {
    ReadoutText {
        rgb: crate::i18n::tr("R {r}  G {g}  B {b}"),
        rgb_percent: crate::i18n::tr("R {r:.1}%  G {g:.1}%  B {b:.1}%"),
        hsl: crate::i18n::tr("H {h:.0}°  S {s:.0}%  L {l:.0}%"),
        hsb: crate::i18n::tr("H {h:.0}°  S {s:.0}%  B {v:.0}%"),
        lab: crate::i18n::tr("L {l:.0}  a {a:.0}  b {b:.0}"),
        in_space: crate::i18n::tr("{values} in {space}"),
    }
}

fn words(ctx: &egui::Context) -> Arc<Labels> {
    type Cached = (crate::i18n::Locale, Arc<Labels>);
    let language = crate::i18n::language();
    let id = egui::Id::unique("workspace-pixel-values-words");
    if let Some((_, text)) = ctx.data(|data| data.get_temp::<Cached>(id)).filter(|(old, _)| *old == language) {
        return text;
    }
    let text = Arc::new(Labels::new(pixel_view::KEYS.iter().map(|key| (*key, crate::i18n::tr(key).to_owned()))));
    ctx.data_mut(|data| data.insert_temp(id, (language, text.clone())));
    text
}

pub(crate) fn show(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let color = crate::panels::scopes::hovered_color(app, ui.ctx(), id);
    let format = api_format(app.ui.pixel_format);
    let chosen_space = scope_runtime::space_id(app.ui.scope_space).unwrap_or(ScopeSpaceId::Srgb);
    let patterns = readout_text();
    let readout = color.and_then(|(rgb, of)| {
        let space = scope_runtime::space_id(of)?;
        Some(pixel_runtime::readout(format, rgb, space, crate::i18n::tr(of.label()), &patterns))
    });
    let photo = PhotoRef { library: app.runtime().library_generation(), id: id.0 };
    let text = words(ui.ctx());
    let output = pixel_view::show(ui, &pixel_view::Model { photo, format, chosen_space, readout: readout.as_ref() }, &text);
    if let Some(picked) = output.format {
        let _ = app.run("view.pixelValues", pixel_runtime::format_params(picked));
    }
}

/// `rgb` (0..255, encoded in `space`) written in `format`: RGB as it is encoded, the rest of the colour as sRGB
/// shows it.
#[cfg(test)]
pub(crate) fn values_in(format: PixelFormat, rgb: [u8; 3], space: &ScopeSpace) -> String {
    let space = crate::panels::scopes::api_raster_space(space);
    pixel_runtime::values_text(api_format(format), rgb, &space, &ReadoutText::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(format: PixelFormat, rgb: [u8; 3]) -> String {
        values_in(format, rgb, &ScopeSpace::SRGB)
    }

    /// The numbers in a readout, in order.
    fn numbers(s: &str) -> Vec<f32> {
        s.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).filter_map(|w| w.parse().ok()).collect()
    }

    /// Each format writes the colour its own way: a warm orange reads as its channels, as their share
    /// of 255, as a hue near 30°, and with positive Lab a and b.
    #[test]
    fn each_format_writes_the_color() {
        let orange = [230u8, 130, 30];
        assert_eq!(numbers(&values(PixelFormat::Rgb, orange)), orange.map(f32::from));
        let percent = numbers(&values(PixelFormat::RgbPercent, orange));
        assert!(percent.iter().zip(orange).all(|(p, c)| (p - f32::from(c) / 2.55).abs() < 0.1), "{percent:?}");
        for f in [PixelFormat::Hsl, PixelFormat::Hsb] {
            let hue = numbers(&values(f, orange))[0];
            assert!((hue - 30.0).abs() <= 1.0, "{f:?}: {hue}");
        }
        let lab = numbers(&values(PixelFormat::Lab, orange));
        assert!(lab[1] > 0.0 && lab[2] > 0.0, "{lab:?}");
    }

    /// A gray reads no saturation and Lab a and b of 0, not "-0"; a red a hair short of 360° reads 0°.
    #[test]
    fn grays_and_reds_read_as_zero() {
        let gray = values(PixelFormat::Lab, [128, 128, 128]);
        assert!(!gray.contains('-') && numbers(&gray)[1..] == [0.0, 0.0], "{gray}");
        assert_eq!(numbers(&values(PixelFormat::Hsl, [128, 128, 128]))[1], 0.0, "a gray has no saturation");
        for f in [PixelFormat::Hsl, PixelFormat::Hsb] {
            let hue = numbers(&values(f, [255, 0, 1]))[0];
            assert!(hue < 1.0, "{f:?}: {hue}");
        }
    }
}
