//! Thin host adapter for the canvas filename/capture readouts, Loupe Info, Focus Point, filter
//! and status pills. Session snapshots and command validation live in `lightcraft-workspace-runtime`;
//! painting and layout live in `lightcraft-workspace-ui`.

#[cfg(test)]
use egui::{Color32, Pos2, pos2, vec2};
use egui::{Painter, Rect};
use lightcraft_workspace_api::{
    detail::{info::InfoSnapshot, info::QuickSource},
    settings::{InfoOverlay as ApiInfoOverlay, LoupeInfo as ApiLoupeInfo, LoupeInfoField as ApiLoupeField},
};
use lightcraft_workspace_runtime::detail::info as runtime_info;
use lightcraft_workspace_ui::detail::info::{self as ui, Readout};

use super::{LightcraftApp, PhotoId, Tokens};
use crate::panels::workspace_text::HostText;

pub(super) const FILTER_PILL_INSET: f32 = 3.0;
pub(super) const FILTER_PILL_HEIGHT: f32 = 20.0;

#[cfg(test)]
const INFO_OVERLAY_TOP: f32 = lightcraft_workspace_ui::detail::info::INFO_OVERLAY_TOP;

#[cfg(test)]
pub(super) use lightcraft_workspace_ui::detail::info::RENDERING_AFTER_SECS;

pub(crate) use lightcraft_workspace_ui::detail::info::rendering_overdue;

fn api_overlay(overlay: crate::state::InfoOverlay) -> ApiInfoOverlay {
    match overlay {
        crate::state::InfoOverlay::Off => ApiInfoOverlay::Off,
        crate::state::InfoOverlay::Basic => ApiInfoOverlay::Basic,
        crate::state::InfoOverlay::Exposure => ApiInfoOverlay::Exposure,
    }
}

fn api_field(field: crate::state::LoupeInfoField) -> ApiLoupeField {
    use crate::state::LoupeInfoField as F;
    match field {
        F::None => ApiLoupeField::None,
        F::FileName => ApiLoupeField::FileName,
        F::CaptureDate => ApiLoupeField::CaptureDate,
        F::Dimensions => ApiLoupeField::Dimensions,
        F::Exposure => ApiLoupeField::Exposure,
        F::Camera => ApiLoupeField::Camera,
        F::Lens => ApiLoupeField::Lens,
        F::CameraAndLens => ApiLoupeField::CameraAndLens,
    }
}

fn api_loupe(loupe: crate::state::LoupeInfo) -> ApiLoupeInfo {
    ApiLoupeInfo { info1: loupe.info1.map(api_field), info2: loupe.info2.map(api_field), briefly: api_overlay(loupe.briefly) }
}

fn filter_labels(app: &LightcraftApp) -> Vec<String> {
    let chips = lightcraft_engine::filter_chips(&app.runtime().session().filter, &app.runtime().session().catalog);
    chips.iter().map(|c| crate::panels::chips::display_label(c, &app.runtime().session().filter, &app.runtime().session().catalog)).collect()
}

fn info_state(app: &LightcraftApp, ctx: &egui::Context) -> lightcraft_workspace_api::detail::info::InfoState {
    lightcraft_workspace_api::detail::info::InfoState {
        overlay: api_overlay(app.ui.info_overlay),
        loupe: api_loupe(app.ui.settings.loupe_info),
        brief_shown: app.ui.brief_info.shown,
        fullscreen: app.ui.fullscreen,
        integrated_titlebar: app.integrated_titlebar,
        window_is_fullscreen: app.window_is_fullscreen,
        top_bar_h: Tokens::get(ctx).top_bar_h,
        soft_proof: app.ui.soft_proof,
        filter_labels: Vec::new(),
        filter_shown: filter_pill_shown(app),
    }
}

fn info_snapshot(app: &LightcraftApp, ctx: &egui::Context, photo: &lightcraft_catalog::Photo) -> Option<InfoSnapshot> {
    let state = info_state(app, ctx);
    let develop = app.runtime().session().develop_of(photo.id).unwrap_or_else(|| photo.develop.clone());
    runtime_info::snapshot_for(app.runtime().session(), photo, &develop, &state)
}

