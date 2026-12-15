//! Window-wide transport and source identity. The tools used on the photo itself
//! belong to the canvas console, so opening a tool never adds a second title bar.
use super::Mode;
use crate::icons::{Icon, paint};
use crate::{LightcraftApp, i18n, theme::Tokens, widgets};
use egui::{Align, Layout, RichText, Ui, vec2};
use serde_json::json;

pub(super) fn execute(app: &mut LightcraftApp, ui: &Ui, id: &str) {
    if let Err(error) = app.run(id, json!({})) {
        app.toast_error(ui.ctx(), error);
    }
}

pub(super) fn key(app: &mut LightcraftApp, ui: &mut Ui, id: &str, label: &str, selected: Option<bool>, enabled: bool) {
    command_key(app, ui, id, label, selected, enabled, None);
}

/// Size the key from its translation unless it belongs to an equal-width bank.
pub(super) fn command_key(app: &mut LightcraftApp, ui: &mut Ui, id: &str, label: &str, selected: Option<bool>, enabled: bool, slot: Option<f32>) {
    let icon = match id {
        "file.addPhotos" | "version.create" => Some(Icon::Plus),
        "workspace.filmstrip" => Some(Icon::Filmstrip),
        "workspace.library" if slot.is_none() => Some(Icon::GridSquare),
        "workspace.library" if slot.is_some_and(|w| w < 44.) => Some(Icon::GridSquare),
        "workspace.develop" if slot.is_some_and(|w| w < 44.) => Some(Icon::Sliders),
        "dialog.export" => Some(Icon::Share),
        _ => None,
    };
    let style = Key { icon, selected, enabled, primary: id == "dialog.export" && enabled, width: slot };
    let response = if let (Some(w), Some(active)) = (slot, selected)
        && matches!(id, "workspace.library" | "workspace.develop")
        && w >= 44.
    {
        let (_, resp) = ui.allocate_exact_size(vec2(w, 25.), if enabled { egui::Sense::click() } else { egui::Sense::hover() });
        let text = i18n::tr(label);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, active, text));
        super::material::segment(
            ui,
            &Tokens::get(ui.ctx()),
            &resp,
            text,
            active,
            super::material::Join::at(usize::from(id == "workspace.develop"), 2),
        );
        resp
    } else {
        style.show(ui, label)
    };
    let target = if id == "workspace.library" && slot.is_none() { "returnToLibrary" } else { id };
    widgets::register_response(format!("workspace:{target}"), response.rect, &response);
    match id {
        "file.addPhotos" => widgets::register_response("icon:import", response.rect, &response),
        "dialog.export" => widgets::register_response("icon:share", response.rect, &response),
        "workspace.filmstrip" => super::strip::remember_opener(ui, response.id),
        _ => {}
    }

    if id == "develop.autoSync" && selected == Some(true) {
        response.clone().on_hover_text(i18n::tr("Turn off Auto Sync and edit only this photo"));
    }
    if response.clicked() {
        execute(app, ui, id);
    }
}

struct Key {
    icon: Option<Icon>,
    selected: Option<bool>,
    enabled: bool,
    primary: bool,
    width: Option<f32>,
}

