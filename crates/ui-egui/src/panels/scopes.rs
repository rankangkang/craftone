//! Host adapter for the scopes under the Edit panel's histogram (Window ▸ Vectorscope, Waveform).
//!
//! The tab strip, headers, settings menus, graticules, hover markers and trace geometry live in
//! `lightcraft-workspace-ui`; scope command mapping and colour-space models live in
//! `lightcraft-workspace-runtime` and `lightcraft-workspace-api`. This module keeps the render slot,
//! raster measurement, texture upload and the host compatibility surface.

use std::sync::Arc;

use egui::{Pos2, Rect};
use lightcraft_catalog::PhotoId;
use lightcraft_engine::pipeline::OutputSpace;
use lightcraft_workspace_api::{
    PhotoRef,
    scopes::{
        ScopeKind, ScopeSettings, ScopeSpace, ScopeSpaceId, ScopeStack as ApiScopeStack, TraceBrightness as ApiTraceBrightness,
        VectorscopeOrientation as ApiOrientation, VectorscopeSettings as ApiVectorscopeSettings, WaveformChannels as ApiChannels,
        WaveformSettings as ApiWaveformSettings,
    },
};
use lightcraft_workspace_runtime::scopes as scope_runtime;
use lightcraft_workspace_ui::{labels::Labels, scopes as scope_view};
use serde_json::{Value, json};

use crate::LightcraftApp;
use crate::render::{ScopeFrame, ScopeMeasurement, Slot};
use crate::state::{BeforeAfter, Scope, UiState};

pub mod vectorscope;
pub mod waveform;

/// One scope the user can show: the table [`SCOPES`] drives the Window menu's check marks and the histogram's
/// right-click menu, so the two cannot drift.
#[doc(hidden)]
pub struct ScopeRow {
    pub scope: Scope,
    /// The toggling command (it takes no params to toggle).
    pub command: &'static str,
    /// The English label, also the key of its translation.
    pub label: &'static str,
    /// The automation id of its row in the histogram's menu.
    pub widget: &'static str,
    /// What the menu announces after the scope is shown, and after it is hidden.
    pub shown_message: &'static str,
    pub hidden_message: &'static str,
    /// What the tabs announce when this scope comes to the front.
    pub front_message: &'static str,
    /// The automation id of its tab.
    pub tab_widget: &'static str,
}

const fn host_row(row: lightcraft_workspace_api::scopes::ScopeRow) -> ScopeRow {
    ScopeRow {
        scope: match row.kind {
            ScopeKind::Vectorscope => Scope::Vectorscope,
            ScopeKind::Waveform => Scope::Waveform,
        },
        command: row.command,
        label: row.label,
        widget: row.widget,
        shown_message: row.shown_message,
        hidden_message: row.hidden_message,
        front_message: row.front_message,
        tab_widget: row.tab_widget,
    }
}

#[doc(hidden)]
pub const SCOPES: [ScopeRow; 2] = [host_row(lightcraft_workspace_api::scopes::SCOPES[0]), host_row(lightcraft_workspace_api::scopes::SCOPES[1])];

/// Whether `scope` is on (a tab under the histogram, or the one plot).
pub(crate) fn shown(ui: &UiState, scope: Scope) -> bool {
    ui.scopes.is_on(scope)
}

fn row_of(scope: Scope) -> &'static ScopeRow {
    SCOPES.iter().find(|row| row.scope == scope).unwrap_or(&SCOPES[0])
}

pub(crate) fn kind_of(scope: Scope) -> ScopeKind {
    match scope {
        Scope::Vectorscope => ScopeKind::Vectorscope,
        Scope::Waveform => ScopeKind::Waveform,
    }
}

pub(crate) fn scope_of(kind: ScopeKind) -> Scope {
    match kind {
        ScopeKind::Vectorscope => Scope::Vectorscope,
        ScopeKind::Waveform => Scope::Waveform,
    }
}

/// The English label of `scope`, the key of its translation.
pub(crate) fn label_of(scope: Scope) -> &'static str {
    row_of(scope).label
}