/// Draw on the mat, leaving the photo fit and tool coordinates unchanged.
/// When space is tight use the existing margin instead of shrinking the image.
pub(super) fn canvas_readout(app: &LightcraftApp, ui: &mut egui::Ui, view: &super::OverPhoto<'_>, occupied: f32) {
    use crate::{state::BeforeAfter, workspace};
    let readout = Readout {
        canvas: view.canvas,
        image: view.img_rect,
        occupied,
        develop: workspace::mode(&app.ui) == Some(workspace::Mode::Develop),
        panels: !app.ui.no_panel_shown(),
        split: matches!(app.ui.before_after, BeforeAfter::SideBySide | BeforeAfter::TopBottom),
        fullscreen: app.ui.fullscreen,
        right_is_tool: app.ui.right.is_tool(),
        tool_empty: app.ui.tool.is_empty(),
        soft_proof: app.ui.soft_proof,
    };
    let Some(snapshot) = info_snapshot(app, ui.ctx(), view.photo) else { return };
    let mut camera_card = |ui: &mut egui::Ui| crate::panels::right::camera_card(ui, view.photo, false);
    ui::canvas_readout(ui, &snapshot, readout, &HostText, &mut camera_card);
}

/// Draw the camera's focus box over a photo drawn in `img`.
pub(crate) fn draw_focus_point(p: &Painter, img: Rect, photo: &lightcraft_catalog::Photo, key: &str) {
    ui::draw_focus_point(p, img, runtime_info::focus_box(photo), key);
}

/// Draw the focus box in a host UI pass, without publishing geometry while measuring.
pub(super) fn draw_focus_point_on(ui: &egui::Ui, p: &Painter, img: Rect, photo: &lightcraft_catalog::Photo, key: &str) {
    ui::draw_focus_point_in(ui, p, img, runtime_info::focus_box(photo), key);
}

/// View Options' Show Briefly When Photo Changes: note when the loupe changes to photo `id`, and
/// whether the brief info overlay shows this frame.
pub(super) fn brief_info(app: &mut LightcraftApp, ctx: &egui::Context, id: PhotoId) {
    let now = ctx.input(|i| i.time);
    let brief = &mut app.ui.brief_info;
    if brief.photo != Some(id) {
        brief.photo = Some(id);
        brief.since = now;
    }
    let left = crate::state::BRIEF_INFO_SECS - (now - brief.since);
    brief.shown = app.ui.settings.loupe_info.briefly != crate::state::InfoOverlay::Off && left > 0.0;
    if brief.shown {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
    }
}

/// Where a dark label pill sits over the photo.
pub(super) fn label_badge_rect(photo: Rect, pane: Rect, text: egui::Vec2, top_inset: f32) -> Rect {
    ui::label_badge_rect(photo, pane, text, top_inset)
}

/// The info overlay at the canvas' top left.
pub(super) fn info_overlay(app: &LightcraftApp, p: &Painter, canvas: Rect, photo: &lightcraft_catalog::Photo) {
    let state = info_state(app, p.ctx());
    let Some(snapshot) = info_snapshot(app, p.ctx(), photo) else { return };
    ui::info_overlay(p, canvas, &snapshot, &state);
}

/// The info overlay in a host UI pass, without publishing geometry while measuring.
pub(super) fn info_overlay_on(ui: &egui::Ui, app: &LightcraftApp, p: &Painter, canvas: Rect, photo: &lightcraft_catalog::Photo) {
    if !lightcraft_workspace_ui::form::measuring(ui) {
        info_overlay(app, p, canvas, photo);
        return;
    }
    let state = info_state(app, ui.ctx());
    let Some(snapshot) = info_snapshot(app, ui.ctx(), photo) else { return };
    ui::info_overlay_in(ui, p, canvas, &snapshot, &state);
}

/// How far below the canvas' top the info overlay reaches.
pub(super) fn info_overlay_extent(app: &LightcraftApp, p: &Painter, photo: &lightcraft_catalog::Photo) -> f32 {
    let state = info_state(app, p.ctx());
    let Some(snapshot) = info_snapshot(app, p.ctx(), photo) else { return 0.0 };
    ui::info_overlay_extent(p, &snapshot, &state)
}

/// Whether the filter pill has something to show.
pub(super) fn filter_pill_shown(app: &LightcraftApp) -> bool {
    ui::filter_pill_shown(app.ui.workflow.is_some(), &filter_labels(app))
}

