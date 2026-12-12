use super::material;
use crate::{LightcraftApp, i18n, theme::Tokens};
use crate::{
    icons::{Icon, paint},
    state::Zoom,
    widgets,
};
use egui::{Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use lightcraft_catalog::PhotoId;
use serde_json::json;

fn shelf_map_id() -> egui::Id {
    egui::Id::unique("visible-shelf-map")
}
pub(crate) fn shelf_map_visible(ctx: &egui::Context, id: PhotoId) -> bool {
    let frame = ctx.cumulative_frame_nr();
    ctx.data(|d| d.get_temp::<(PhotoId, u64)>(shelf_map_id())) == Some((id, frame))
}

fn view_id() -> egui::Id {
    egui::Id::unique("shelf-viewport")
}

/// Cache only the normalized visible rectangle. The canvas already took care of
/// physical pixel scaling, split views, geometry and edge clamping.
pub(crate) fn remember_view(ctx: &egui::Context, id: PhotoId, area: Rect, image: Rect) {
    if !image.is_positive() {
        return;
    }
    let vis = area.intersect(image);
    let uv = |p: egui::Pos2| ((p - image.min) / image.size()).to_pos2();
    let view = Rect::from_min_max(uv(vis.min), uv(vis.max));
    let next = (id, view);
    let changed = ctx.data_mut(|d| {
        let last = d.get_temp::<(PhotoId, Rect)>(view_id());
        if last == Some(next) {
            return false;
        }
        d.insert_temp(view_id(), next);
        true
    });
    if changed {
        ctx.request_repaint();
    }
}

fn heading(ui: &mut Ui, title: &str, default: bool, trailing: f32) -> (bool, Rect) {
    let t = Tokens::get(ui.ctx());
    let key = ui.make_persistent_id(("shelf-fold", title));
    let mut open = ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(default);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::hover());
    let mut target = r;
    target.max.x -= trailing;
    let resp = ui.interact(target, key, Sense::click());
    widgets::announce_disclosure(&resp, true, open, i18n::tr(title));
    widgets::register_response(format!("shelf:{title}"), target, &resp);
    if resp.clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_temp(key, open));
    }
    let ink = if resp.hovered() { t.text } else { t.text_dim };
    material::key_edges(ui, &t, &resp, false);
    paint(
        ui.painter(),
        Rect::from_center_size(r.left_center() + vec2(9., 0.), vec2(16., 16.)),
        if open { Icon::ChevronDown } else { Icon::ChevronRight },
        ink,
    );
    let g = widgets::one_line(ui.painter(), i18n::tr(title), t.semibold(12.5), ink, (target.width() - 22.).max(1.));
    let at = r.left_center() + vec2(21., -g.size().y / 2.);
    material::rule(ui, &t, at.x + g.size().x + 7., target.right() - 3., r.center().y);
    ui.painter().galley(at, g, ink);
    (open, r)
}