impl Key {
    fn show(self, ui: &mut Ui, label: &str) -> egui::Response {
        let t = Tokens::get(ui.ctx());
        let compact = match label {
            "Paste from Previous" => Some("Paste Previous"),
            "Copy Edit Settings" => Some("Copy Settings"),
            "Paste Settings" => Some("Paste"),
            "Synchronize" => Some("Sync"),
            _ => None,
        };
        let label = if label == "Masking" && i18n::tr(label) == label { i18n::tr("Mask") } else { i18n::tr(label) };
        let on = self.selected == Some(true);
        let ink = if !self.enabled {
            t.text_disabled
        } else if self.primary {
            super::material::primary_ink()
        } else if on {
            t.text
        } else {
            t.text_label
        };
        let font = if on || self.primary || self.selected.is_some() { t.semibold(12.) } else { t.font(12.) };
        let limit = self.width.unwrap_or(f32::INFINITY);
        let pad = if self.selected.is_some() && self.icon.is_none() && limit < 78. { 24. } else { 8. };
        let fit = |name: &str| crate::widgets::one_line(ui.painter(), name, font.clone(), ink, (limit - pad).max(1.));
        let mut galley = fit(label);
        let elided = galley.elided;
        // Use the shorter wording only if the full translation actually overflows.
        // Keep the full action on hover and identify it to screen readers.
        let mut description = None;
        if elided && let Some(short) = compact.map(i18n::tr) {
            let alternate = fit(short);
            if !alternate.elided {
                galley = alternate;
                if !label.starts_with(short) {
                    description = Some(format!("{short} · {label}"));
                }
            }
        }
        let spoken = description.as_deref().unwrap_or(label);
        let led = self.selected.is_some() && self.icon.is_none() && self.width.is_none_or(|w| w < 78.);
        let natural = galley.size().x
            + if self.icon.is_some() {
                40.
            } else if led {
                34.
            } else {
                22.
            };
        let width = self.width.unwrap_or(natural.max(46.));
        let (r, response) = ui.allocate_exact_size(vec2(width, 28.), if self.enabled { egui::Sense::click() } else { egui::Sense::hover() });
        response.widget_info(|| match self.selected {
            Some(v) => egui::WidgetInfo::selected(egui::Role::Button, self.enabled, v, spoken),
            None => egui::WidgetInfo::labeled(egui::Role::Button, self.enabled, spoken),
        });
        let down = response.is_pointer_button_down_on();
        let fill = if self.primary {
            super::material::primary_face()
        } else if on || down {
            t.tool_active
        } else if !self.enabled {
            t.chrome
        } else {
            t.button
        };
        let fill = if response.hovered() && self.enabled { fill.lerp_to_gamma(t.text, 0.055) } else { fill };
        let p = ui.painter();
        p.add(super::material::key_face(r, fill, t.divider, down || on));
        let mut center = r.center() - vec2(0., if down || on { 0. } else { 0.5 });
        let icon_only = self.icon.is_some() && width < natural - 10.;
        if let Some(icon) = self.icon {
            let at = if icon_only { center } else { center - vec2(galley.size().x / 2. + 3., 0.) };
            paint(p, egui::Rect::from_center_size(at, vec2(15., 15.)), icon, if on { t.accent } else { ink });
            center.x += 10.;
        } else if led {
            super::material::lamp(ui, &t, center - vec2(galley.size().x / 2. + 2., 0.), on);
            center.x += 6.;
        }
        if !icon_only {
            p.with_clip_rect(r.shrink(2.)).galley(center - galley.size() / 2., galley, ink);
        }
        super::material::key_edges(ui, &t, &response, on && !led);
        if icon_only || elided { response.on_hover_text(label) } else { response }
    }
}

pub(super) fn tool_key(app: &mut LightcraftApp, ui: &mut Ui, id: &str, label: &str, active: bool, width: f32, index: usize) {
    let enabled = app.session.active().is_some();
    let (_, resp) = ui.allocate_exact_size(vec2(width, 34.), if enabled { egui::Sense::click() } else { egui::Sense::hover() });
    let label = i18n::tr(label);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, active, label));
    widgets::register_response(format!("workspace:{id}"), resp.rect, &resp);
    super::material::mode_key(ui, &Tokens::get(ui.ctx()), &resp, label, active, super::material::Join::at(index, 4));
    if resp.clicked() && !active {
        execute(app, ui, id);
    }
}