/// The active-filter pill in the loupe's top-left corner.
pub(super) fn filter_pill(app: &mut LightcraftApp, ui: &mut egui::Ui, canvas: Rect) {
    let labels = filter_labels(app);
    if let Some(intent) = ui::filter_pill(ui, canvas, &labels, app.runtime().library_generation(), &HostText)
        && let Ok(commands) = runtime_info::commands(app.runtime().session(), &intent)
    {
        for (id, params) in commands {
            let _ = app.run(id, params);
        }
    }
}

/// A "Camera preview" label at the photo's top right while the embedded JPEG is shown.
pub(super) fn camera_preview_badge(ui: &mut egui::Ui, canvas: Rect, over: Rect) {
    ui::camera_preview_badge(ui, canvas, over, &HostText);
}

/// A pill at the canvas' top centre while a raw is shown from its embedded JPEG.
pub(super) fn preview_only_pill(ui: &mut egui::Ui, canvas: Rect, reason: &str) {
    ui::preview_only_pill(ui, canvas, reason, &HostText);
}

/// A bottom pill over the photo, or above the navigator when it is in the way.
pub(crate) fn loupe_pill(ui: &egui::Ui, canvas: Rect, over: Rect, navigator: Option<Rect>, id: &str, text: &str, caution: bool) -> Rect {
    ui::loupe_pill(ui, canvas, over, navigator, id, text, caution)
}

/// The caution pill saying a render failed behind the stand-in on screen.
#[allow(clippy::too_many_arguments)]
pub(crate) fn failed_pill(
    ui: &mut egui::Ui,
    app: &LightcraftApp,
    photo: &lightcraft_catalog::Photo,
    canvas: Rect,
    over: Rect,
    navigator: Option<Rect>,
    id: &str,
    error: &str,
) {
    let offline = matches!(&photo.source, lightcraft_catalog::Source::File { path } if app.runtime().session().media.availability.is_offline(path));
    ui::failed_pill(ui, ui::Failed { canvas, over, navigator, id, error, offline }, &HostText);
}

pub(super) fn quick_name(q: lightcraft_engine::media::QuickSource) -> &'static str {
    use lightcraft_engine::media::QuickSource as E;
    let q = match q {
        E::Cached => QuickSource::Cached,
        E::Embedded => QuickSource::Embedded,
        E::Small => QuickSource::Small,
    };
    q.name()
}

#[cfg(test)]
fn pretty_date(iso: &str) -> String {
    lightcraft_workspace_api::detail::info::pretty_date(iso)
}

#[cfg(test)]
mod filter_pill_tests {
    use super::*;

    /// #1645: the filter pill sits in the loupe's top-left corner as far from the left edge as
    /// from the top one.
    #[test]
    fn the_filter_pill_is_inset_equally_from_both_edges() {
        let mut app = LightcraftApp::new(lightcraft_engine::Session::with_demo(), crate::Services { png: None, ..Default::default() });
        app.session.filter.text = "717".into();
        let ctx = egui::Context::default();
        let canvas = Rect::from_min_size(pos2(52.0, 82.0), vec2(800.0, 500.0));
        let raw = crate::headless::HeadlessView::raw_input(vec2(1000.0, 700.0), 1.0, 0.0, vec![]);
        let mut out = ctx.run_ui(raw, |ui| filter_pill(&mut app, ui, canvas));
        out.textures_delta.clear();
        let widgets = crate::widgets::take_registry(&ctx);
        let pill = widgets.iter().find(|(w, _)| w == "loupe:filters").map(|(_, r)| *r).expect("the pill shows with a search");
        let (left, top) = (pill.left() - canvas.left(), pill.top() - canvas.top());
        assert!(top > 0.0, "inside the canvas: {pill:?}");
        assert_eq!(left, top, "left and top insets: {pill:?} in {canvas:?}");
    }
}

#[cfg(test)]
mod info_overlay_tests {
    use super::*;

