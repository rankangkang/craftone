//! Settings › Slideshow: Layout, Options and Backdrop, plus the live slide preview.
//!
//! The view is engine- and raster-free: the host supplies the look being previewed and returns
//! the current preview texture `(TextureId, Vec2)` from a render callback. The host owns
//! debounce, slide jobs, title composition and GPU uploads.

use egui::{Align2, Color32, Rect, Sense, Stroke, TextureId, Ui, Vec2, pos2, vec2};
use lightcraft_workspace_api::settings::{
    LAYOUT_SHADOW_MAX, LayoutAction, LayoutSliderKey, MARGIN_MAX, STROKE_MAX, SlideAspect, SlideSettings, SlideshowLook, slide_cell,
};

use crate::labels::Labels;
use crate::registry;
use crate::text_button;
use crate::theme::Tokens;

use super::PageChrome;
use super::controls::{self, check, check_enabled, choices, heading, hint, row};

/// Seconds the layout must stay unchanged before the preview is rendered again.
pub const DEBOUNCE: f64 = 0.15;
/// The preview's greatest width in points (less where the room is narrower).
pub const PREVIEW_W: f32 = 300.0;
/// The least tall the preview is drawn.
pub const PREVIEW_MIN_H: f32 = 80.0;

pub const KEYS: &[&str] = &[
    "Layout",
    "Link all margins",
    "Margins",
    "Left",
    "Right",
    "Top",
    "Bottom",
    "Margins are a share of the slide's shorter side, so slides look the same on any screen.",
    "Show guides",
    "Aspect preview",
    "Screen",
    "16:9",
    "4:3",
    "Options",
    "Zoom to fill frame",
    "Stroke border",
    "Colour",
    "Width",
    "Cast shadow",
    "Opacity",
    "Offset",
    "Radius",
    "Angle",
    "Backdrop",
    "Background colour",
    "Colour wash",
    "Background image",
    "Photo",
    "Use selected photo",
    "(not in the library)",
    "Select a photo, then turn this on to fill the slide behind every photo with it.",
    "Reset layout",
    "Preview",
    "Select a photo to preview its slide",
    "Rendering…",
    "The selected photo as a slide. Playback fills the screen; the aspect preview only changes this preview.",
    "This screen is off: turn it on under Titles to play it.",
    "The intro screen, before the first photo.",
    "The ending screen, after the last photo.",
    "Red",
    "Green",
    "Blue",
    "Hex",
];

/// Host-supplied data for the background-photo controls.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LayoutHost {
    pub active_photo: Option<u64>,
    /// The file name of the photo named by `SlideSettings::background_image`, when in the library.
    pub background_name: Option<String>,
}

#[derive(Clone, Copy)]
enum Unit {
    Percent,
    Degrees,
}

fn colour(ui: &mut Ui, labels: &Labels, id: &str, label: &str, value: [u8; 3]) -> Option<[u8; 3]> {
    let channels = ["Red", "Green", "Blue"].map(|key| labels.text(key));
    controls::colour(ui, controls::owner(id), id, labels.text(label), channels, labels.text("Hex"), value)
}

fn toggle(
    ui: &mut Ui,
    labels: &Labels,
    id: &str,
    value: bool,
    label: &str,
    change: impl FnOnce(bool) -> LayoutAction,
    actions: &mut Vec<LayoutAction>,
) -> bool {
    let mut on = value;
    if check(ui, &format!("settings.{id}"), &mut on, labels.text(label)) {
        actions.push(change(on));
    }
    on
}

struct SliderSpec<'a> {
    id: &'a str,
    label: &'a str,
    key: LayoutSliderKey,
    value: f64,
    max: f64,
    unit: Unit,
}

fn slider(ui: &mut Ui, labels: &Labels, spec: SliderSpec<'_>, actions: &mut Vec<LayoutAction>) {
    let SliderSpec { id, label, key, value, max, unit } = spec;
    let (k, lo, hi, suffix) = match unit {
        Unit::Percent => (100.0, 0.0, max * 100.0, "%"),
        Unit::Degrees => (1.0, -180.0, 180.0, "°"),
    };
    let shape = controls::Shape { label: labels.text(label), lo, hi, unit: suffix, step: 0.1, log: false };
    for step in controls::slider(ui, controls::owner(id), id, &shape, value * k) {
        match step {
            controls::Step::Begin(_) | controls::Step::End => {}
            controls::Step::Preview(v) => actions.push(LayoutAction::Preview(key, v / k)),
            controls::Step::Save(v) => actions.push(LayoutAction::Set(key, v / k)),
        }
    }
}

