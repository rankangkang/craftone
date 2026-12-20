//! Vectorscope host adapter: raster measurement conversion, texture upload and compatibility helpers.
//! Graticules, targets, skin tones, the settings menu and hover marker are drawn by workspace-ui.

use egui::{Color32, Vec2, vec2};
#[cfg(test)]
use egui::{Pos2, Rect, pos2};
use lightcraft_engine::pipeline::OutputSpace;
use lightcraft_raster::scope::{ScopeSpace, Vectorscope};
#[cfg(test)]
use lightcraft_workspace_api::scopes::VectorscopeOrientation as ApiOrientation;
use lightcraft_workspace_api::scopes::{ScopeSpaceId, VectorscopeData};
use lightcraft_workspace_runtime::scopes as scope_runtime;
use lightcraft_workspace_ui::scopes::{TraceTexture, vectorscope as view};

#[cfg(test)]
use crate::state::{TraceBrightness, VectorscopeOrientation, VectorscopeSettings};
use crate::theme::Tokens;
#[cfg(test)]
use lightcraft_raster::scope::chroma_in;

pub use view::is_dark;

/// Colour a vectorscope trace point using the standalone view's look.
pub fn trace_color(rgb: [u8; 3], space: &ScopeSpace, neutral: Color32, dark: bool, color: bool) -> [u8; 3] {
    view::trace_color(rgb, &super::api_raster_space(space), neutral, dark, color)
}

pub(super) fn api_data(scope: &Vectorscope) -> VectorscopeData<'_> {
    VectorscopeData { size: scope.size, counts: &scope.counts, sums: &scope.sums, total: scope.total, reach: scope.reach, extents: &scope.extents }
}

/// Render and cache the vectorscope texture for a measured frame.
pub(super) fn upload_trace(
    ctx: &egui::Context,
    key: u64,
    scope: &std::sync::Arc<Vectorscope>,
    t: &Tokens,
    set: crate::state::VectorscopeSettings,
    space: OutputSpace,
) -> Option<TraceTexture> {
    let id = egui::Id::unique("vectorscope-texture");
    let space_id = scope_runtime::space_id(space)?;
    let made_for = (key, t.text, t.inset, set.zoom, set.color, set.brightness, space_id);
    type MadeFor = (u64, Color32, Color32, u8, bool, crate::state::TraceBrightness, ScopeSpaceId);
    if let Some((k, tex, size)) = ctx.data(|d| d.get_temp::<(MadeFor, egui::TextureHandle, Vec2)>(id))
        && k == made_for
    {
        return Some(TraceTexture { id: tex.id(), size });
    }
    let look = view::Look {
        neutral: t.text,
        dark: is_dark(t.inset),
        color: set.color,
        brightness: super::api_brightness(set.brightness),
        space: scope_runtime::scope_space(space_id),
    };
    let image = view::density_image(&api_data(scope), look);
    let size = vec2(image.size[0] as f32, image.size[1] as f32);
    let tex = ctx.load_texture("vectorscope", image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, (made_for, tex.clone(), size)));
    Some(TraceTexture { id: tex.id(), size })
}

#[cfg(test)]
#[derive(Clone, Copy)]
struct Plot {
    inner: view::Plot,
}

#[cfg(test)]
impl Plot {
    fn new(rect: Rect, orientation: VectorscopeOrientation, space: &ScopeSpace) -> Self {
        let orientation = match orientation {
            VectorscopeOrientation::Standard => ApiOrientation::Standard,
            VectorscopeOrientation::RedRight => ApiOrientation::RedRight,
        };
        Self { inner: view::Plot::new(rect, orientation, &super::api_raster_space(space)) }
    }

    fn point(self, reach: f32, chroma: [f32; 2]) -> Pos2 {
        self.inner.point(reach, chroma)
    }

    fn density_mesh(self, texture: egui::TextureId) -> egui::epaint::Mesh {
        self.inner.density_mesh(texture)
    }
}

#[cfg(test)]
fn on_plot(plot: Rect, reach: f32, c: [f32; 2]) -> Pos2 {
    view::on_plot(plot, reach, c)
}

#[cfg(test)]
fn at_angle(plot: Plot, degrees: f32, radius: f32) -> Pos2 {
    view::at_angle(plot.inner, degrees, radius)
}

#[cfg(test)]
#[derive(Clone, Copy)]
struct Look {
    neutral: Color32,
    dark: bool,
    color: bool,
    brightness: TraceBrightness,
    space: ScopeSpace,
}

#[cfg(test)]
fn opacity(share: f32, brightness: TraceBrightness) -> f32 {
    view::opacity(share, super::api_brightness(brightness))
}

#[cfg(test)]
fn density_image(scope: &Vectorscope, look: Look) -> egui::ColorImage {
    let Look { neutral, dark, color, brightness, space } = look;
    let api = view::Look { neutral, dark, color, brightness: super::api_brightness(brightness), space: super::api_raster_space(&space) };
    view::density_image(&api_data(scope), api)
}

#[cfg(test)]
fn hue_color_at(degrees: f32) -> [f32; 3] {
    view::hue_color_at(degrees)
}

#[cfg(test)]
mod tests {
    use lightcraft_raster::scope::hue_degrees;

    use super::*;