/// Whether the toggling command `command` of a scope has its scope shown, `None` for any other command.
pub(crate) fn command_checked(ui: &UiState, command: &str) -> Option<bool> {
    SCOPES.iter().find(|row| row.command == command).map(|row| shown(ui, row.scope))
}

/// The long edge of the render the scopes measure, in pixels.
pub use lightcraft_workspace_api::scopes::EDGE;

/// Below the photo on screen (the loupe's own render) and the histograms' renders.
const PRIORITY: u32 = 80;

/// Ask for the scopes' frame of `id` while anything reads it: a scope is on, or the pixel
/// readout is on and the pointer is over the photo.
pub(crate) fn request_frame(app: &mut LightcraftApp, ui: &egui::Ui, id: PhotoId) {
    let needed = !app.ui.scopes.is_empty() || (app.ui.pixel_values && hovered_point(app, ui.ctx()).is_some());
    if needed && crate::panels::detail::host::live(ui) {
        request(app, id);
    }
}

fn words(ctx: &egui::Context) -> Arc<Labels> {
    type Cached = (crate::i18n::Locale, Arc<Labels>);
    let language = crate::i18n::language();
    let id = egui::Id::unique("workspace-scopes-words");
    if let Some((_, text)) = ctx.data(|data| data.get_temp::<Cached>(id)).filter(|(old, _)| *old == language) {
        return text;
    }
    let keys = scope_view::KEYS.iter().chain(scope_view::vectorscope::KEYS).chain(scope_view::waveform::KEYS).copied();
    let text = Arc::new(Labels::new(keys.map(|key| (key, crate::i18n::tr(key).to_owned()))));
    ctx.data_mut(|data| data.insert_temp(id, (language, text.clone())));
    text
}

/// Draw the scopes for photo `id` through the standalone view, then execute any typed actions.
pub(crate) fn show(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let Some(front) = app.ui.scopes.front() else { return };
    let photo = PhotoRef { library: app.runtime().library_generation(), id: id.0 };
    let space = scope_runtime::space_id(app.ui.scope_space).unwrap_or(ScopeSpaceId::Srgb);
    let metrics = scope_runtime::scope_space(space);
    let stack = api_stack(&app.ui.scopes);
    let settings = scope_runtime::settings(stack.clone(), api_vectorscope(app.ui.vectorscope), api_waveform(app.ui.waveform), space);
    let text = words(ui.ctx());
    let actions = {
        let measurement = measurement(app, ui, id, front);
        let hover = hovered_color(app, ui.ctx(), id).and_then(|(rgb, of)| scope_runtime::space_id(of).map(|space| scope_view::Hover { rgb, space }));
        let hover_point = hovered_point(app, ui.ctx());
        let model = scope_view::Model {
            photo,
            stack: &stack,
            vectorscope: settings.vectorscope,
            waveform: settings.waveform,
            space,
            metrics: &metrics,
            measurement,
            hover,
            hover_point,
        };
        scope_view::show(ui, &model, &text).actions
    };
    for action in actions {
        let current = api_settings(&app.ui);
        if let Ok((command, params)) = scope_runtime::scoped_command(app.runtime().session(), photo, &current, &action) {
            let _ = app.run(command, params);
        }
    }
}

/// Ask for the scopes' render of `id` as the loupe shows it.
fn request(app: &mut LightcraftApp, id: PhotoId) {
    if let Some(job) = job(app, id) {
        app.renderer.request(Slot::Scopes, job, PRIORITY);
    }
}

/// The job that makes the scopes' frame of `id`.
fn job(app: &mut LightcraftApp, id: PhotoId) -> Option<lightcraft_engine::media::RenderJob> {
    let job = app.runtime_mut().session_mut().render_job(id, EDGE, EDGE, false, true)?;
    let job = if app.runtime().session().interaction.is_some() { job.draft() } else { job };
    Some(super::detail::view_edits(app, job.with_proof(app.ui.soft_proof.then_some(app.ui.proof)).with_space(app.ui.scope_space)))
}