pub(crate) fn navigator(app: &mut LightcraftApp, ui: &mut Ui) {
    let Some(id) = app.session.active() else { return };
    let Some(photo) = app.session.catalog.photo(id) else { return };
    let caption = photo.file_name.clone();
    let t = Tokens::get(ui.ctx());
    let fit = app.ui.zoom == Zoom::Fit;
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(11, 3)).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        let (open, head) = heading(ui, "Navigator", true, 60.);
        let zoom = match app.ui.zoom {
            Zoom::Fit => i18n::tr("Fit").to_owned(),
            Zoom::Fill => i18n::tr("Fill").to_owned(),
            Zoom::Percent(v) => format!("{v:.0}%"),
        };
        let button = Rect::from_min_max(pos2(head.right() - 58., head.top()), head.max);
        let toggle = ui.interact(button, ui.make_persistent_id("nav-zoom"), Sense::click());
        let action = if fit { "100%" } else { i18n::tr("Fit") };
        widgets::announce(&toggle, format!("{zoom} · {action}"));
        widgets::register_response("workspace:navigatorZoom", button, &toggle);
        let ink = if toggle.hovered() { t.text } else { t.text_dim };
        let g = widgets::one_line(ui.painter(), &zoom, t.semibold(12.), ink, 56.);
        ui.painter().galley(button.right_center() - vec2(g.size().x + 1., g.size().y / 2.), g, ink);
        material::key_edges(ui, &t, &toggle, false);
        if toggle.on_hover_text(action).clicked() {
            super::bar::execute(app, ui, if fit { "view.zoom100" } else { "view.zoomFit" });
        }
        if !open {
            return;
        }
        let h = (ui.available_width() * 0.62).clamp(72., 172.).min(ui.available_height() * 0.26);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h + 6.), Sense::hover());
        crate::panels::grid::request_thumb(app, id, 256, 10);
        let Some(tex) = app.renderer.thumb(id) else { return };
        let size = vec2(tex.size[0] as f32, tex.size[1] as f32);
        let scale = (r.shrink(3.).size() / size).min_elem();
        let frame = Rect::from_center_size(r.center(), size * scale);
        if ui.clip_rect().contains_rect(frame) {
            let current = ui.ctx().cumulative_frame_nr();
            ui.data_mut(|d| d.insert_temp(shelf_map_id(), (id, current)));
        }
        ui.painter().image(tex.id(), frame, Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)), Color32::WHITE);
        let response = ui.interact(frame, ui.make_persistent_id(("navigator-map", id)), Sense::click_and_drag());
        widgets::announce(&response, format!("{} · {caption} · {zoom}", i18n::tr("Navigator")));
        widgets::register_response("workspace:navigator", frame, &response);
        let viewport = ui
            .data(|d| d.get_temp::<(PhotoId, Rect)>(view_id()))
            .filter(|(owner, uv)| *owner == id && uv.is_positive() && uv.size().min_elem() < 0.999);
        if !fit && let Some((_, uv)) = viewport {
            let at = |q: egui::Pos2| frame.min + q.to_vec2() * frame.size();
            let view = Rect::from_min_max(at(uv.min), at(uv.max));
            let p = ui.painter_at(frame);
            for part in [
                Rect::from_min_max(frame.min, pos2(frame.right(), view.top())),
                Rect::from_min_max(pos2(frame.left(), view.bottom()), frame.max),
                Rect::from_min_max(pos2(frame.left(), view.top()), view.left_bottom()),
                Rect::from_min_max(view.right_top(), pos2(frame.right(), view.bottom())),
            ] {
                if part.is_positive() {
                    p.rect_filled(part, 0., Color32::from_black_alpha(83));
                }
            }
            p.rect_stroke(view, 0., Stroke::new(1., Color32::BLACK), StrokeKind::Outside);
            p.rect_stroke(view, 0., Stroke::new(1.5, Color32::WHITE), StrokeKind::Inside);
        }
        material::key_edges(ui, &t, &response, false);
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(if response.dragged() {
                egui::CursorIcon::Grabbing
            } else if fit {
                egui::CursorIcon::ZoomIn
            } else {
                egui::CursorIcon::Grab
            });
        }
        if response.double_clicked() {
            super::bar::execute(app, ui, "view.zoomFit");
        } else if response.clicked() || response.dragged() {
            let q = response.interact_pointer_pos().unwrap_or(frame.center());
            let offset_id = response.id.with("grip");
            if response.drag_started() {
                let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(q);
                let start = ((origin - frame.min) / frame.size()).to_pos2();
                let offset = viewport.filter(|(_, uv)| !fit && uv.contains(start)).map_or(egui::Vec2::ZERO, |(_, uv)| uv.center() - start);
                ui.data_mut(|d| d.insert_temp(offset_id, offset));
            }
            let offset = if response.dragged() { ui.data(|d| d.get_temp::<egui::Vec2>(offset_id)).unwrap_or_default() } else { egui::Vec2::ZERO };
            let pan = ((q - frame.min) / frame.size() + offset).clamp(egui::Vec2::ZERO, vec2(1., 1.));
            let zoom = if fit { Zoom::Percent(100.) } else { app.ui.zoom };
            if let Err(e) = app.run("view.navigate", json!({"zoom":zoom,"pan":[pan.x,pan.y]})) {
                app.toast_error(ui.ctx(), e);
            }
        }
    });
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) enum SourcePage {
    #[default]
    Catalog,
    Folders,
    Keywords,
}
pub(crate) fn source_sections(app: &LightcraftApp, section: crate::sidebar::SidebarSection) -> bool {
    use crate::sidebar::SidebarSection as Section;
    let Some(w) = &app.ui.workflow else { return true };
    match w.source_page {
        SourcePage::Catalog => matches!(section, Section::Albums | Section::ByDate),
        SourcePage::Folders => matches!(section, Section::Folders | Section::Local),
        SourcePage::Keywords => section == Section::Keywords,
    }
}
pub(crate) fn sources(app: &mut LightcraftApp, ui: &mut Ui) -> egui::Response {
    let Some(w) = app.ui.workflow.as_mut() else {
        return ui.allocate_response(vec2(0., 0.), Sense::hover());
    };
    if app.ui.reveal_folder.is_some() {
        w.source_page = SourcePage::Folders;
    }
    if app.ui.reveal_album.is_some() {
        w.source_page = SourcePage::Catalog;
    }
    if app.ui.reveal_keyword.is_some() {
        w.source_page = SourcePage::Keywords;
    }
    let t = Tokens::get(ui.ctx());
    let response = egui::Frame::NONE
        .fill(t.chrome)
        .inner_margin(egui::Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                let width = ui.available_width() / 3.;
                ui.spacing_mut().item_spacing = vec2(0., 2.);
                for (i, (id, label, page)) in [
                    ("catalog", "Library", SourcePage::Catalog),
                    ("folders", "Folders", SourcePage::Folders),
                    ("keywords", "Keywords", SourcePage::Keywords),
                ]
                .into_iter()
                .enumerate()
                {
                    let r = tab(ui, label, w.source_page == page, width, i);
                    crate::widgets::register_response(format!("button:{id}"), r.rect, &r);
                    if r.clicked() {
                        w.source_page = page;
                    }
                }
            });
        })
        .response;
    crate::widgets::register_response("sidebarTitle", response.rect, &response);
    response
}