    #[test]
    fn red_right_turns_the_points_marker_and_guides_together_in_every_space() {
        let rect = Rect::from_min_size(pos2(32.0, 76.0), vec2(200.0, 200.0));
        for space in crate::state::SCOPE_SPACES {
            let space = space.scope_space();
            let plot = Plot::new(rect, VectorscopeOrientation::RedRight, &space);
            let red = plot.point(Vectorscope::REACH, chroma_in([255, 0, 0], &space));
            assert!(red.x > rect.center().x && (red.y - rect.center().y).abs() < 0.01);
            // Locate a density cell through the texture's actual rotated mesh. Its marker
            // and its spoke must still coincide, even when the point is pinned to the rim.
            let mesh = plot.density_mesh(egui::TextureId::default());
            let vertex = |u, v| mesh.vertices.iter().find(|p| p.uv == pos2(u, v)).unwrap().pos;
            let origin = vertex(0.0, 0.0);
            for c in space.targets() {
                for zoom in VectorscopeSettings::ZOOMS {
                    let reach = Vectorscope::REACH / f32::from(zoom);
                    let [u, v] = Vectorscope::plot_position_within(c, reach);
                    let density = origin + (vertex(1.0, 0.0) - origin) * u + (vertex(0.0, 1.0) - origin) * v;
                    let marker = plot.point(reach, c);
                    let spoke = at_angle(plot, c[1].atan2(c[0]).to_degrees(), marker.distance(rect.center()));
                    assert!(marker.distance(density) < 0.01 && marker.distance(spoke) < 0.01);
                }
            }
        }
    }

    /// Each target sits where its own colour's pixels land, inside the rim.
    #[test]
    fn targets_sit_where_their_colors_land() {
        let plot = Rect::from_min_size(pos2(10.0, 20.0), vec2(200.0, 200.0));
        let img = lightcraft_raster::Rgba8::from_fn(1, 1, |_, _| [255, 0, 0, 255]);
        let scope = Vectorscope::of_srgb8(&img);
        let cell = scope.counts.iter().position(|&c| c > 0).unwrap_or(0);
        let n = scope.size as f32;
        let drawn = pos2(plot.left() + ((cell % scope.size) as f32 + 0.5) / n * 200.0, plot.top() + ((cell / scope.size) as f32 + 0.5) / n * 200.0);
        let target = on_plot(plot, Vectorscope::REACH, chroma_in([255, 0, 0], &ScopeSpace::SRGB));
        assert!(drawn.distance(target) < 2.0, "red's pixels at {drawn:?}, its target at {target:?}");
        assert!(target.distance(plot.center()) <= 100.0, "inside the rim");
    }

    /// The drawn points take their pixels' own colour, brighter than a dark pixel on a dark plot;
    /// the rim's colour at a target's angle is that target's hue; a photo with no pixels draws
    /// nothing.
    #[test]
    fn points_and_rim_take_their_own_hue() {
        let img = lightcraft_raster::Rgba8::from_fn(1, 1, |_, _| [90, 20, 20, 255]);
        let scope = Vectorscope::of_srgb8(&img);
        let cell = scope.counts.iter().position(|&c| c > 0).unwrap_or(0);
        for dark in [true, false] {
            let p = density_image(&scope, look(dark)).pixels[cell];
            assert!(p.r() > p.g() + 40 && p.r() > p.b() + 40, "{dark}: {p:?}");
            if dark {
                assert!(p.r() > 90, "lifted on a dark plot: {p:?}");
            }
        }
        for (rgb, main) in [([255, 0, 0], 0), ([0, 255, 0], 1), ([0, 0, 255], 2)] {
            let rim = hue_color_at(hue_degrees(chroma_in(rgb, &ScopeSpace::SRGB)).unwrap_or(0.0));
            assert!((0..3).all(|k| k == main || rim[main] > rim[k]), "{rgb:?}: {rim:?}");
        }
        let empty = Vectorscope::of_srgb8(&lightcraft_raster::Rgba8::from_fn(0, 0, |_, _| [0; 4]));
        assert!(density_image(&empty, look(true)).pixels.iter().all(|p| *p == Color32::TRANSPARENT));
    }

    fn look(dark: bool) -> Look {
        Look { neutral: Color32::WHITE, dark, color: true, brightness: TraceBrightness::Normal, space: ScopeSpace::SRGB }
    }

    /// With Color off every point takes the neutral tone; each Brightness draws every cell at least
    /// as strongly as the one below it, a sparse cell clearly more.
    #[test]
    fn color_and_brightness_change_how_points_show() {
        let img = lightcraft_raster::Rgba8::from_fn(1, 1, |_, _| [200, 40, 40, 255]);
        let scope = Vectorscope::of_srgb8(&img);
        let cell = scope.counts.iter().position(|&c| c > 0).unwrap_or(0);
        let mono = density_image(&scope, Look { color: false, ..look(true) }).pixels[cell];
        assert!(mono.r() == mono.g() && mono.g() == mono.b(), "{mono:?}");
        let sparse: Vec<f32> = TraceBrightness::ALL.iter().map(|&b| opacity(0.2, b)).collect();
        assert!(sparse.windows(2).all(|w| w[0] < w[1]), "{sparse:?}");
        for share in [0.0, 0.5, 1.0] {
            let at: Vec<f32> = TraceBrightness::ALL.iter().map(|&b| opacity(share, b)).collect();
            assert!(at.windows(2).all(|w| w[0] <= w[1]) && at.iter().all(|a| (0.0..=1.0).contains(a)), "{share}: {at:?}");
        }
    }
}