/// The scopes' next render request for `id`, as (colour space, soft proof).
#[cfg(test)]
pub(crate) fn requested(
    app: &mut LightcraftApp,
    id: PhotoId,
) -> Option<(lightcraft_engine::pipeline::OutputSpace, Option<lightcraft_engine::pipeline::Proof>)> {
    job(app, id).map(|j| (j.request.space, j.request.proof))
}

/// The scopes' frame for `id`, once one has been measured (the last one while the next renders).
fn frame(app: &LightcraftApp, id: PhotoId) -> Option<&ScopeFrame> {
    app.renderer.scope_frame.as_ref().filter(|f| f.photo == id)
}

/// What the scope in front can say about its photo: measured, still on its way, or not to be had.
enum State<'a> {
    Measured(&'a ScopeMeasurement),
    Measuring,
    Unavailable,
}

fn state(app: &LightcraftApp, id: PhotoId) -> State<'_> {
    let measured = app.ui.scopes.front().and_then(|s| app.renderer.scope_measurement(s)).filter(|m| m.photo == id && m.space == app.ui.scope_space);
    if let Some(m) = measured {
        return State::Measured(m);
    }
    let failed = app.renderer.failure_of(Slot::Scopes, id).is_some() && !app.renderer.is_pending(Slot::Scopes);
    match frame(app, id) {
        Some(_) if app.renderer.scope_measure_failed() => State::Unavailable,
        Some(f) if f.space != app.ui.scope_space && failed => State::Unavailable,
        Some(_) => State::Measuring,
        None if failed => State::Unavailable,
        None if app.runtime().session().catalog.photo(id).is_some_and(|p| p.is_video()) => State::Unavailable,
        None => State::Measuring,
    }
}

fn measurement<'a>(app: &'a LightcraftApp, ui: &egui::Ui, id: PhotoId, front: Scope) -> scope_view::Measurement<'a> {
    match state(app, id) {
        State::Measured(measured) => match front {
            Scope::Vectorscope => match measured.vectorscope(app.ui.vectorscope.zoom) {
                Some(scope) => {
                    let t = crate::theme::Tokens::get(ui.ctx());
                    let trace = vectorscope::upload_trace(ui.ctx(), measured.key, scope, &t, app.ui.vectorscope, measured.space);
                    let data = vectorscope::api_data(scope);
                    scope_view::Measurement::Measured { data: scope_view::Data::Vectorscope(data), trace }
                }
                None => scope_view::Measurement::Measuring,
            },
            Scope::Waveform => match measured.waveform() {
                Some(scope) => {
                    let t = crate::theme::Tokens::get(ui.ctx());
                    let (_, pixels) =
                        scope_view::waveform::plot_pixels(ui.available_width(), ui.ctx().pixels_per_point(), scope.luma.columns, scope.luma.levels);
                    let trace = waveform::upload_trace(ui.ctx(), measured.key, scope, pixels, &t, app.ui.waveform, measured.space);
                    let data = waveform::api_data(scope);
                    scope_view::Measurement::Measured { data: scope_view::Data::Waveform(Box::new(data)), trace }
                }
                None => scope_view::Measurement::Measuring,
            },
        },
        State::Measuring => scope_view::Measurement::Measuring,
        State::Unavailable => scope_view::Measurement::Unavailable,
    }
}

/// Whether the scope in front has a measurement to draw for `id` right now.
#[cfg(test)]
pub(crate) fn measured_now(app: &LightcraftApp, id: PhotoId) -> bool {
    matches!(state(app, id), State::Measured(_))
}

/// The colour of the photo under the pointer, encoded in the colour space of the scopes' frame of `id`.
pub(crate) fn hovered_color(app: &LightcraftApp, ctx: &egui::Context, id: PhotoId) -> Option<([u8; 3], OutputSpace)> {
    let frame = frame(app, id)?;
    let rgb = lightcraft_raster::scope::color_at(&frame.image, hovered_point(app, ctx)?)?;
    Some((rgb, frame.space))
}

