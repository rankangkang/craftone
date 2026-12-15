//! Window-wide transport and source identity. The tools used on the photo itself
//! belong to the canvas console, so opening a tool never adds a second title bar.
use super::Mode;
use crate::icons::{Icon, paint};
use crate::{LightcraftApp, i18n, theme::Tokens, widgets};
use egui::{RichText, Ui, vec2};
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
    let style = Key { icon: icon.is_some(), selected, enabled, primary: id == "dialog.export" && enabled, width: slot };
    let compact = match label {
        "Paste from Previous" => Some("Paste Previous"),
        "Copy Edit Settings" => Some("Copy Settings"),
        "Paste Settings" => Some("Paste"),
        "Synchronize" => Some("Sync"),
        _ => None,
    };
    let label = if label == "Masking" && i18n::tr(label) == label { i18n::tr("Mask") } else { i18n::tr(label) };
    let segment = match id {
        "workspace.library" => Some(0),
        "workspace.develop" => Some(1),
        _ => None,
    };
    let t = super::sheet::palette(ui, &Tokens::get(ui.ctx()));
    let shown = style.show(ui, &t, label, compact.map(i18n::tr), segment);
    glyph(ui, &shown, icon);
    let response = shown.response;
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

use lightcraft_workspace_ui::bar::{self, Action, Key, Shown};
fn glyph(ui: &Ui, shown: &Shown, icon: Option<Icon>) {
    if let (Some((rect, ink)), Some(icon)) = (shown.glyph, icon) {
        paint(ui.painter(), rect, icon, ink);
    }
}
fn title_action(app: &mut LightcraftApp, ui: &Ui, action: Action, shown: Shown) {
    let (cmd, icon, alias) = match action {
        Action::Library => ("workspace.library", Some(Icon::GridSquare), None),
        Action::Develop => ("workspace.develop", Some(Icon::Sliders), None),
        Action::Panels => ("view.allPanels", None, None),
        Action::Done => ("workspace.arrange", None, None),
        Action::Export => ("dialog.export", Some(Icon::Share), Some("icon:share")),
        Action::Import => ("file.addPhotos", Some(Icon::Plus), Some("icon:import")),
    };
    glyph(ui, &shown, icon);
    let response = shown.response;
    let name = if action == Action::Panels { "workspace:allPanels".into() } else { format!("workspace:{cmd}") };
    widgets::register_response(name, response.rect, &response);
    if let Some(alias) = alias {
        widgets::register_response(alias, response.rect, &response);
    }
    if response.clicked() {
        execute(app, ui, cmd);
        ui.ctx().request_repaint();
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
    let style = super::sheet::palette(ui, &t);
    let model = bar::Title {
        library: mode == Mode::Library,
        has_photo: app.session.active().is_some(),
        arranging: super::arranging(&app.ui),
        library_label: i18n::tr("Library"),
        develop_label: i18n::tr("Develop"),
        export_label: i18n::tr("Export"),
        panels_label: &format!("{} · {}", i18n::tr("Panels"), i18n::tr("Minimize")),
        done_label: i18n::tr("Done"),
    };
    let (mut identity, outputs) = bar::title(ui, &style, model);
    for (action, shown) in outputs {
        title_action(app, ui, action, shown);
    }
    let ui = &mut identity;
    if app.native_menu {
        let r = menu_key(ui);
        egui::Popup::menu(&r).show(|ui| {
            panel_menu(app, ui);
            ui.separator();
            more(app, ui);
        });
    } else {
        crate::menubar::show_in_window(app, ui, 50.);
    }
    if ui.available_width() > 270. && app.session.unsaved().is_none() {
        wordmark(ui);
    }
    let name = (mode == Mode::Library).then(|| crate::panels::settings::open_library_name(app).unwrap_or_else(|| i18n::tr("Library").into()));
    let preview = app
        .session
        .active()
        .filter(|_| mode == Mode::Develop)
        .and_then(|id| app.session.catalog.photo(id))
        .and_then(|photo| photo.preview_only.as_deref())
        .map(|why| (i18n::tr("Preview only"), why));
    let model = bar::Identity {
        library_name: name.as_deref(),
        left: app.ui.left_panel,
        import_enabled: !app.ui.left_panel && crate::menus::ui_enabled(app, "file.addPhotos"),
        import_label: i18n::tr("Import Photos…"),
        unsaved: app.session.unsaved().map(|(_, why)| (i18n::tr("Not saved"), why)),
        preview,
    };
    if let Some(shown) = bar::identity(ui, &style, model) {
        title_action(app, ui, Action::Import, shown);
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
pub(super) fn activity(tasks: &[lightcraft_engine::activity::TaskInfo], ui: &mut Ui, t: &Tokens) -> Option<u64> {
    use crate::panels::activity;
    let mut cancel = None;
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    let task = tasks.iter().find(|task| !task.waiting && task.age_ms >= activity::SHOW_AFTER_MS)?;
    let count = task.done.saturating_mul(100).checked_div(task.total).map_or_else(|| tasks.len().to_string(), |percent| format!("{percent}%"));
    let text = if ui.available_width() > 155. { i18n::tr_format!("Activity · {count}", count = count) } else { count };
    let r = ui
        .menu_button(RichText::new(text).color(t.accent), |ui| {
            ui.set_min_width(activity::WIDTH);
            egui::ScrollArea::vertical().max_height(ui.ctx().content_rect().height() * 0.6).show(ui, |ui| {
                for task in tasks {
                    if activity::row_with_hover(ui, t, task, activity::WIDTH).0 {
                        cancel = Some(task.id);
                    }
                    ui.separator();
                }
            });
        })
        .response;
    widgets::register_response("workspace:activity", r.rect, &r);
    r.on_hover_text(i18n::tr(&task.label));
    cancel
}
