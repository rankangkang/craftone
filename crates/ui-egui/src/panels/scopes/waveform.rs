//! Waveform host adapter: raster measurement conversion, texture upload and compatibility helpers.
//! Graticules, clipping marks, the settings menu and hover marker are drawn by workspace-ui.

use std::sync::Arc;

use egui::{Color32, vec2};
use lightcraft_engine::pipeline::OutputSpace;
use lightcraft_raster::scope::{ColumnGrid, Waveform};
use lightcraft_workspace_api::scopes::{ColumnGridData, ScopeSpaceId, WaveformData};
use lightcraft_workspace_runtime::scopes as scope_runtime;
#[cfg(test)]
use lightcraft_workspace_ui::labels::Labels;
use lightcraft_workspace_ui::scopes::{TraceTexture, waveform as view};

use crate::theme::Tokens;

#[cfg(test)]
use crate::state::{WaveformChannels, WaveformSettings};
#[cfg(test)]
use lightcraft_raster::scope::ScopeSpace;

fn grid_data(grid: &ColumnGrid) -> ColumnGridData<'_> {
    ColumnGridData {
        columns: grid.columns,
        levels: grid.levels,
        counts: &grid.counts,
        column_pixels: &grid.column_pixels,
        total: grid.total,
        clipped_high: grid.clipped_high,
        clipped_low: grid.clipped_low,
        high_columns: &grid.high_columns,
        low_columns: &grid.low_columns,
    }
}

pub(super) fn api_data(scope: &Waveform) -> WaveformData<'_> {
    WaveformData {
        luma: grid_data(&scope.luma),
        sums: &scope.sums,
        red: grid_data(&scope.red),
        green: grid_data(&scope.green),
        blue: grid_data(&scope.blue),
    }
}

fn channel_tones(t: &Tokens) -> [Color32; 3] {
    [t.scope_red, t.scope_green, t.scope_blue]
}

fn plot_ink(t: &Tokens) -> Color32 {
    t.scope_grid.lerp_to_gamma(Color32::WHITE, 0.5)
}

/// Render and cache the waveform texture for a measured frame at the plot's physical resolution.
pub(super) fn upload_trace(
    ctx: &egui::Context,
    key: u64,
    scope: &Arc<Waveform>,
    size: [usize; 2],
    t: &Tokens,
    set: crate::state::WaveformSettings,
    space: OutputSpace,
) -> Option<TraceTexture> {
    let id = egui::Id::unique("waveform-texture");
    let space_id = scope_runtime::space_id(space)?;
    let tones = channel_tones(t);
    let made_for = (key, size, plot_ink(t), t.scope_plot, set.color, set.gain_factor().to_bits(), set.channels, tones, space_id);
    type MadeFor = (u64, [usize; 2], Color32, Color32, bool, u32, crate::state::WaveformChannels, [Color32; 3], ScopeSpaceId);
    if let Some((k, tex)) = ctx.data(|d| d.get_temp::<(MadeFor, egui::TextureHandle)>(id))
        && k == made_for
    {
        return Some(TraceTexture { id: tex.id(), size: vec2(size[0] as f32, size[1] as f32) });
    }
    let look = view::Look {
        neutral: plot_ink(t),
        dark: super::vectorscope::is_dark(t.scope_plot),
        color: set.color,
        gain: set.gain_factor(),
        channels: super::api_channels(set.channels),
        tones,
        space: scope_runtime::scope_space(space_id),
    };
    let tex = ctx.load_texture("waveform", view::density_image(&api_data(scope), size, look), egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, (made_for, tex.clone())));
    Some(TraceTexture { id: tex.id(), size: vec2(size[0] as f32, size[1] as f32) })
}

#[cfg(test)]
#[derive(Clone, Copy)]
struct Look {
    neutral: Color32,
    dark: bool,
    color: bool,
    gain: f32,
    channels: WaveformChannels,
    tones: [Color32; 3],
    space: ScopeSpace,
}

#[cfg(test)]
fn opacity(density: f32, gain: f32) -> f32 {
    view::opacity(density, gain)
}