/// A space's short name for a scope's header.
#[doc(hidden)]
pub fn space_short(space: OutputSpace) -> &'static str {
    scope_runtime::space_id(space).map_or_else(|| space.label(), scope_view::space_short)
}

/// What a scope header grows by when its colour space's name takes a line of its own.
#[doc(hidden)]
pub const SPACE_LINE: f32 = scope_view::SPACE_LINE;

/// Compatibility wrapper over the standalone space-wrapping layout helper.
#[doc(hidden)]
pub fn space_wraps(ui: &egui::Ui, t: &crate::theme::Tokens, width: f32, labels: &[String], space: OutputSpace) -> bool {
    let text = words(ui.ctx());
    let space = scope_runtime::space_id(space).unwrap_or(ScopeSpaceId::Srgb);
    scope_view::space_wraps(ui, t, width, labels, space, &text)
}

/// Compatibility wrapper over the standalone header-paint helper.
#[doc(hidden)]
pub fn paint_header_labels(p: &egui::Painter, at: Pos2, t: &crate::theme::Tokens, labels: &[String], space: OutputSpace, wraps: bool) {
    let text = words(p.ctx());
    let space = scope_runtime::space_id(space).unwrap_or(ScopeSpaceId::Srgb);
    scope_view::paint_header_labels(p, at, t, labels, space, wraps, &text);
}

/// Compatibility wrapper over the standalone colour-space menu rows.
#[doc(hidden)]
pub fn space_rows(ui: &mut egui::Ui, widget: &str, setting: &'static str, current: OutputSpace, picked: &mut Option<Value>) {
    let text = words(ui.ctx());
    let current = scope_runtime::space_id(current).unwrap_or(ScopeSpaceId::Srgb);
    if let Some(space) = scope_view::space_rows(ui, widget, setting, current, &text) {
        *picked = Some(json!({"space": space.id()}));
    }
}

/// Compatibility wrapper announcing the shared colour space in a polite live region.
#[doc(hidden)]
pub fn announce_space(ui: &mut egui::Ui, space: OutputSpace) {
    let text = words(ui.ctx());
    scope_view::announce_space(ui, scope_runtime::space_id(space).unwrap_or(ScopeSpaceId::Srgb), &text);
}

/// The point of the photo under the pointer, as a fraction of the cropped photo's width and height.
pub(crate) fn hovered_point(app: &LightcraftApp, ctx: &egui::Context) -> Option<[f32; 2]> {
    if app.ui.view != crate::state::ViewMode::Detail {
        return None;
    }
    let before_held = ctx.input(|i| i.key_down(egui::Key::Backslash));
    let canvas = app.canvas_rect?;
    let pane = app.after_pane.unwrap_or(canvas);
    frame_point(ctx.pointer_hover_pos()?, app.image_rect?, canvas, pane, app.ui.before_after, before_held)
}

/// Where `pos` falls on the photo drawn at `img` in the loupe's `canvas`.
fn frame_point(pos: Pos2, img: Rect, canvas: Rect, pane: Rect, mode: BeforeAfter, before_held: bool) -> Option<[f32; 2]> {
    if !img.intersect(canvas).intersect(pane).contains(pos) || img.width() <= 0.0 || img.height() <= 0.0 {
        return None;
    }
    if mode == BeforeAfter::Original || before_held {
        return None;
    }
    let line = crate::region::wipe_line(img, canvas);
    match mode {
        BeforeAfter::Split if pos.x < line.x => return None,
        BeforeAfter::SplitTopBottom if pos.y < line.y => return None,
        _ => {}
    }
    Some([(pos.x - img.left()) / img.width(), (pos.y - img.top()) / img.height()])
}

