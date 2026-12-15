use super::Mode;
use crate::{LightcraftApp, i18n, state::RightPanel, theme::Tokens, widgets};
use egui::{Align, Rect, Sense, Ui, pos2, vec2};
use lightcraft_catalog::PhotoId;
use serde_json::json;

pub(crate) fn title(key: &str) -> &'static str {
    match key {
        "curve" => "Curve",
        "grading" => "Color Grading",
        "mixer" => "Color Mixer",
        _ => "Review spots",
    }
}

pub(crate) fn available(app: &LightcraftApp, ctx: &egui::Context) -> bool {
    super::mode(&app.ui) == Some(Mode::Develop)
        && super::layout::fits_browser(
            super::edges::body_width(ctx),
            true,
            app.ui.left_panel && app.ui.workflow.as_ref().is_some_and(|w| w.navigation.compact),
            app.ui.right_width,
        )
        && !super::arranging(&app.ui)
        && app.ui.docking.as_ref().is_none_or(|d| crate::docking::standard_columns(app, d))
}

pub(super) fn prepare(app: &mut LightcraftApp, ctx: &egui::Context) -> bool {
    let Some(key) = app.ui.workflow.as_ref().and_then(|w| w.auxiliary) else { return false };
    let valid = if key == "spots" {
        app.ui.right == RightPanel::Remove
            && app.session.active().is_some_and(|id| {
                app.ui.workflow.as_ref().and_then(|w| w.review.restore_view).is_some_and(|s| s.0 == id)
                    && app.session.develop_of(id).is_some_and(|d| !d.spots.is_empty())
            })
    } else {
        app.ui.right == RightPanel::Edit
    };
    if !valid || !available(app, ctx) {
        close(app);
        return false;
    }
    true
}

pub(crate) fn close(app: &mut LightcraftApp) {
    let Some(w) = app.ui.workflow.as_mut() else { return };
    if let Some(key) = w.auxiliary.take() {
        if let Some((id, zoom, pan)) = w.review.restore_view.take() {
            if app.session.active() == Some(id) {
                app.ui.zoom = zoom;
                app.ui.pan = pan;
            }
        } else if app.ui.flyout_open(key) {
            app.ui.toggle_flyout(key);
        }
    }
}

pub(crate) fn toggle(app: &mut LightcraftApp, key: &'static str) {
    let was = app.ui.workflow.as_ref().is_some_and(|w| w.auxiliary == Some(key));
    close(app);
    if was {
        return;
    }
    if let Some(w) = app.ui.workflow.as_mut() {
        w.auxiliary = Some(key);
        if key == "spots" {
            w.review.restore_view = app.session.active().map(|id| (id, app.ui.zoom, app.ui.pan));
        } else if !app.ui.flyout_open(key) {
            app.ui.toggle_flyout(key);
        }
    }
}

pub(super) fn show(app: &mut LightcraftApp, ui: &mut Ui, id: PhotoId, key: &str) {
    ui.spacing_mut().item_spacing.y = 0.;
    let t = Tokens::get(ui.ctx());
    let d = app.session.develop_of(id).unwrap_or_default();
    let title = if key == "mixer" && crate::is_bw(&d) { "B&W Mixer" } else { title(key) };
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(i18n::tr(title)).font(t.semibold(13.)).color(t.text));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if widgets::text_button(ui, "auxDone", i18n::tr("Done"), false).clicked() {
                    close(app);
                }
            });
        });
    });
    widgets::divider(ui);
    if key == "spots" {
        spots(app, ui, id, &d);
        return;
    }
    egui::ScrollArea::vertical().id_salt(key).auto_shrink([false, false]).show(ui, |ui| {
        crate::panels::edit::editor(app, ui, id, &d, key);
    });
}