    /// #1690: the info overlay's shadow is a dark copy under the text. Drawn as a second white
    /// copy one point off, each line read doubled.
    #[test]
    fn the_info_overlay_shadow_is_dark() {
        let mut app = LightcraftApp::new(lightcraft_engine::Session::with_demo(), crate::Services { png: None, ..Default::default() });
        app.ui.info_overlay = crate::state::InfoOverlay::Basic;
        let photo = app.session.catalog.photos().next().map(|p| (**p).clone()).expect("the demo catalog has photos");
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let canvas = Rect::from_min_size(pos2(52.0, 82.0), vec2(800.0, 500.0));
        let raw = crate::headless::HeadlessView::raw_input(vec2(1000.0, 700.0), 1.0, 0.0, vec![]);
        let mut out = ctx.run_ui(raw, |ui| info_overlay(&app, ui.painter(), canvas, &photo));
        out.textures_delta.clear();
        // the colour a text shape paints its glyphs in, as epaint resolves it
        let ink = |s: &egui::epaint::TextShape| {
            let c = s.galley.job.sections.first().map_or(Color32::PLACEHOLDER, |sec| sec.format.color);
            s.override_text_color.unwrap_or(if c == Color32::PLACEHOLDER { s.fallback_color } else { c })
        };
        fn texts(shape: &egui::epaint::Shape, out: &mut Vec<egui::epaint::TextShape>) {
            match shape {
                egui::epaint::Shape::Text(t) => out.push(t.clone()),
                egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
                _ => {}
            }
        }
        let mut all = Vec::new();
        out.shapes.iter().for_each(|c| texts(&c.shape, &mut all));
        let copies: Vec<Color32> = all.iter().filter(|t| t.galley.job.text == photo.file_name).map(ink).collect();
        assert_eq!(copies.len(), 2, "the file name and its shadow: {copies:?}");
        assert_eq!(copies[1], Color32::WHITE, "the text on top");
        assert!(copies[0].r() < 64 && copies[0].a() > 0, "the shadow under it is dark: {:?}", copies[0]);
    }

    /// View Options' Show Briefly When Photo Changes: with the overlay off, the chosen Info shows
    /// for `BRIEF_INFO_SECS` after the loupe changes photo, then hides; an overlay that is on stays.
    #[test]
    fn show_briefly_shows_the_info_after_the_photo_changes() {
        use crate::state::{BRIEF_INFO_SECS, InfoOverlay};
        let mut app = LightcraftApp::new(lightcraft_engine::Session::with_demo(), crate::Services { png: None, ..Default::default() });
        let photos: Vec<lightcraft_catalog::Photo> = app.session.catalog.photos().take(2).map(|p| (**p).clone()).collect();
        assert_eq!(photos.len(), 2, "the demo catalog has two photos");
        let ctx = egui::Context::default();
        // the loupe shows photo `i` at `time`: the lines the overlay paints then
        let at = |app: &mut LightcraftApp, i: usize, time: f64| {
            let raw = crate::headless::HeadlessView::raw_input(vec2(1000.0, 700.0), 1.0, time, vec![]);
            let mut out = ctx.run_ui(raw, |ui| brief_info(app, ui.ctx(), photos[i].id));
            out.textures_delta.clear();
            painted_lines(app, &photos[i])
        };
        let name = |i: usize| photos[i].file_name.clone();
        assert!(at(&mut app, 0, 1.0).is_empty(), "off by default");
        app.ui.settings.loupe_info.briefly = InfoOverlay::Exposure;
        let info2 = at(&mut app, 1, 2.0);
        assert_eq!(info2.first(), Some(&name(1)), "Info 2 shows when the photo changes: {info2:?}");
        assert!(!at(&mut app, 1, 2.0 + BRIEF_INFO_SECS - 0.5).is_empty(), "still up");
        assert!(at(&mut app, 1, 2.0 + BRIEF_INFO_SECS + 0.1).is_empty(), "then hidden");
        assert_eq!(at(&mut app, 0, 10.0).first(), Some(&name(0)), "and shown again for the next photo");
        app.ui.settings.loupe_info.briefly = InfoOverlay::Basic;
        let info1 = at(&mut app, 1, 20.0);
        assert_eq!(info1.len(), 3, "Info 1's three lines: {info1:?}");
        assert_ne!(info1, info2, "Info 1, not Info 2");
        app.ui.info_overlay = InfoOverlay::Exposure;
        assert_eq!(at(&mut app, 1, 30.0), info2, "an overlay that is on shows its own Info, and stays");
    }

    /// The lines the overlay paints, top to bottom (each once: the shadow copies left out).
    fn painted_lines(app: &LightcraftApp, photo: &lightcraft_catalog::Photo) -> Vec<String> {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let canvas = Rect::from_min_size(pos2(52.0, 82.0), vec2(800.0, 500.0));
        let raw = crate::headless::HeadlessView::raw_input(vec2(1000.0, 700.0), 1.0, 0.0, vec![]);
        let mut out = ctx.run_ui(raw, |ui| info_overlay(app, ui.painter(), canvas, photo));
        out.textures_delta.clear();
        let mut lines = Vec::new();
        for c in &out.shapes {
            if let egui::epaint::Shape::Text(t) = &c.shape
                && t.override_text_color.unwrap_or(t.fallback_color) == Color32::WHITE
            {
                lines.push(t.galley.job.text.clone());
            }
        }
        lines
    }