fn background_photo_section(ui: &mut Ui, t: &Tokens, labels: &Labels, state: &SlideSettings, host: &LayoutHost, actions: &mut Vec<LayoutAction>) {
    let on = state.background_image.is_some();
    let enabled = on || host.active_photo.is_some();
    let mut next = on;
    if check_enabled(ui, "settings.slideshowBackgroundImage", &mut next, labels.text("Background image"), enabled) {
        actions.push(LayoutAction::SetBackgroundImage(if next { host.active_photo } else { None }));
    }
    if let Some(bid) = state.background_image {
        let name = host.background_name.clone().unwrap_or_else(|| labels.text("(not in the library)").to_owned());
        row(ui, t, labels.text("Photo"), |ui| {
            ui.label(egui::RichText::new(name).color(t.text));
            if let Some(active) = host.active_photo.filter(|active| *active != bid) {
                let used = text_button::show(ui, "slideshowUseSelected", labels.text("Use selected photo"), false);
                if used.clicked() && controls::live(ui) && ui.is_enabled() {
                    actions.push(LayoutAction::SetBackgroundImage(Some(active)));
                }
            }
        });
        row(ui, t, labels.text("Opacity"), |ui| {
            slider(
                ui,
                labels,
                SliderSpec {
                    id: "slideshowBackgroundOpacity",
                    label: "Opacity",
                    key: LayoutSliderKey::BackgroundOpacity,
                    value: state.background_opacity,
                    max: 1.0,
                    unit: Unit::Percent,
                },
                actions,
            );
        });
    } else {
        hint(ui, t, labels.text("Select a photo, then turn this on to fill the slide behind every photo with it."));
    }
}

/// The public background-photo controls, shared by the sections below and direct host flows.
pub fn background_photo_controls(ui: &mut Ui, t: &Tokens, labels: &Labels, state: &SlideSettings, host: &LayoutHost) -> Vec<LayoutAction> {
    let mut actions = Vec::new();
    background_photo_section(ui, t, labels, state, host, &mut actions);
    actions
}

/// The Reset layout button; true when it was activated on a live, enabled pass.
pub fn reset_layout_button(ui: &mut Ui, labels: &Labels) -> bool {
    ui.add_space(4.0);
    let clicked = text_button::show(ui, "slideshowResetLayout", labels.text("Reset layout"), false).clicked();
    clicked && controls::live(ui) && ui.is_enabled()
}