pub(crate) fn api_vectorscope(set: crate::state::VectorscopeSettings) -> ApiVectorscopeSettings {
    ApiVectorscopeSettings {
        orientation: match set.orientation {
            crate::state::VectorscopeOrientation::Standard => ApiOrientation::Standard,
            crate::state::VectorscopeOrientation::RedRight => ApiOrientation::RedRight,
        },
        skin_tones: set.skin_tones,
        rings: set.rings,
        targets: set.targets,
        zoom: set.zoom,
        color: set.color,
        extents: set.extents,
        brightness: api_brightness(set.brightness),
    }
}

pub(crate) fn api_waveform(set: crate::state::WaveformSettings) -> ApiWaveformSettings {
    ApiWaveformSettings { channels: api_channels(set.channels), color: set.color, graticule: set.graticule, clipping: set.clipping, gain: set.gain }
}

pub(crate) fn api_channels(channels: crate::state::WaveformChannels) -> ApiChannels {
    match channels {
        crate::state::WaveformChannels::Luma => ApiChannels::Luma,
        crate::state::WaveformChannels::Rgb => ApiChannels::Rgb,
        crate::state::WaveformChannels::Red => ApiChannels::Red,
        crate::state::WaveformChannels::Green => ApiChannels::Green,
        crate::state::WaveformChannels::Blue => ApiChannels::Blue,
    }
}

pub(crate) fn api_brightness(brightness: crate::state::TraceBrightness) -> ApiTraceBrightness {
    match brightness {
        crate::state::TraceBrightness::Low => ApiTraceBrightness::Low,
        crate::state::TraceBrightness::Normal => ApiTraceBrightness::Normal,
        crate::state::TraceBrightness::High => ApiTraceBrightness::High,
    }
}

pub(crate) fn api_stack(stack: &crate::state::ScopeStack) -> ApiScopeStack {
    ApiScopeStack::new(stack.on().iter().copied().map(kind_of).collect(), stack.front().map(kind_of))
}

pub(crate) fn api_settings(ui: &UiState) -> ScopeSettings {
    scope_runtime::settings(
        api_stack(&ui.scopes),
        api_vectorscope(ui.vectorscope),
        api_waveform(ui.waveform),
        scope_runtime::space_id(ui.scope_space).unwrap_or(ScopeSpaceId::Srgb),
    )
}

pub(crate) fn state_vectorscope(set: ApiVectorscopeSettings) -> crate::state::VectorscopeSettings {
    crate::state::VectorscopeSettings {
        orientation: match set.orientation {
            ApiOrientation::Standard => crate::state::VectorscopeOrientation::Standard,
            ApiOrientation::RedRight => crate::state::VectorscopeOrientation::RedRight,
        },
        skin_tones: set.skin_tones,
        rings: set.rings,
        targets: set.targets,
        zoom: set.zoom,
        color: set.color,
        extents: set.extents,
        brightness: state_brightness(set.brightness),
    }
}

pub(crate) fn state_waveform(set: ApiWaveformSettings) -> crate::state::WaveformSettings {
    crate::state::WaveformSettings {
        channels: state_channels(set.channels),
        color: set.color,
        graticule: set.graticule,
        clipping: set.clipping,
        gain: set.gain,
    }
}

pub(crate) fn state_channels(channels: ApiChannels) -> crate::state::WaveformChannels {
    match channels {
        ApiChannels::Luma => crate::state::WaveformChannels::Luma,
        ApiChannels::Rgb => crate::state::WaveformChannels::Rgb,
        ApiChannels::Red => crate::state::WaveformChannels::Red,
        ApiChannels::Green => crate::state::WaveformChannels::Green,
        ApiChannels::Blue => crate::state::WaveformChannels::Blue,
    }
}

pub(crate) fn state_brightness(brightness: ApiTraceBrightness) -> crate::state::TraceBrightness {
    match brightness {
        ApiTraceBrightness::Low => crate::state::TraceBrightness::Low,
        ApiTraceBrightness::Normal => crate::state::TraceBrightness::Normal,
        ApiTraceBrightness::High => crate::state::TraceBrightness::High,
    }
}