    /// View ▸ Loupe Overlay ▸ View Options…: Info 1 and Info 2 each show the three lines chosen for them, in that
    /// order, without the lines set to None.
    #[test]
    fn the_info_overlay_shows_the_lines_chosen_in_view_options() {
        use crate::state::{InfoOverlay, LoupeInfoField as F};
        let mut app = LightcraftApp::new(lightcraft_engine::Session::with_demo(), crate::Services { png: None, ..Default::default() });
        let photo = app.session.catalog.photos().next().map(|p| (**p).clone()).expect("the demo catalog has photos");
        let size = format!("{} × {}", photo.width, photo.height);
        let date = pretty_date(photo.captured.as_deref().unwrap_or(&photo.imported));
        app.ui.settings.loupe_info.info1 = [F::Dimensions, F::None, F::FileName];
        app.ui.settings.loupe_info.info2 = [F::CaptureDate, F::FileName, F::None];
        app.ui.info_overlay = InfoOverlay::Basic;
        assert_eq!(painted_lines(&app, &photo), vec![size.clone(), photo.file_name.clone()], "Info 1");
        app.ui.info_overlay = InfoOverlay::Exposure;
        assert_eq!(painted_lines(&app, &photo), vec![date, photo.file_name.clone()], "Info 2");
        app.ui.settings.loupe_info.info1 = [F::None; 3];
        app.ui.info_overlay = InfoOverlay::Basic;
        assert_eq!(painted_lines(&app, &photo), Vec::<String>::new(), "nothing chosen, nothing shown");
    }

    fn demo_app() -> (LightcraftApp, lightcraft_catalog::Photo) {
        let mut app = LightcraftApp::new(lightcraft_engine::Session::with_demo(), crate::Services { png: None, ..Default::default() });
        app.ui.info_overlay = crate::state::InfoOverlay::Basic;
        let photo = app.session.catalog.photos().next().map(|p| (**p).clone()).expect("the demo catalog has photos");
        (app, photo)
    }