/// Cache the approved artwork per theme and egui context. No file access in the frame loop.
fn wordmark(ui: &mut Ui) {
    let dark = ui.visuals().dark_mode;
    let id = egui::Id::unique(("craftone.wordmark", dark));
    let texture = ui.ctx().data(|data| data.get_temp::<egui::TextureHandle>(id)).or_else(|| {
        let bytes: &[u8] = if dark {
            include_bytes!("../../../../docs/brand/craftone-wordmark-graphite.png")
        } else {
            include_bytes!("../../../../docs/brand/craftone-wordmark-white.png")
        };
        let image = lightcraft_codecs::decode_thumbnail(bytes, 360).ok()?.image;
        let pixels = egui::ColorImage::from_rgba_unmultiplied([image.width, image.height], image.data.as_flattened());
        let texture = ui.ctx().load_texture("Craftone", pixels, egui::TextureOptions::LINEAR);
        ui.ctx().data_mut(|data| data.insert_temp(id, texture.clone()));
        Some(texture)
    });
    if let Some(texture) = texture {
        ui.add(egui::Image::new((texture.id(), vec2(80., 17.))).alt_text("Craftone"));
    } else {
        ui.label(crate::channel::APP_NAME);
    }
}

pub(crate) fn title(app: &mut LightcraftApp, ui: &mut Ui, mode: Mode) {
    let t = Tokens::get(ui.ctx());
    let rect = ui.max_rect();
    let has_photo = app.session.active().is_some();
    let mut end = ui.new_child(egui::UiBuilder::new().id_salt("workspace-actions").max_rect(rect).layout(Layout::right_to_left(Align::Center)));
    end.spacing_mut().item_spacing.x = 0.;
    let center = ui.ctx().content_rect().center().x;
    let mut size = [i18n::tr("Library"), i18n::tr("Develop")]
        .into_iter()
        .map(|text| ui.painter().layout_no_wrap(text.to_string(), t.semibold(12.), t.text).size().x.ceil() + 28.)
        .fold(64f32, f32::max);
    let mut export = (ui.painter().layout_no_wrap(i18n::tr("Export").to_string(), t.semibold(12.), t.text).size().x + 44.).max(74.);
    let available = rect.right() - center - 36.;
    if 2. * size + export + 50. > available {
        size = 34.;
        export = 34.;
    }
    command_key(app, &mut end, "dialog.export", "Export", None, has_photo, Some(export));
    end.add_space(10.);
    command_key(app, &mut end, "workspace.develop", "Develop", Some(mode == Mode::Develop), has_photo, Some(size));
    command_key(app, &mut end, "workspace.library", "Library", Some(mode == Mode::Library), true, Some(size));
    end.add_space(10.);
    let (_, focus) = end.allocate_space(vec2(30., 28.));
    super::edges::focus(app, &mut end, focus, false);
    if super::arranging(&app.ui) && end.available_rect_before_wrap().right() - center > 132. {
        key(app, &mut end, "workspace.arrange", "Done", None, true);
    }
    let left = egui::Rect::from_min_max(rect.min, egui::pos2(center - 36., rect.bottom()));
    let mut ui = ui.new_child(egui::UiBuilder::new().id_salt("workspace-identity").max_rect(left).layout(Layout::left_to_right(Align::Center)));
    ui.set_clip_rect(ui.clip_rect().intersect(left));
    ui.spacing_mut().item_spacing.x = 8.;
    if app.native_menu {
        let r = menu_key(&mut ui);
        egui::Popup::menu(&r).show(|ui| {
            panel_menu(app, ui);
            ui.separator();
            more(app, ui);
        });
    } else {
        crate::menubar::show_in_window(app, &mut ui, 50.);
    }
    if ui.available_width() > 270. && app.session.unsaved().is_none() {
        wordmark(&mut ui);
    }
    if mode == Mode::Library {
        let (divider, _) = ui.allocate_exact_size(vec2(1., 15.), egui::Sense::hover());
        ui.painter().vline(divider.center().x, divider.y_range(), egui::Stroke::new(1., t.button));
    }
    if mode == Mode::Library && !app.ui.left_panel && ui.available_width() > 45. {
        let compact = ui.available_width() < 152.;
        command_key(app, &mut ui, "file.addPhotos", "Import Photos…", None, crate::menus::ui_enabled(app, "file.addPhotos"), compact.then_some(34.));
    }
    if let Some((_, reason)) = app.session.unsaved() {
        ui.colored_label(t.caution, i18n::tr("Not saved")).on_hover_text(reason);
    }
    if mode == Mode::Develop {
        if let Some(reason) = app.session.active().and_then(|id| app.session.catalog.photo(id)).and_then(|photo| photo.preview_only.as_ref()) {
            ui.colored_label(t.caution, i18n::tr("Preview only")).on_hover_text(reason);
        }
    } else if ui.available_width() > 70. {
        let name = crate::panels::settings::open_library_name(app).unwrap_or_else(|| i18n::tr("Library").into());
        ui.add(egui::Label::new(RichText::new(&name).font(t.semibold(13.)).color(t.text)).truncate()).on_hover_text(&name);
    }
}