/// Draw the Layout, Options and Backdrop sections and return their typed actions.
pub fn sections(ui: &mut Ui, t: &Tokens, labels: &Labels, chrome: PageChrome, state: &mut SlideSettings, host: &LayoutHost) -> Vec<LayoutAction> {
    let mut actions = Vec::new();
    heading(ui, t, "Layout", labels.text("Layout"));
    let linked = toggle(ui, labels, "slideshowLinkMargins", state.link_margins, "Link all margins", LayoutAction::SetLinkMargins, &mut actions);
    if linked {
        row(ui, t, labels.text("Margins"), |ui| {
            slider(
                ui,
                labels,
                SliderSpec {
                    id: "slideshowMargins",
                    label: "Margins",
                    key: LayoutSliderKey::MarginLeft,
                    value: state.margin_left,
                    max: MARGIN_MAX,
                    unit: Unit::Percent,
                },
                &mut actions,
            );
        });
    } else {
        for (id, key, label, value) in [
            ("slideshowMarginLeft", LayoutSliderKey::MarginLeft, "Left", state.margin_left),
            ("slideshowMarginRight", LayoutSliderKey::MarginRight, "Right", state.margin_right),
            ("slideshowMarginTop", LayoutSliderKey::MarginTop, "Top", state.margin_top),
            ("slideshowMarginBottom", LayoutSliderKey::MarginBottom, "Bottom", state.margin_bottom),
        ] {
            row(ui, t, labels.text(label), |ui| {
                slider(ui, labels, SliderSpec { id, label, key, value, max: MARGIN_MAX, unit: Unit::Percent }, &mut actions);
            });
        }
    }
    hint(ui, t, labels.text("Margins are a share of the slide's shorter side, so slides look the same on any screen."));
    toggle(ui, labels, "slideshowGuides", state.show_guides, "Show guides", LayoutAction::SetShowGuides, &mut actions);
    row(ui, t, labels.text("Aspect preview"), |ui| {
        let before = state.aspect;
        let mut aspect = before;
        let options =
            [(SlideAspect::Screen, labels.text("Screen")), (SlideAspect::Wide, labels.text("16:9")), (SlideAspect::Standard, labels.text("4:3"))];
        if choices(ui, "settingsSlideshowAspect", &options, &mut aspect, chrome.workspace) {
            state.aspect = aspect;
            actions.push(LayoutAction::SetAspect(aspect));
        }
    });

    ui.add_space(6.0);
    heading(ui, t, "Options", labels.text("Options"));
    toggle(ui, labels, "slideshowZoomToFill", state.zoom_to_fill, "Zoom to fill frame", LayoutAction::SetZoomToFill, &mut actions);
    if toggle(ui, labels, "slideshowStroke", state.stroke_border, "Stroke border", LayoutAction::SetStrokeBorder, &mut actions) {
        row(ui, t, labels.text("Colour"), |ui| {
            if let Some(c) = colour(ui, labels, "slideshowStrokeColor", "Colour", state.stroke_color) {
                state.stroke_color = c;
                actions.push(LayoutAction::SetStrokeColor(c));
            }
        });
        row(ui, t, labels.text("Width"), |ui| {
            slider(
                ui,
                labels,
                SliderSpec {
                    id: "slideshowStrokeWidth",
                    label: "Width",
                    key: LayoutSliderKey::StrokeWidth,
                    value: state.stroke_width,
                    max: STROKE_MAX,
                    unit: Unit::Percent,
                },
                &mut actions,
            );
        });
    }
    if toggle(ui, labels, "slideshowShadow", state.cast_shadow, "Cast shadow", LayoutAction::SetCastShadow, &mut actions) {
        row(ui, t, labels.text("Opacity"), |ui| {
            slider(
                ui,
                labels,
                SliderSpec {
                    id: "slideshowShadowOpacity",
                    label: "Opacity",
                    key: LayoutSliderKey::ShadowOpacity,
                    value: state.shadow_opacity,
                    max: 1.0,
                    unit: Unit::Percent,
                },
                &mut actions,
            );
        });
        row(ui, t, labels.text("Offset"), |ui| {
            slider(
                ui,
                labels,
                SliderSpec {
                    id: "slideshowShadowOffset",
                    label: "Offset",
                    key: LayoutSliderKey::ShadowOffset,
                    value: state.shadow_offset,
                    max: LAYOUT_SHADOW_MAX,
                    unit: Unit::Percent,
                },
                &mut actions,
            );
        });
        row(ui, t, labels.text("Radius"), |ui| {
            slider(
                ui,
                labels,
                SliderSpec {
                    id: "slideshowShadowRadius",
                    label: "Radius",
                    key: LayoutSliderKey::ShadowRadius,
                    value: state.shadow_radius,
                    max: LAYOUT_SHADOW_MAX,
                    unit: Unit::Percent,
                },
                &mut actions,
            );
        });
        row(ui, t, labels.text("Angle"), |ui| {
            slider(
                ui,
                labels,
                SliderSpec {
                    id: "slideshowShadowAngle",
                    label: "Angle",
                    key: LayoutSliderKey::ShadowAngle,
                    value: state.shadow_angle,
                    max: 180.0,
                    unit: Unit::Degrees,
                },
                &mut actions,
            );
        });
    }

    ui.add_space(6.0);
    heading(ui, t, "Backdrop", labels.text("Backdrop"));
    row(ui, t, labels.text("Background colour"), |ui| {
        if let Some(c) = colour(ui, labels, "slideshowBackdropColor", "Background colour", state.backdrop_color) {
            state.backdrop_color = c;
            actions.push(LayoutAction::SetBackdropColor(c));
        }
    });
    if toggle(ui, labels, "slideshowWash", state.color_wash, "Colour wash", LayoutAction::SetColorWash, &mut actions) {
        row(ui, t, labels.text("Colour"), |ui| {
            if let Some(c) = colour(ui, labels, "slideshowWashColor", "Colour", state.wash_color) {
                state.wash_color = c;
                actions.push(LayoutAction::SetWashColor(c));
            }
        });
        row(ui, t, labels.text("Opacity"), |ui| {
            slider(
                ui,
                labels,
                SliderSpec {
                    id: "slideshowWashOpacity",
                    label: "Opacity",
                    key: LayoutSliderKey::WashOpacity,
                    value: state.wash_opacity,
                    max: 1.0,
                    unit: Unit::Percent,
                },
                &mut actions,
            );
        });
        row(ui, t, labels.text("Angle"), |ui| {
            slider(
                ui,
                labels,
                SliderSpec {
                    id: "slideshowWashAngle",
                    label: "Angle",
                    key: LayoutSliderKey::WashAngle,
                    value: state.wash_angle,
                    max: 180.0,
                    unit: Unit::Degrees,
                },
                &mut actions,
            );
        });
    }
    background_photo_section(ui, t, labels, state, host, &mut actions);
    if reset_layout_button(ui, labels) {
        actions.push(LayoutAction::Reset);
    }
    actions
}