    /// The overlay's text shapes and the rects it registered, painted on a canvas at the window's corner.
    fn paint_overlay(app: &LightcraftApp, photo: &lightcraft_catalog::Photo) -> (Vec<egui::epaint::TextShape>, Vec<(String, Rect)>) {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let canvas = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0));
        let raw = crate::headless::HeadlessView::raw_input(vec2(1000.0, 700.0), 1.0, 0.0, vec![]);
        let mut out = ctx.run_ui(raw, |ui| info_overlay(app, ui.painter(), canvas, photo));
        out.textures_delta.clear();
        fn texts(shape: &egui::epaint::Shape, out: &mut Vec<egui::epaint::TextShape>) {
            match shape {
                egui::epaint::Shape::Text(t) => out.push(t.clone()),
                egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
                _ => {}
            }
        }
        let mut all = Vec::new();
        out.shapes.iter().for_each(|c| texts(&c.shape, &mut all));
        (all, crate::widgets::take_registry(&ctx))
    }

    fn name_top(app: &LightcraftApp, photo: &lightcraft_catalog::Photo) -> f32 {
        let (texts, _) = paint_overlay(app, photo);
        texts.iter().filter(|t| t.galley.job.text == photo.file_name).map(|t| t.pos.y).fold(f32::INFINITY, f32::min)
    }

    /// #2460: in the full-screen preview on macOS the window controls stay at the top-left, so the
    /// file name starts below them; in macOS full screen they are gone and it keeps the corner.
    #[test]
    fn the_file_name_clears_the_macos_window_controls_in_the_full_screen_preview() {
        let (mut app, photo) = demo_app();
        app.ui.fullscreen = true;
        assert_eq!(name_top(&app, &photo), 12.0, "no window controls over the photo");
        app.integrated_titlebar = true;
        let bar = Tokens::get(&egui::Context::default()).top_bar_h;
        assert!(name_top(&app, &photo) >= bar, "below the window controls");
        app.window_is_fullscreen = true;
        assert_eq!(name_top(&app, &photo), 12.0, "macOS full screen hides the window controls");
        app.window_is_fullscreen = false;
        app.ui.fullscreen = false;
        assert_eq!(name_top(&app, &photo), 12.0, "the loupe's canvas starts below the top bar");
    }

    /// #3837: with a filter active, the file name starts below the loupe's filter pill instead of
    /// under it, and a label placed below the overlay clears both; the full-screen preview, which
    /// has no pill, keeps the usual top.
    #[test]
    fn the_file_name_starts_below_the_filter_pill() {
        let (mut app, photo) = demo_app();
        assert_eq!(name_top(&app, &photo), INFO_OVERLAY_TOP, "no filter, no pill");
        app.session.execute("library.filter", &serde_json::json!({"text": "x"})).unwrap();
        assert!(filter_pill_shown(&app), "the search shows the pill");
        let top = name_top(&app, &photo);
        assert!(top >= FILTER_PILL_INSET + FILTER_PILL_HEIGHT, "the name starts below the pill: {top}");
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let raw = crate::headless::HeadlessView::raw_input(vec2(1000.0, 700.0), 1.0, 0.0, vec![]);
        let mut extent = 0.0;
        ctx.run_ui(raw, |ui| extent = info_overlay_extent(&app, ui.painter(), &photo)).textures_delta.clear();
        let (texts, _) = paint_overlay(&app, &photo);
        let bottom = texts.iter().map(|t| t.pos.y + t.galley.size().y).fold(0.0, f32::max);
        assert!(extent >= bottom, "the extent follows the overlay down: {extent} < {bottom}");
        // with badges under the text, a label below the overlay clears them too
        let mut rated = photo.clone();
        rated.rating = 3;
        let (_, rects) = paint_overlay(&app, &rated);
        let badges = rects.into_iter().find(|(id, _)| id == "canvas:infoOverlayBadges").map(|(_, r)| r).expect("three stars");
        let mut extent = 0.0;
        let raw = crate::headless::HeadlessView::raw_input(vec2(1000.0, 700.0), 1.0, 0.0, vec![]);
        ctx.run_ui(raw, |ui| extent = info_overlay_extent(&app, ui.painter(), &rated)).textures_delta.clear();
        assert!(extent >= badges.bottom(), "the extent clears the moved badges: {extent} < {badges:?}");
        app.ui.fullscreen = true;
        assert_eq!(name_top(&app, &photo), INFO_OVERLAY_TOP, "the full-screen preview has no pill");
    }

    /// #2460: a rated or flagged photo shows its stars and flag under the date and size.
    #[test]
    fn the_info_overlay_shows_the_rating_and_flag_under_the_date() {
        let (_, mut photo) = demo_app();
        let (app, _) = demo_app();
        photo.rating = 0;
        photo.flag = lightcraft_catalog::Flag::None;
        let badges = |photo: &lightcraft_catalog::Photo| {
            paint_overlay(&app, photo).1.into_iter().find(|(id, _)| id == "canvas:infoOverlayBadges").map(|(_, r)| r)
        };
        assert_eq!(badges(&photo), None, "nothing to show");
        photo.rating = 3;
        let stars = badges(&photo).expect("three stars");
        photo.flag = lightcraft_catalog::Flag::Pick;
        let flagged = badges(&photo).expect("three stars and a flag");
        assert!(flagged.width() > stars.width(), "the flag follows the stars: {stars:?} {flagged:?}");
        let (texts, _) = paint_overlay(&app, &photo);
        let date_bottom = texts.iter().map(|t| t.pos.y + t.galley.size().y).fold(0.0, f32::max);
        assert!(flagged.top() >= date_bottom, "under the date and size: {flagged:?}, text ends at {date_bottom}");
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let raw = crate::headless::HeadlessView::raw_input(vec2(1000.0, 700.0), 1.0, 0.0, vec![]);
        let mut extent = 0.0;
        ctx.run_ui(raw, |ui| extent = info_overlay_extent(&app, ui.painter(), &photo)).textures_delta.clear();
        assert!(extent >= flagged.bottom(), "a label below the overlay clears the badges: {extent} < {flagged:?}");
        photo.rating = 0;
        photo.flag = lightcraft_catalog::Flag::Reject;
        assert!(badges(&photo).is_some(), "a rejected photo shows its flag alone");
    }
}