#[cfg(test)]
fn density_image(scope: &Waveform, size: [usize; 2], look: Look) -> egui::ColorImage {
    let Look { neutral, dark, color, gain, channels, tones, space } = look;
    let api = view::Look { neutral, dark, color, gain, channels: super::api_channels(channels), tones, space: super::api_raster_space(&space) };
    view::density_image(&api_data(scope), size, api)
}

#[cfg(test)]
fn clipped_note(scope: &Waveform, mode: WaveformChannels) -> Option<String> {
    view::clipped_note(&api_data(scope), super::api_channels(mode), &Labels::default())
}

#[cfg(test)]
mod tests {
    use lightcraft_raster::Rgba8;

    use super::*;

    fn look(gain: f32) -> Look {
        Look {
            neutral: Color32::WHITE,
            dark: true,
            color: true,
            gain,
            channels: WaveformChannels::Luma,
            tones: [Color32::from_rgb(255, 70, 56), Color32::from_rgb(52, 224, 84), Color32::from_rgb(60, 96, 255)],
            space: ScopeSpace::SRGB,
        }
    }

    /// The rows (from the top) of `image`'s lit cells.
    fn lit(image: &egui::ColorImage) -> Vec<usize> {
        let [w, _] = image.size;
        (0..image.pixels.len()).filter(|&i| image.pixels[i].a() > 0).map(|i| i / w).collect()
    }

    /// A higher gain draws a sparse cell at least as strongly; the busiest cell is drawn at about full strength at
    /// every gain, and an empty cell not at all.
    #[test]
    fn gain_lifts_the_sparse_cells() {
        for g in WaveformSettings::GAINS {
            assert!(opacity(1.0, g) > 0.9, "{g}");
            assert_eq!(opacity(0.0, g), 0.0, "{g}");
        }
        let sparse: Vec<f32> = WaveformSettings::GAINS.iter().map(|&g| opacity(0.1, g)).collect();
        assert!(sparse.windows(2).all(|w| w[0] < w[1]), "{sparse:?}");
    }

    /// The points take their pixels' own colour (a colourful one stays that hue), or the neutral tone with
    /// Color off, and a point sits in the row of its brightness: lower rows for darker pixels.
    #[test]
    fn points_take_their_color_and_sit_at_their_brightness() {
        let img = Rgba8::from_fn(2, 4, |x, _| if x == 0 { [200, 30, 30, 255] } else { [20, 20, 20, 255] });
        let scope = Waveform::of_srgb8(&img);
        let image = density_image(&scope, [scope.luma.columns, scope.luma.levels], look(1.0));
        let row_of = |col: usize| (0..scope.luma.levels).find(|&r| scope.luma.counts[r * scope.luma.columns + col] > 0).unwrap_or(0);
        assert!(row_of(1) > row_of(0), "the darker column is lower");
        let red = image.pixels[row_of(0) * scope.luma.columns];
        assert!(red.r() > red.g() + 40 && red.r() > red.b() + 40, "{red:?}");
        let mono =
            density_image(&scope, [scope.luma.columns, scope.luma.levels], Look { color: false, ..look(1.0) }).pixels[row_of(0) * scope.luma.columns];
        assert!(mono.r() == mono.g() && mono.g() == mono.b(), "{mono:?}");
        let empty = Waveform::of_srgb8(&Rgba8::from_fn(0, 0, |_, _| [0; 4]));
        assert!(density_image(&empty, [1, 1], look(1.0)).pixels.is_empty());
    }

    /// Binning the image into fewer rows never loses a thin trace: a flat grey is one row per column in the
    /// scope, and still shows clearly in every column however short the output.
    #[test]
    fn binning_keeps_a_thin_trace() {
        let img = Rgba8::from_fn(64, 8, |_, _| [128, 128, 128, 255]);
        let scope = Waveform::of_srgb8(&img);
        let image = density_image(&scope, [scope.luma.columns, 40], look(1.0));
        let [w, h] = image.size;
        assert!((0..w).all(|x| (0..h).any(|y| image.pixels[y * w + x].a() > 128)), "every column keeps its trace");
    }

