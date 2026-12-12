use super::{LightcraftApp, MergeDialog};
use crate::i18n::{tr, tr_format};
use lightcraft_engine::merge::Comparison;
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Inspect {
    pub images: Option<Box<Comparison>>,
    pub center: Option<[f64; 2]>,
    pub size: [usize; 2],
}

pub(super) fn controls(app: &mut LightcraftApp, ui: &mut egui::Ui, opts: &mut MergeDialog) {
    let mut compare = opts.inspect_source.is_some();
    let toggle = ui.checkbox(&mut compare, tr("Compare at 100%"));
    crate::widgets::register(ui, "merge.compare", toggle.rect);
    if toggle.changed() {
        opts.inspect_source = if compare {
            app.merge.brush.enabled = false;
            app.merge.inspect.center = app.merge.zoom.map(|(x, y)| [f64::from(x), f64::from(y)]);
            let allowed = |i: &usize| Some(*i) != opts.dark_frame && !opts.disabled.contains(i);
            let middle = app.merge.ids.len() / 2 + 1;
            (1..=app.merge.ids.len()).filter(allowed).min_by_key(|i| i.abs_diff(middle))
        } else {
            None
        };
    }
    if let Some(current) = opts.inspect_source {
        let name = |i: usize| {
            app.merge
                .ids
                .get(i - 1)
                .and_then(|id| app.session.catalog.photo(*id))
                .map(|p| format!("{i} · {}", p.file_name))
                .unwrap_or_else(|| tr("Missing source").to_owned())
        };
        let combo = crate::widgets::combo_box("inspect-source").width(190.0).selected_text(name(current)).show_ui(ui, |ui| {
            for i in 1..=app.merge.ids.len() {
                ui.add_enabled_ui(Some(i) != opts.dark_frame && !opts.disabled.contains(&i), |ui| {
                    ui.selectable_value(&mut opts.inspect_source, Some(i), name(i))
                });
            }
        });
        crate::widgets::name_combo(&combo.response, tr("Comparison source"));
        ui.label(tr("Source on the left, result on the right. Drag either pane or use the arrow keys to pan."));
    }
}

pub(super) fn draw(app: &mut LightcraftApp, ui: &mut egui::Ui, resp: &egui::Response, rect: egui::Rect) {
    let state = &mut app.merge.inspect;
    let (Some(images), Some((tex, sz, _, _))) = (&state.images, &mut app.merge.preview) else { return };
    let ppp = ui.ctx().pixels_per_point();
    let pane = [(0.5 * rect.width() * ppp).round() as usize, (rect.height() * ppp).round() as usize];
    let mut center = state.center.unwrap_or([0.5, 0.5]);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Pan linked source and result at 100%")));
    if resp.hovered() {
        ui.ctx().set_cursor_icon(if resp.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
    }
    if resp.clicked() || resp.drag_started() {
        resp.request_focus();
    }
    let mut motion = if resp.dragged() { -resp.drag_delta() * ppp } else { egui::Vec2::ZERO };
    if resp.has_focus() {
        use egui::Key;
        for (key, d) in [(Key::ArrowLeft, [-1.0, 0.0]), (Key::ArrowRight, [1.0, 0.0]), (Key::ArrowUp, [0.0, -1.0]), (Key::ArrowDown, [0.0, 1.0])] {
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key)) {
                motion += egui::vec2(d[0], d[1]) * 32.0;
            }
        }
    }
    center[0] = (center[0] + f64::from(motion.x) / images.master.width as f64).clamp(0.0, 1.0);
    center[1] = (center[1] + f64::from(motion.y) / images.master.height as f64).clamp(0.0, 1.0);
    if state.size != pane || state.center != Some(center) {
        let mut img = images.view(center, pane);
        if let Some(display) = app.renderer.display()
            && let Err(e) = display.profile.from_srgb(&mut img)
        {
            log::warn!("display profile: {e}");
        }
        let size = [img.width, img.height];
        let color = Arc::new(egui::ColorImage::from_rgba_unmultiplied(size, &img.as_bytes()));
        tex.set(color.clone(), egui::TextureOptions::NEAREST);
        *sz = size;
        app.merge.preview_pixels = Some(color);
        state.size = pane;
        state.center = Some(center);
    }
    let t = crate::theme::Tokens::get(ui.ctx());
    let size = egui::vec2(sz[0] as f32, sz[1] as f32) / ppp;
    let area = egui::Rect::from_center_size(rect.center(), size);
    ui.painter_at(rect).image(tex.id(), area, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
    ui.painter().vline(rect.center().x, rect.y_range(), egui::Stroke::new(1.0, t.text_dim));
    if resp.has_focus() {
        ui.painter().rect_stroke(rect, 0.0, egui::Stroke::new(2.0, t.accent), egui::StrokeKind::Inside);
    }
    if images.source_point(center).is_none() {
        ui.label(tr("The selected source does not cover this point."));
    }
    ui.label(tr_format!("Source · Result at 100% · position {:.1}%, {:.1}%", center[0] * 100.0, center[1] * 100.0));
}
