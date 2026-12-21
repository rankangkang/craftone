//! Settings ▸ Slideshow: the slide's Layout, Options and Backdrop sections plus the live slide
//! preview.
//!
//! The controls and drawing live in `lightcraft_workspace_ui::settings::slide_layout`; this host
//! adapter owns the engine look, debounce, slide jobs, title composition and texture uploads.

#[cfg(test)]
use egui::Rect;
use egui::vec2;
use lightcraft_engine::slide::SlideSettings;
use lightcraft_engine::slide_template::SlideLook;
use lightcraft_workspace_api::settings::{LayoutAction, SlideshowLook};
use lightcraft_workspace_runtime::settings as runtime_settings;
use lightcraft_workspace_ui::settings::slide_layout as view;

use crate::LightcraftApp;
use crate::render::Slot;
use crate::theme::Tokens;

#[cfg(test)]
use serde_json::{Value, json};

/// Seconds the layout must stay unchanged before the preview is rendered again.
pub const DEBOUNCE: f64 = view::DEBOUNCE;
/// The preview's greatest width in points (less where the room is narrower).
pub const PREVIEW_W: f32 = view::PREVIEW_W;
/// The least tall the preview is drawn.
pub const PREVIEW_MIN_H: f32 = view::PREVIEW_MIN_H;

fn apply_layout_actions(app: &mut LightcraftApp, state: &lightcraft_workspace_api::settings::SlideSettings, actions: Vec<LayoutAction>) {
    for action in actions {
        if let LayoutAction::Preview(key, value) = action {
            if let Err(error) = runtime_settings::apply_layout_preview(app.runtime_mut().session_mut(), key, value) {
                log::warn!("settings: {error}");
            }
            continue;
        }
        match runtime_settings::layout_command(state, &action) {
            Ok(Some((id, params))) => {
                let _ = app.run(id, params);
            }
            Ok(None) => {}
            Err(error) => log::warn!("settings: {error}"),
        }
    }
}

fn background_name(app: &LightcraftApp, background_image: Option<u64>) -> Option<String> {
    background_image.and_then(|bid| app.runtime().session().catalog.photo(lightcraft_catalog::PhotoId(bid)).map(|photo| photo.file_name.clone()))
}

/// The Layout, Options and Backdrop sections.
pub fn sections(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens) {
    let labels = super::labels(ui.ctx());
    let s = app.runtime().session().slide_layout.clone();
    let mut state = runtime_settings::layout_from_engine(&s);
    let host =
        view::LayoutHost { active_photo: app.runtime().active_photo_id().map(|id| id.0), background_name: background_name(app, s.background_image) };
    let actions = view::sections(ui, t, &labels, super::chrome(ui.ctx()), &mut state, &host);
    apply_layout_actions(app, &state, actions);
}

/// The existing background-photo workflow, kept local to the slideshow layout owner.
#[cfg(test)]
fn background_photo_controls(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens, s: &SlideSettings) {
    let labels = super::labels(ui.ctx());
    let state = runtime_settings::layout_from_engine(s);
    let host = view::LayoutHost { active_photo: app.session.active().map(|id| id.0), background_name: background_name(app, s.background_image) };
    let actions = view::background_photo_controls(ui, t, &labels, &state, &host);
    apply_layout_actions(app, &state, actions);
}

#[cfg(test)]
fn reset_layout_button(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let labels = super::labels(ui.ctx());
    if view::reset_layout_button(ui, &labels) {
        reset(app);
    }
}

/// The aspect of the screen a slideshow plays on (the monitor, else the window).
fn screen_aspect(ctx: &egui::Context) -> f64 {
    let monitor = ctx.input(|i| i.viewport().monitor_size).filter(|m| m.x > 0.0 && m.y > 0.0);
    let r = monitor.unwrap_or_else(|| ctx.content_rect().size());
    if r.y > 0.0 { (r.x / r.y) as f64 } else { 1.6 }
}

fn preview_frame(tex: &crate::render::Tex) -> Option<view::PreviewFrame> {
    Some(view::PreviewFrame { id: tex.id(), size: vec2(tex.size[0] as f32, tex.size[1] as f32) })
}