fn spots(app: &mut LightcraftApp, ui: &mut Ui, id: PhotoId, d: &lightcraft_develop::DevelopSettings) {
    let Some(photo) = app.session.catalog.photo(id) else { return };
    let frame = lightcraft_pipeline::geometry::Frame::with_lens(
        photo.width.max(1) as usize,
        photo.height.max(1) as usize,
        d,
        true,
        photo.embedded_lens.as_deref(),
    );
    let transform = frame.norm_to_out(1000, 1000);
    let t = Tokens::get(ui.ctx());
    let n = d.spots.len();
    let current = app.session.active_spot.filter(|i| *i < n);
    let mut pick = None;
    egui::Frame::NONE.inner_margin(8).show(ui, |ui| {
        ui.horizontal(|ui| {
            if widgets::text_button(ui, "spotPrev", i18n::tr("Previous spot"), false).clicked() {
                pick = Some(current.unwrap_or(0).checked_sub(1).unwrap_or(n.saturating_sub(1)));
            }
            ui.label(format!("{} / {n}", current.map_or(0, |i| i + 1)));
            if widgets::text_button(ui, "spotNext", i18n::tr("Next spot"), false).clicked() {
                pick = Some(current.map_or(0, |i| (i + 1) % n.max(1)));
            }
        });
    });
    crate::panels::grid::request_thumb(app, id, 512, 10);
    let position = |i: usize| d.spots.get(i)?.points.first().map(|p| transform.apply(*p)).map(|q| pos2((q.x / 1000.) as f32, (q.y / 1000.) as f32));
    let previous = ui.make_persistent_id(("active-spot", id));
    let reveal = ui.data_mut(|m| {
        let old = m.get_temp::<Option<usize>>(previous);
        m.insert_temp(previous, current);
        old != Some(current)
    });
    egui::ScrollArea::vertical().id_salt(("spot-list", id)).show_rows(ui, 62., n, |ui, rows| {
        for i in rows.clone() {
            let Some(q) = position(i) else { continue };
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 62.), Sense::click());
            let name = format!(
                "{} {} · {}",
                i18n::tr("Spot"),
                i + 1,
                i18n::tr(match d.spots[i].mode {
                    lightcraft_develop::SpotMode::Remove => "Remove",
                    lightcraft_develop::SpotMode::Clone => "Clone",
                    lightcraft_develop::SpotMode::Heal => "Heal",
                    _ => "Content-Aware",
                })
            );
            widgets::announce_selected(&resp, &name, current == Some(i));
            widgets::register_response(format!("spotReview:{i}"), r, &resp);
            if current == Some(i) || resp.hovered() || resp.has_focus() {
                ui.painter().rect_filled(r, 0., if current == Some(i) { t.inset } else { t.hover });
            }
            if let Some(tex) = app.renderer.thumb(id) {
                let size = vec2(tex.size[0] as f32, tex.size[1] as f32);
                let uv_size = vec2(76., 50.) / size * size.max_elem() / 420.;
                let uv_size = uv_size.min(vec2(1., 1.));
                let center = q.clamp(pos2(0., 0.) + uv_size / 2., pos2(1., 1.) - uv_size / 2.);
                ui.painter().image(
                    tex.id(),
                    Rect::from_min_size(r.min + vec2(10., 6.), vec2(76., 50.)),
                    Rect::from_center_size(center, uv_size),
                    egui::Color32::WHITE,
                );
            }
            ui.painter().text(
                r.left_center() + vec2(99., 0.),
                egui::Align2::LEFT_CENTER,
                name,
                t.font(13.),
                if current == Some(i) { t.accent } else { t.text_label },
            );
            if current == Some(i) {
                ui.painter().vline(r.left() + 1., r.y_range(), egui::Stroke::new(2., t.accent));
            }
            if resp.clicked() {
                pick = Some(i);
            }
        }
        if reveal && let Some(i) = current {
            ui.scroll_to_rect(Rect::from_min_size(ui.max_rect().min + vec2(0., (i as f32 - rows.start as f32) * 62.), vec2(1., 62.)), None);
        }
    });
    if let Some(i) = pick
        && let Some(q) = position(i)
        && app.run("spot.select", json!({"index":i})).is_ok()
    {
        let _ = app.run("view.navigate", json!({"zoom":{"percent":100.0},"pan":[q.x.clamp(0.,1.),q.y.clamp(0.,1.)]}));
    }
}