fn tab(ui: &mut Ui, label: &str, on: bool, width: f32, index: usize) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let label = i18n::tr(label);
    let (_, resp) = ui.allocate_exact_size(vec2(width, 33.), Sense::click());
    crate::widgets::announce_selected(&resp, label, on);
    super::material::mode_key(ui, &t, &resp, label, on, super::material::Join::at(index, 3));
    resp
}

fn saved_row(ui: &mut Ui, name: &str, current: bool, icon: crate::icons::Icon) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::click());
    crate::widgets::announce_selected(&response, name, current);
    if ui.is_rect_visible(r) {
        let p = ui.painter();
        if current {
            p.rect_filled(r, 1., t.tool_active);
            p.rect_filled(Rect::from_min_size(r.min, vec2(2., r.height())), 0., t.accent);
        } else if response.hovered() {
            p.rect_filled(r, 1., t.hover);
        }
        let ink = if current { t.text } else { t.text_label };
        crate::icons::paint(
            p,
            Rect::from_center_size(r.left_center() + vec2(16., 0.), vec2(14., 14.)),
            if current { crate::icons::Icon::Check } else { icon },
            ink,
        );
        let g = crate::widgets::one_line(p, name, if current { t.semibold(12.) } else { t.font(12.) }, ink, r.width() - 36.);
        p.galley(r.left_center() + vec2(30., -g.size().y / 2.), g, ink);
        super::material::key_edges(ui, &t, &response, false);
    }
    response.on_hover_text(name)
}

pub(crate) fn develop_shelf(app: &mut LightcraftApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let height = ui.available_height();
    let Some(photo) = app.session.active().and_then(|id| app.session.catalog.photo(id).cloned()) else { return };
    egui::ScrollArea::vertical().id_salt("edit-shelf").auto_shrink([false, false]).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 2.;
        if !app.ui.presets && app.ui.workflow.as_ref().is_some_and(|w| w.presets_folded) {
            if crate::widgets::section_header(ui, "shelf-presets", "Presets", false, None).0.clicked() {
                let _ = app.run("panel.presets", serde_json::json!({}));
            }
        } else if !app.ui.presets {
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), {
                    let reserve = 175. + (photo.versions.len().min(3) as f32) * 26. + (photo.history.len().saturating_sub(1).min(3) as f32) * 26.;
                    let room = (height - reserve).clamp(138., 490.);
                    if app.ui.preset_thumbs { room } else { 103. + ((room - 103.) / 32.).floor() * 32. }
                }),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    crate::panels::presets::show(app, ui);
                },
            );
        }
        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(11, 5)).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            if heading(ui, "Versions", true, 0.).0 {
                super::bar::command_key(app, ui, "version.create", "Create Version", None, true, Some(ui.available_width()));
                for (i, v) in photo.versions.iter().enumerate().rev() {
                    let response = saved_row(ui, &v.name, *v.settings == *photo.develop, crate::icons::Icon::Single);
                    crate::widgets::context_menu(&response, |ui| crate::panels::right::copy_saved(app, ui, photo.id, i, false));
                    if response.clicked()
                        && let Err(e) = app.run("version.restore", serde_json::json!({"index":i}))
                    {
                        app.toast_error(ui.ctx(), e);
                    }
                }
            }
            crate::widgets::divider(ui);
            if heading(ui, "History", true, 0.).0 {
                if photo.history.is_empty() {
                    ui.label(egui::RichText::new(i18n::tr("No edits yet.")).font(t.font(12.)).color(t.text_dim));
                }
                crate::panels::right::earlier_edits(app, ui, &photo);
                egui::ScrollArea::vertical().id_salt("shelf-history").max_height(154.).show(ui, |ui| {
                    for (i, h) in photo.history.iter().enumerate().rev() {
                        let response = saved_row(
                            ui,
                            &i18n::history_label(&h.label, &app.session.presets),
                            photo.history_index() == Some(i),
                            crate::icons::Icon::Clock,
                        );
                        crate::widgets::context_menu(&response, |ui| crate::panels::right::copy_saved(app, ui, photo.id, i, true));
                        if response.clicked()
                            && let Err(e) = app.run("history.restore", serde_json::json!({"index":i}))
                        {
                            app.toast_error(ui.ctx(), e);
                        }
                    }
                });
            }
            crate::widgets::divider(ui);
            if heading(ui, "Albums", false, 0.).0 {
                ui.allocate_ui_with_layout(vec2(ui.available_width(), height.max(216.) * 0.65), egui::Layout::top_down(egui::Align::Min), |ui| {
                    crate::panels::left::show(app, ui)
                });
            }
        });
    });
}