pub(crate) fn menu_key(ui: &mut Ui) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let (r, resp) = ui.allocate_exact_size(vec2(28., 28.), egui::Sense::click());
    widgets::announce(&resp, i18n::tr("Menu"));
    let expanded = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
    ui.ctx().accesskit_node_builder(resp.id, |node| node.set_expanded(expanded));
    widgets::register_response("workspace:more", r, &resp);
    if resp.hovered() {
        ui.painter().rect_filled(r, 4., t.hover);
    }
    paint(ui.painter(), r.shrink(5.), Icon::Menu, t.text_label);
    super::material::key_edges(ui, &t, &resp, false);
    resp.on_hover_text(i18n::tr("Menu"))
}

pub(crate) fn panel_menu(app: &mut LightcraftApp, ui: &mut Ui) {
    ui.set_min_width(160.);
    for (id, name) in [
        ("workspace.topBar", "Top bar"),
        ("view.leftPanel", "My Photos Panel"),
        ("view.rightPanel", "Tools"),
        ("workspace.bottomBar", "Bottom bar"),
        ("workspace.arrange", "Arrange Panel"),
    ] {
        let mut on = crate::menubar::checked(app, id).unwrap_or(false);
        if ui.checkbox(&mut on, i18n::tr(name)).changed() {
            execute(app, ui, id);
            ui.close();
        }
    }
}

fn more(app: &mut LightcraftApp, ui: &mut Ui) {
    for (id, name) in [
        ("file.addPhotos", "Import Photos…"),
        ("view.back", "Back"),
        ("ui.dock.reset", "Reset Panel Layout"),
        ("panel.activity", "Activity"),
        ("app.settings", "Settings"),
        ("app.shortcuts", "Keyboard shortcuts"),
        ("app.about", "About Craftone"),
    ] {
        if ui.button(i18n::tr(name)).clicked() {
            execute(app, ui, id);
            ui.close();
        }
    }
}

/// Keep the photograph and its readout clear while previews are built. The popover
/// reuses each task's accessible progress bar, details and cancellation command.
pub(super) fn activity(app: &mut LightcraftApp, ui: &mut Ui, t: &Tokens) {
    use crate::panels::activity;
    let tasks = app.session.activity.list();
    if tasks.is_empty() {
        return;
    }
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    let Some(task) = tasks.iter().find(|task| !task.waiting && task.age_ms >= activity::SHOW_AFTER_MS) else {
        return;
    };
    let count = task.done.saturating_mul(100).checked_div(task.total).map_or_else(|| tasks.len().to_string(), |percent| format!("{percent}%"));
    let text = if ui.available_width() > 155. { i18n::tr_format!("Activity · {count}", count = count) } else { count };
    let r = ui
        .menu_button(RichText::new(text).color(t.accent), |ui| {
            ui.set_min_width(activity::WIDTH);
            egui::ScrollArea::vertical().max_height(ui.ctx().content_rect().height() * 0.6).show(ui, |ui| {
                for task in &tasks {
                    if activity::row_with_hover(ui, t, task, activity::WIDTH).0 {
                        activity::cancel(app, task.id);
                    }
                    ui.separator();
                }
            });
        })
        .response;
    widgets::register_response("workspace:activity", r.rect, &r);
    r.on_hover_text(i18n::tr(&task.label));
}