    /// The clipped note appears only when something is clipped, and says both shares.
    #[test]
    fn the_note_says_what_is_clipped() {
        let clean = Waveform::of_srgb8(&Rgba8::from_fn(4, 1, |_, _| [100, 100, 100, 255]));
        assert_eq!(clipped_note(&clean, WaveformChannels::Luma), None);
        let blown = Waveform::of_srgb8(&Rgba8::from_fn(4, 1, |x, _| if x < 1 { [255, 255, 255, 255] } else { [100, 100, 100, 255] }));
        let note = clipped_note(&blown, WaveformChannels::Luma).unwrap_or_default();
        assert!(!note.is_empty(), "the blown note says something");
        // one clipped pixel in thousands still reads as some, not as none
        let speck = Waveform::of_srgb8(&Rgba8::from_fn(100, 30, |x, y| if (x, y) == (0, 0) { [255, 255, 255, 255] } else { [100, 100, 100, 255] }));
        let speck_note = clipped_note(&speck, WaveformChannels::Luma).unwrap_or_default();
        assert_ne!(speck_note, note, "a speck reads differently from a quarter");
        assert!(!speck_note.contains("Clipped: 0.0"), "{speck_note}");
        assert!(speck_note.contains("<0.1"), "{speck_note}");
    }

    /// In RGB the channels add: a neutral grey comes out nearly colourless, a red-only photo clearly red.
    #[test]
    fn rgb_adds_the_channels() {
        let draw = |px: [u8; 4]| {
            let scope = Waveform::of_srgb8(&Rgba8::from_fn(4, 4, |_, _| px));
            let look = Look { channels: WaveformChannels::Rgb, ..look(1.0) };
            let image = density_image(&scope, [scope.luma.columns, scope.luma.levels], look);
            // (the reddest cell: premultiplied colours add when blended)
            image.pixels.iter().copied().max_by_key(|p| p.r()).unwrap_or_default()
        };
        let grey = draw([128, 128, 128, 255]);
        let (hi, lo) = (grey.r().max(grey.g()).max(grey.b()), grey.r().min(grey.g()).min(grey.b()));
        assert!(hi > 0 && (hi - lo) * 5 < hi, "a grey is near neutral: {grey:?}");
        let red = draw([200, 0, 0, 255]);
        assert!(red.r() > red.g() + 60 && red.r() > red.b() + 60, "a red-only photo is red: {red:?}");
    }

    /// A single channel draws only its own values: pure red has Green at 0 %, the bottom row, and Red high up.
    #[test]
    fn a_single_channel_sits_at_its_own_value() {
        let scope = Waveform::of_srgb8(&Rgba8::from_fn(4, 4, |_, _| [200, 0, 0, 255]));
        let size = [scope.luma.columns, scope.luma.levels];
        let green = density_image(&scope, size, Look { channels: WaveformChannels::Green, ..look(1.0) });
        let rows = lit(&green);
        assert!(!rows.is_empty() && rows.iter().all(|&r| r == size[1] - 1), "green is only in the bottom row: {rows:?}");
        let red = density_image(&scope, size, Look { channels: WaveformChannels::Red, ..look(1.0) });
        assert!(lit(&red).iter().all(|&r| r < size[1] / 2), "red is in the upper half");
    }

    /// In a channel mode the note names that channel's own clipping; in RGB only the channels that clip.
    #[test]
    fn the_note_follows_the_channels() {
        let img = Waveform::of_srgb8(&Rgba8::from_fn(4, 1, |_, _| [255, 100, 100, 255]));
        assert_eq!(clipped_note(&img, WaveformChannels::Green), None, "green does not clip");
        let red = clipped_note(&img, WaveformChannels::Red).unwrap_or_default();
        assert!(red.contains("high") && !red.contains("low"), "only the end that clips: {red}");
        let rgb = clipped_note(&img, WaveformChannels::Rgb).unwrap_or_default();
        assert!(rgb.contains("Red") && !rgb.contains("Green") && !rgb.contains("Blue"), "{rgb}");
        assert_eq!(clipped_note(&img, WaveformChannels::Luma), None, "luma clips only with all three");
    }
}