pub(crate) fn state_stack(stack: &ApiScopeStack) -> crate::state::ScopeStack {
    let mut host = crate::state::ScopeStack::default();
    for &kind in stack.on() {
        host.show(scope_of(kind));
    }
    if let Some(front) = stack.front() {
        host.bring_to_front(scope_of(front));
    }
    host
}

pub(crate) fn set_settings(ui: &mut UiState, settings: &ScopeSettings) {
    ui.scopes = state_stack(&settings.stack);
    ui.vectorscope = state_vectorscope(settings.vectorscope);
    ui.waveform = state_waveform(settings.waveform);
    ui.scope_space = scope_runtime::output_space(settings.space);
}

/// Convert a raster scope space into the standalone API's plain geometry (host compatibility and tests).
pub(crate) fn api_raster_space(space: &lightcraft_raster::scope::ScopeSpace) -> ScopeSpace {
    use lightcraft_raster::scope::ScopeTrc;
    let trc = match space.trc {
        ScopeTrc::Srgb => lightcraft_workspace_api::scopes::ScopeTrc::Srgb,
        ScopeTrc::Gamma(g) => lightcraft_workspace_api::scopes::ScopeTrc::Gamma(g),
        ScopeTrc::Rec709 => lightcraft_workspace_api::scopes::ScopeTrc::Rec709,
    };
    ScopeSpace::new(space.luma, space.from_srgb, space.to_srgb, trc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    /// The point under the pointer is its place on the photo, also zoomed in past the canvas; off
    /// the photo, or over the Before side of a Before/After view, there is none.
    #[test]
    fn the_pointer_reads_the_after_photo_only() {
        let canvas = Rect::from_min_max(pos2(0.0, 0.0), pos2(400.0, 300.0));
        let img = Rect::from_min_max(pos2(50.0, 50.0), pos2(350.0, 250.0));
        let at = |pos, mode, held| frame_point(pos, img, canvas, canvas, mode, held);
        let p = at(pos2(125.0, 100.0), BeforeAfter::Off, false).unwrap_or_default();
        assert!((p[0] - 0.25).abs() < 1e-6 && (p[1] - 0.25).abs() < 1e-6, "{p:?}");
        assert_eq!(at(pos2(20.0, 100.0), BeforeAfter::Off, false), None, "off the photo");
        assert_eq!(at(pos2(125.0, 100.0), BeforeAfter::Original, false), None, "the Before view");
        assert_eq!(at(pos2(125.0, 100.0), BeforeAfter::Off, true), None, "\\ held: the Before view");
        // a wipe: Before left of the line (and above it, stacked), After on the other side
        assert_eq!(at(pos2(125.0, 100.0), BeforeAfter::Split, false), None);
        assert!(at(pos2(300.0, 100.0), BeforeAfter::Split, false).is_some());
        assert_eq!(at(pos2(300.0, 100.0), BeforeAfter::SplitTopBottom, false), None);
        assert!(at(pos2(300.0, 200.0), BeforeAfter::SplitTopBottom, false).is_some());
        // zoomed in, the photo reaches past the canvas: only what is on screen counts
        let zoomed = Rect::from_min_max(pos2(-400.0, -300.0), pos2(800.0, 600.0));
        let center = frame_point(pos2(200.0, 150.0), zoomed, canvas, canvas, BeforeAfter::Off, false).unwrap_or_default();
        assert!((center[0] - 0.5).abs() < 1e-6 && (center[1] - 0.5).abs() < 1e-6, "{center:?}");
        assert_eq!(frame_point(pos2(500.0, 150.0), zoomed, canvas, canvas, BeforeAfter::Off, false), None, "past the canvas");
        // side by side, zoomed in: the After photo reaches into the Before pane, but is drawn only in its own
        let after = Rect::from_min_max(pos2(206.0, 0.0), pos2(400.0, 300.0));
        let side = |pos| frame_point(pos, zoomed, canvas, after, BeforeAfter::SideBySide, false);
        assert_eq!(side(pos2(100.0, 150.0)), None, "the Before pane");
        assert!(side(pos2(300.0, 150.0)).is_some(), "the After pane");
    }
}