/// The current texture supplied by the host for the preview.
#[derive(Clone, Copy, Debug)]
pub struct PreviewFrame {
    pub id: TextureId,
    pub size: Vec2,
}

/// What the host needs to render the preview this pass.
#[derive(Clone, Copy, Debug)]
pub struct PreviewRender {
    pub width: usize,
    pub height: usize,
    pub title: Option<lightcraft_workspace_api::settings::SlideTitle>,
}

/// The host's preview look, geometry inputs and texture callback.
pub struct PreviewHost<'a> {
    pub look: &'a SlideshowLook,
    pub own_aspect: SlideAspect,
    pub screen_aspect: f64,
    pub active_photo: Option<u64>,
    pub template_note: Option<String>,
    pub render: &'a mut dyn FnMut(PreviewRender) -> Option<PreviewFrame>,
}

fn fit_texture_rect(area: Rect, size: Vec2) -> Rect {
    let (w, h) = (size.x.max(1.0), size.y.max(1.0));
    let scale = (area.width() / w).min(area.height() / h);
    Rect::from_center_size(area.center(), vec2(w * scale, h * scale))
}

/// Draw the live slide preview, delegating render requests and texture supply to the host.
pub fn preview(ui: &mut Ui, t: &Tokens, labels: &Labels, chrome: PageChrome, max_h: f32, host: &mut PreviewHost<'_>) {
    heading(ui, t, "Preview", labels.text("Preview"));
    let ratio = host.look.layout.aspect.ratio(host.screen_aspect) as f32;
    let own = host.own_aspect.ratio(host.screen_aspect) as f32;
    let w = ui.available_width().clamp(1.0, PREVIEW_W);
    let room_h = (w / own).clamp(PREVIEW_MIN_H, 320.0).min(max_h.max(PREVIEW_MIN_H));
    let (room, _) = ui.allocate_exact_size(vec2(w, room_h), Sense::hover());
    let (fit_w, fit_h) = if ratio >= w / room_h { (w, w / ratio) } else { (room_h * ratio, room_h) };
    let rect = Rect::from_center_size(room.center(), vec2(fit_w, fit_h));
    if controls::live(ui) {
        registry::register(ui, "slideshow:preview", rect);
    }
    let p = ui.painter_at(room.expand(1.0));
    p.rect_stroke(rect, 0.0, Stroke::new(1.0, t.text_dim.gamma_multiply(0.5)), egui::StrokeKind::Outside);
    super::slide_titles::preview_choice_in(ui, labels, chrome);
    if let Some(note) = &host.template_note {
        let galley = ui.painter().layout(note.clone(), t.font(11.0), Color32::WHITE, (room.width() - 8.0).max(1.0));
        let band = Rect::from_min_size(
            pos2(room.left(), (room.bottom() - galley.size().y - 6.0).max(room.top())),
            vec2(room.width(), galley.size().y + 6.0),
        );
        let paint = ui
            .ctx()
            .layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("settingsSlideshowTemplateSaid")))
            .with_clip_rect(room.intersect(ui.clip_rect()));
        paint.rect_filled(band, 0.0, Color32::from_black_alpha(190));
        paint.galley(pos2(band.left() + 4.0, band.top() + 3.0), galley, Color32::WHITE);
    }

    let ppp = ui.ctx().pixels_per_point();
    let (pw, ph) = (((rect.width() * ppp).round() as usize).max(16), ((rect.height() * ppp).round() as usize).max(16));
    let live = controls::live(ui);
    let title = super::slide_titles::preview_shows(ui.ctx());
    if let Some(title) = title {
        let screen = host.look.titles.screen(title);
        let frame = live.then(|| (host.render)(PreviewRender { width: pw, height: ph, title: Some(title) })).flatten();
        match frame {
            Some(frame) => {
                let drawn = fit_texture_rect(rect, frame.size);
                p.image(frame.id, drawn, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            None => {
                let c = screen.color;
                p.rect_filled(rect, 0.0, Color32::from_rgb(c[0], c[1], c[2]));
                p.text(rect.center(), Align2::CENTER_CENTER, labels.text("Rendering…"), t.font(11.5), Color32::from_gray(200));
            }
        }
        let note = match (title, screen.enabled) {
            (_, false) => "This screen is off: turn it on under Titles to play it.",
            (lightcraft_workspace_api::settings::SlideTitle::Intro, true) => "The intro screen, before the first photo.",
            (lightcraft_workspace_api::settings::SlideTitle::Ending, true) => "The ending screen, after the last photo.",
        };
        hint(ui, t, labels.text(note));
        return;
    }
    if host.active_photo.is_none() {
        let c = host.look.layout.backdrop_color;
        p.rect_filled(rect, 0.0, Color32::from_rgb(c[0], c[1], c[2]));
        p.text(rect.center(), Align2::CENTER_CENTER, labels.text("Select a photo to preview its slide"), t.font(11.5), Color32::from_gray(200));
        return;
    }
    let frame = live.then(|| (host.render)(PreviewRender { width: pw, height: ph, title: None })).flatten();
    let render_hint = "The selected photo as a slide. Playback fills the screen; the aspect preview only changes this preview.";
    let Some(frame) = frame else {
        let c = host.look.layout.backdrop_color;
        p.rect_filled(rect, 0.0, Color32::from_rgb(c[0], c[1], c[2]));
        p.text(rect.center(), Align2::CENTER_CENTER, labels.text("Rendering…"), t.font(11.5), Color32::from_gray(200));
        hint(ui, t, labels.text(render_hint));
        return;
    };
    let drawn = fit_texture_rect(rect, frame.size);
    p.image(frame.id, drawn, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    if host.look.layout.show_guides {
        let tw = frame.size.x.round().max(1.0) as usize;
        let th = frame.size.y.round().max(1.0) as usize;
        let cell = slide_cell(&host.look.layout, tw, th);
        let kx = drawn.width() / frame.size.x.max(1.0);
        let ky = drawn.height() / frame.size.y.max(1.0);
        let stroke = Stroke::new(1.0, Color32::from_rgba_unmultiplied(120, 170, 255, 200));
        for gx in [drawn.left() + cell.x0 as f32 * kx, drawn.left() + cell.x1 as f32 * kx] {
            p.line_segment([pos2(gx, drawn.top()), pos2(gx, drawn.bottom())], stroke);
        }
        for gy in [drawn.top() + cell.y0 as f32 * ky, drawn.top() + cell.y1 as f32 * ky] {
            p.line_segment([pos2(drawn.left(), gy), pos2(drawn.right(), gy)], stroke);
        }
    }
    hint(ui, t, labels.text(render_hint));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_cover_the_layout_sections_and_preview() {
        for key in ["Layout", "Options", "Backdrop", "Preview", "Reset layout"] {
            assert!(KEYS.contains(&key), "{key}");
        }
    }
}