/// The small composed slide of the active photo, with the margin guides when they are on. It is
/// at most `max_h` tall (but for [`PREVIEW_MIN_H`], and without counting its heading).
pub fn preview(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens, max_h: f32) {
    let labels = super::labels(ui.ctx());
    let ctx = ui.ctx().clone();
    // the template the pointer is over in the Template Browser, else the settings
    let template = super::slide_templates::hovered(&ctx).and_then(|id| app.runtime_mut().session_mut().slide_template(&id).ok());
    let engine_look = template.as_ref().map_or_else(|| SlideLook::of(app.runtime().session()), |template| template.look.clone());
    let api_look: SlideshowLook = match &template {
        Some(template) => runtime_settings::template_preview(template, String::new()).look,
        None => runtime_settings::look_from_session(app.runtime().session()),
    };
    let session_layout = runtime_settings::layout_from_engine(&app.runtime().session().slide_layout);
    let own_aspect = session_layout.aspect;
    let screen = screen_aspect(&ctx);
    let active_photo = app.runtime().active_photo_id().map(|id| id.0);
    let template_note = template.as_ref().map(|tpl| {
        let name = if tpl.builtin { crate::i18n::tr(&tpl.name).to_string() } else { tpl.name.clone() };
        let mut said = crate::i18n::tr_format!("Template preview: {name}", name = name).to_string();
        if !tpl.description.is_empty() {
            said = format!("{said}\n{}", tpl.description);
        }
        said
    });
    let mut render = |request: view::PreviewRender| -> Option<view::PreviewFrame> {
        let reading = super::reading_for_filter(&ctx);
        let now = ctx.input(|i| i.time);
        if let Some(title) = request.title {
            let compose = std::sync::Arc::new(lightcraft_engine::slide_title::TitleCompose::new(
                &engine_look.titles,
                &engine_look.overlays,
                runtime_settings::title_from_api(title),
                request.width,
                request.height,
            ));
            let key = compose.key();
            let mem = egui::Id::unique("settingsSlideshowTitlePreviewKey");
            let (last, since) = ctx.data(|d| d.get_temp::<(u64, f64)>(mem)).unwrap_or((0, f64::NEG_INFINITY));
            if last != key {
                ctx.data_mut(|d| d.insert_temp(mem, (key, now)));
            }
            let still = if last == key { now - since } else { 0.0 };
            let has_current = app.renderer.textures.get(&Slot::SlidePreview).is_some_and(|tex| tex.photo == lightcraft_catalog::PhotoId(0));
            if !reading && (!has_current || still >= DEBOUNCE) {
                app.renderer.request_title(Slot::SlidePreview, compose, 90);
            } else if !reading {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64((DEBOUNCE - still).clamp(0.01, DEBOUNCE)));
            }
            return app.renderer.textures.get(&Slot::SlidePreview).filter(|tex| tex.photo == lightcraft_catalog::PhotoId(0)).and_then(preview_frame);
        }
        let id = app.runtime().active_photo_id()?;
        let s = &engine_look.layout;
        let overlays = &engine_look.overlays;
        let shown = app.runtime().session().catalog.photo(id).filter(|_| overlays.any()).map_or(0, |photo| {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            photo.rating.hash(&mut hasher);
            serde_json::to_string(&photo.meta).unwrap_or_default().hash(&mut hasher);
            hasher.finish()
        });
        let overlay_key = if overlays.any() { overlays.pixel_key() ^ shown.rotate_left(5) } else { 0 };
        let key = s.pixel_key() ^ id.0.rotate_left(17) ^ ((request.width as u64) << 32 | request.height as u64) ^ overlay_key.rotate_left(29);
        let mem = egui::Id::unique("settingsSlideshowPreviewKey");
        let (last, since) = ctx.data(|d| d.get_temp::<(u64, f64)>(mem)).unwrap_or((0, f64::NEG_INFINITY));
        let has_current = app.renderer.textures.get(&Slot::SlidePreview).is_some_and(|tex| tex.photo == id);
        if last != key {
            ctx.data_mut(|d| d.insert_temp(mem, (key, now)));
        }
        let still = if last == key { now - since } else { 0.0 };
        if !reading && (!has_current || still >= DEBOUNCE) {
            let side = crate::panels::detail::texture_side(&ctx);
            let edge = app.ui.settings.loupe_edge(request.width.max(request.height) as f32, usize::MAX, side);
            if let Some(job) = app.runtime_mut().session_mut().slide_job_look(s, overlays, id, request.width, request.height, Some(edge), false) {
                app.renderer.request(Slot::SlidePreview, job, 90);
            }
        } else if !reading {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64((DEBOUNCE - still).clamp(0.01, DEBOUNCE)));
        }
        app.renderer.textures.get(&Slot::SlidePreview).filter(|tex| tex.photo == id).and_then(preview_frame)
    };
    let mut host = view::PreviewHost { look: &api_look, own_aspect, screen_aspect: screen, active_photo, template_note, render: &mut render };
    view::preview(ui, t, &labels, super::chrome(ui.ctx()), max_h, &mut host);
}

/// The default layout (for the Reset button).
pub fn reset(app: &mut LightcraftApp) {
    let d = SlideSettings::default().to_json();
    let _ = app.run("slideshow.layout", d);
}

#[cfg(test)]
#[path = "slideshow_background_flow_tests.rs"]
mod slideshow_background_flow_tests;
