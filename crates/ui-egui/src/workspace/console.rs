//! Photo controls stay beside the image in docked and floating layouts alike.
use super::{
    Mode,
    bar::{execute, key},
};
use crate::icons::Icon;
use crate::{
    LightcraftApp, i18n,
    state::{RightPanel, ViewMode},
    theme::Tokens,
    widgets,
};
use egui::{Align, Frame, Margin, RichText, Ui, vec2};
use serde_json::json;

pub(crate) fn comparison_tools(app: &mut LightcraftApp, ui: &mut Ui) {
    let scoped = super::review::scoped(app);
    let linked = app.ui.workflow.as_ref().is_none_or(|w| !w.review.unlocked);
    ui.spacing_mut().item_spacing.x = 4.;
    let narrow = ui.available_width() < 510.;
    super::bar::command_key(app, ui, "workspace.compareScope", "Selected only", Some(scoped), true, narrow.then_some(112.));
    if scoped && ui.available_width() > 390. {
        let photos = super::review::candidates(app);
        let active = app.session.active();
        if let Some(index) = photos.iter().position(|id| Some(*id) == active) {
            let text = i18n::tr_format!("Photo {pos} of {total}", pos = index + 1, total = photos.len());
            let r = ui.label(text);
            ui.ctx().accesskit_node_builder(r.id, |node| node.set_live(egui::accesskit::Live::Polite));
        }
    }
    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
        super::bar::command_key(
            app,
            ui,
            "view.zoom100",
            "100%",
            Some(matches!(app.ui.zoom, crate::state::Zoom::Percent(100.))),
            true,
            narrow.then_some(60.),
        );
        super::bar::command_key(app, ui, "view.zoomFit", "Fit", Some(app.ui.zoom == crate::state::Zoom::Fit), true, narrow.then_some(52.));
        super::bar::command_key(app, ui, "workspace.compareLink", "Link views", Some(linked), true, narrow.then_some(96.));
        if ui.available_width() > 130.
            && let Some(photo) = app.session.active().and_then(|id| app.session.catalog.photo(id))
        {
            let t = Tokens::get(ui.ctx());
            let label = widgets::one_line(ui.painter(), &photo.file_name, t.semibold(12.), super::material::mat_ink(ui), ui.available_width() - 12.);
            let r = ui.label(label).on_hover_text(&photo.file_name);
            widgets::register_response("grid:title", r.rect, &r);
        }
    });
}

fn tools_menu(app: &mut LightcraftApp, ui: &mut Ui) {
    if app.ui.right != RightPanel::None {
        let floating = app.ui.docking.as_ref().is_some_and(|w| w.layout.floating.iter().any(|g| g.contains(&crate::docking::Panel::Tools)));
        let label = if floating { "Dock panel" } else { "Float panel" };
        if ui.button(i18n::tr(label)).clicked() {
            let rect = ui.ctx().content_rect();
            let width = app.ui.right_width.min(rect.width() * 0.65);
            let args = if floating {
                json!({"operation":"move","panel":"tools","target":"canvas","zone":"right"})
            } else {
                json!({"operation":"float","panel":"tools","rect":[rect.right()-width-18.,rect.top()+64.,width,(rect.height()-145.).max(150.)]})
            };
            if let Err(e) = app.run("ui.dock", args) {
                app.toast_error(ui.ctx(), e);
            }
            ui.close();
        }
        ui.separator();
    }
    for (id, label) in [
        ("panel.edit", "Adjustments"),
        ("panel.crop", "Crop"),
        ("panel.masking", "Masking"),
        ("panel.remove", "Remove"),
        ("panel.redeye", "Red Eye"),
        ("panel.profiles", "Profiles"),
        ("panel.presets", "Presets"),
        ("panel.versions", "Versions"),
        ("panel.activity", "History & Activity"),
        ("panel.keywords", "Keywords"),
        ("panel.info", "Info"),
        ("panel.bursts", "Assisted Culling"),
    ] {
        if ui.button(i18n::tr(label)).clicked() {
            execute(app, ui, id);
            ui.close();
        }
    }
}
pub(crate) fn inspector(app: &mut LightcraftApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    Frame::NONE.fill(t.chrome).inner_margin(Margin::symmetric(12, 6)).show(ui, |ui| {
        ui.horizontal(|ui| {
            let slot = ui.available_width() / 4.;
            ui.spacing_mut().item_spacing = vec2(0., 2.);
            let tools = if super::mode(&app.ui) == Some(Mode::Library) && !app.ui.right.is_edit_tool() {
                [
                    ("panel.info", "Info", RightPanel::Info),
                    ("panel.keywords", "Keywords", RightPanel::Keywords),
                    ("panel.versions", "Versions", RightPanel::Versions),
                    ("panel.activity", "History", RightPanel::Activity),
                ]
            } else {
                [
                    ("panel.edit", "Adjust", RightPanel::Edit),
                    ("panel.crop", "Crop", RightPanel::Crop),
                    ("panel.remove", "Remove", RightPanel::Remove),
                    ("panel.masking", "Masking", RightPanel::Masking),
                ]
            };
            for (i, (id, label, panel)) in tools.into_iter().enumerate() {
                let active = app.ui.right == panel || (app.ui.right == RightPanel::Profiles && panel == RightPanel::Edit);
                super::bar::tool_key(app, ui, id, label, active, slot, i);
            }
        });
    });
}

fn views(app: &mut LightcraftApp, ui: &mut Ui) {
    for (id, label, v) in [
        ("view.photoGrid", "Photo Grid", ViewMode::PhotoGrid),
        ("view.squareGrid", "Square Grid", ViewMode::SquareGrid),
        ("view.detail", "Loupe", ViewMode::Detail),
        ("view.compare", "Compare", ViewMode::Compare),
        ("view.survey", "Survey", ViewMode::Survey),
        ("view.reference", "Reference", ViewMode::Reference),
        ("view.people", "People", ViewMode::People),
    ] {
        if ui.selectable_label(app.ui.view == v, i18n::tr(label)).clicked() {
            execute(app, ui, id);
            ui.close();
        }
    }
}

fn decision(app: &mut LightcraftApp, ui: &Ui, cmd: &str, p: serde_json::Value) {
    if let Err(error) = super::mark(app, cmd, p, false) {
        app.toast_error(ui.ctx(), error);
    }
}

fn break_line(ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let (r, _) = ui.allocate_exact_size(vec2(13., 20.), egui::Sense::hover());
    ui.painter().vline(r.center().x, r.y_range(), egui::Stroke::new(1., t.text_dim.gamma_multiply(0.38)));
}

fn review(app: &mut LightcraftApp, ui: &mut Ui, colors: bool) {
    use lightcraft_catalog::{ColorLabel, Flag};
    let Some((rating, flag, label, mixed)) = super::review::marks(app) else { return };
    if mixed && ui.available_width() > 360. {
        ui.label(RichText::new(i18n::tr("Mixed")).font(Tokens::get(ui.ctx()).font(11.)));
    }
    let t = Tokens::get(ui.ctx());
    let varying_flags = super::review::grid_batch(app)
        && flag == Flag::None
        && mixed
        && app.session.selection.ids.iter().any(|id| app.session.catalog.photo(*id).is_some_and(|p| p.flag != Flag::None));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.;
        for (i, (id, icon, tip, f)) in [
            ("pick", Icon::FlagPickFilled, "Pick", Flag::Pick),
            ("none", Icon::FlagPick, "Unflag", Flag::None),
            ("reject", Icon::FlagReject, "Reject", Flag::Reject),
        ]
        .into_iter()
        .enumerate()
        {
            let on = !varying_flags && flag == f;
            let (r, resp) = ui.allocate_exact_size(vec2(25., 24.), egui::Sense::click());
            let label = i18n::tr(tip);
            widgets::announce_selected(&resp, label, on);
            widgets::register_response(format!("icon:{id}"), r, &resp);
            let center = super::material::bank_key(ui, &t, &resp, super::material::Join::at(i, 3), on);
            crate::icons::paint(ui.painter(), egui::Rect::from_center_size(center, vec2(16., 16.)), icon, if on { t.accent } else { t.text_label });
            if resp.on_hover_text(label).clicked() {
                decision(app, ui, "photo.flag", json!({"flag":if on{"none"}else{id}}));
            }
        }
    });
    break_line(ui);
    if let Some(value) = crate::rating::Rating::new("bottom", rating).show(ui) {
        decision(app, ui, "photo.rate", json!({"rating":value}));
    }
    if colors {
        break_line(ui);
        for color in ColorLabel::ALL {
            let name = format!("{color:?}");
            let on = label == Some(color);
            let (r, response) = ui.allocate_exact_size(vec2(24., 26.), egui::Sense::click());
            widgets::announce_selected(&response, i18n::tr(&name), on);
            widgets::register_response(format!("workspace:label:{name}"), r, &response);
            let t = Tokens::get(ui.ctx());
            let tile = egui::Rect::from_center_size(r.center(), vec2(11., 11.));
            ui.painter().rect_filled(tile, 2, crate::theme::label_color(color));
            ui.painter().rect_stroke(
                tile.expand(2.),
                2,
                egui::Stroke::new(if on { 2. } else { 1. }, if on || response.hovered() || response.has_focus() { t.text } else { t.divider }),
                egui::StrokeKind::Inside,
            );
            if on {
                crate::icons::paint(ui.painter(), tile, Icon::Check, t.field);
            }
            if response.on_hover_text(i18n::tr(&name)).clicked() {
                if on {
                    decision(app, ui, "photo.clearLabel", json!({}));
                } else {
                    decision(app, ui, "photo.label", json!({"label":color}));
                }
            }
        }
    }
}

fn change_view(app: &mut LightcraftApp, ui: &mut Ui) {
    for (cmd, icon, label, v) in [
        ("photoGrid", Icon::GridPhoto, "Photo Grid", ViewMode::PhotoGrid),
        ("squareGrid", Icon::GridSquare, "Square Grid", ViewMode::SquareGrid),
        ("detail", Icon::Single, "Loupe", ViewMode::Detail),
        ("compare", Icon::Compare, "Compare", ViewMode::Compare),
        ("survey", Icon::Survey, "Survey", ViewMode::Survey),
    ] {
        if widgets::instrument_key(ui, cmd, icon, vec2(28., 28.), app.ui.view == v, true, label).clicked() {
            execute(app, ui, &format!("view.{cmd}"));
        }
    }
    break_line(ui);
}

fn sort(app: &mut LightcraftApp, ui: &mut Ui) {
    ui.menu_button(i18n::tr("Sort"), |ui| {
        crate::panels::bottombar::sort_menu(app, ui);
        ui.separator();
        let r = ui.add(
            egui::Slider::new(&mut app.ui.thumb_size, crate::state::THUMB_SIZE_MIN..=crate::state::THUMB_SIZE_MAX).text(i18n::tr("Thumbnail size")),
        );
        widgets::register_response("workspace:thumbSize", r.rect, &r);
    });
}

fn options(app: &mut LightcraftApp, ui: &mut Ui, lib: bool, strip: bool, w: f32) {
    let r = ui
        .menu_button(i18n::tr("View"), |ui| {
            if lib {
                let focused = app.ui.workflow.as_ref().is_some_and(|w| w.review.shelves.is_some());
                key(app, ui, "workspace.focusReview", "Focus review", Some(focused), true);
                if app.ui.view == ViewMode::Survey {
                    key(app, ui, "workspace.removeCandidate", "Remove from survey", None, app.session.selection.ids.len() > 1);
                }
                views(app, ui);
                if app.ui.view == ViewMode::Compare {
                    ui.separator();
                    let scoped = super::review::scoped(app);
                    let linked = app.ui.workflow.as_ref().is_none_or(|w| !w.review.unlocked);
                    for (cmd, label, on) in [("workspace.compareScope", "Selected only", scoped), ("workspace.compareLink", "Link views", linked)] {
                        if ui.selectable_label(on, i18n::tr(label)).clicked() {
                            execute(app, ui, cmd);
                            ui.close();
                        }
                    }
                    for (cmd, name) in [("compare.makeSelect", "Make Candidate the Select"), ("compare.swap", "Swap")] {
                        if ui.button(i18n::tr(name)).clicked() {
                            execute(app, ui, cmd);
                            ui.close();
                        }
                    }
                }
                ui.separator();
                sort(app, ui);
                key(app, ui, "view.autoAdvance", "Auto Advance", Some(app.ui.auto_advance), true);
            } else {
                if w < 360. {
                    key(app, ui, "workspace.filmstrip", "Filmstrip", Some(strip), true);
                }
                key(app, ui, "view.filmstrip", "Pin Filmstrip", Some(app.ui.filmstrip), true);
                if app.session.selection.ids.len() > 1 {
                    key(app, ui, "workspace.syncSelection", "Synchronize", None, true);
                    key(app, ui, "develop.autoSync", "Auto Sync", Some(app.session.auto_sync), true);
                }
            }
            for (id, l) in [
                ("view.zoomFit", "Fit"),
                ("view.zoom100", "100%"),
                ("view.beforeAfter", "Before/After"),
                ("view.reference", "Reference"),
                ("view.softProof", "Soft Proofing"),
                ("view.fullScreenPreview", "Full Screen Preview"),
            ] {
                if ui.button(i18n::tr(l)).clicked() {
                    execute(app, ui, id);
                    ui.close();
                }
            }
        })
        .response;
    widgets::register_response("workspace:viewMenu", r.rect, &r);
    if !lib && w < 360. {
        super::strip::remember_opener(ui, r.id);
    }
}

fn toolbar(app: &mut LightcraftApp, ui: &mut Ui, lib: bool) {
    let w = ui.available_width();
    let has = app.session.active().is_some();
    let strip = app.ui.workflow.as_ref().is_some_and(|s| s.manual_strip) || app.ui.filmstrip;
    ui.spacing_mut().item_spacing.x = 2.;
    ui.spacing_mut().interact_size.y = 26.;
    let t = Tokens::get(ui.ctx());
    ui.visuals_mut().widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
    ui.visuals_mut().widgets.inactive.bg_stroke = egui::Stroke::NONE;
    ui.visuals_mut().widgets.hovered.bg_stroke = egui::Stroke::new(1., t.button);
    if lib && app.ui.workflow.as_ref().is_some_and(|w| w.review.shelves.is_some()) && w > 630. {
        key(app, ui, "workspace.focusReview", "Focus review", Some(true), true);
    }
    if lib && w > 555. {
        change_view(app, ui);
    }
    if !lib {
        if w >= 360. {
            key(app, ui, "workspace.library", "Library", None, true);
            super::bar::command_key(app, ui, "workspace.filmstrip", "Filmstrip", Some(strip), true, Some(32.));
        } else if widgets::instrument_key(ui, "returnLibrary", Icon::GridSquare, vec2(28., 28.), false, true, "Library").clicked() {
            execute(app, ui, "workspace.library");
        }
    }
    options(app, ui, lib, strip, w);
    if lib && w > 735. {
        sort(app, ui);
    }
    // Keep the rating keys together with navigation, clear of the view bank.
    let comparing = lib && app.ui.view == ViewMode::Compare;
    if lib && w > 845. && !comparing {
        let bank = if w > 975. { 365. } else { 244. };
        let gap = (w - bank) / 2. - (w - ui.available_width());
        ui.add_space(gap.clamp(0., 210.));
    }
    if lib && w > 350. {
        break_line(ui);
        for (id, icon, tip) in [("workspace.previous", Icon::ChevronLeft, "Previous Photo"), ("workspace.next", Icon::ChevronRight, "Next Photo")] {
            if widgets::instrument_key(ui, id, icon, vec2(26., 26.), false, has, tip).clicked() {
                execute(app, ui, id);
            }
        }
    }
    if w > 460. {
        review(app, ui, if lib { w > if comparing { 1060. } else { 975. } } else { w > 805. });
    }
    if lib && w > 745. && (!comparing || ui.available_width() > 367.) {
        break_line(ui);
        key(app, ui, "view.autoAdvance", "Auto Advance", Some(app.ui.auto_advance), true);
        if ui.available_width() > 245. && !comparing {
            key(app, ui, "album.toggleTarget", "Quick Collection", None, has);
        }
    }
    let remaining = ui.available_width();
    if remaining > 66. {
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            ui.menu_button(i18n::tr("Tools"), |ui| tools_menu(app, ui));
            if comparing && remaining > 210. {
                super::bar::command_key(
                    app,
                    ui,
                    "compare.makeSelect",
                    "Make Candidate the Select",
                    None,
                    has,
                    Some((remaining - 135.).clamp(74., 176.)),
                );
                key(app, ui, "compare.swap", "Swap", None, has);
            }
            if !lib {
                use crate::state::Zoom;
                if ui.available_width() > 328. {
                    super::bar::command_key(app, ui, "view.reference", "Reference", Some(app.ui.view == ViewMode::Reference), has, Some(87.));
                }
                if ui.available_width() > 235. {
                    key(app, ui, "view.beforeAfter", "Before/After", None, has);
                }
                if ui.available_width() > 136. {
                    break_line(ui);
                    super::bar::command_key(app, ui, "view.zoom100", "100%", Some(matches!(app.ui.zoom, Zoom::Percent(100.))), has, Some(62.));
                    super::bar::command_key(app, ui, "view.zoomFit", "Fit", Some(matches!(app.ui.zoom, Zoom::Fit)), has, Some(55.));
                }
                if app.session.selection.ids.len() > 1 && ui.available_width() > 110. {
                    key(app, ui, "develop.autoSync", "Auto Sync", Some(app.session.auto_sync), true);
                }
            }
        });
    }
}

fn grid_controls(app: &mut LightcraftApp, ui: &mut Ui) {
    let has = app.session.active().is_some();
    let width = ui.available_width();
    ui.spacing_mut().item_spacing = vec2(2., 0.);
    ui.allocate_ui_with_layout(vec2(width, 34.), egui::Layout::left_to_right(Align::Center), |ui| {
        review(app, ui, width > 520.);
        if ui.available_width() > 170. {
            break_line(ui);
            if ui.available_width() > 255. {
                key(app, ui, "album.toggleTarget", "Quick Collection", None, has);
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                key(app, ui, "view.autoAdvance", "Auto Advance", Some(app.ui.auto_advance), true);
            });
        }
    });
    crate::widgets::divider(ui);
    ui.allocate_ui_with_layout(vec2(width, 36.), egui::Layout::left_to_right(Align::Center), |ui| {
        if width >= 480. {
            change_view(app, ui);
        }
        options(app, ui, true, false, width);
        if width > 565. {
            sort(app, ui);
        }
        if width > 650. {
            break_line(ui);
            for (id, icon, name) in
                [("workspace.previous", Icon::ChevronLeft, "Previous Photo"), ("workspace.next", Icon::ChevronRight, "Next Photo")]
            {
                if widgets::icon_button(ui, id, icon, vec2(25., 25.), false, has, name).clicked() {
                    execute(app, ui, id);
                }
            }
        }
        let room = ui.available_width();
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            ui.menu_button(i18n::tr("Tools"), |ui| tools_menu(app, ui));
            if room > 145. {
                key(app, ui, "workspace.focusReview", "Focus review", Some(false), true);
            }
            if ui.available_width() > 170. {
                let r = ui.available_rect_before_wrap();
                crate::panels::bottombar::right_side(app, ui, r, true);
            }
        });
    });
}

pub(crate) fn console(app: &mut LightcraftApp, ui: &mut Ui, mode: Mode) {
    let t = Tokens::get(ui.ctx());
    let lib = mode == Mode::Library;
    if lib
        && matches!(app.ui.view, ViewMode::PhotoGrid | ViewMode::SquareGrid)
        && crate::panels::empty_library::shown(&app.session)
        && app.session.filter == Default::default()
        && !app.ui.focus_search
        && !super::arranging(&app.ui)
    {
        return;
    }
    let focused = app.ui.workflow.as_ref().is_some_and(|w| w.review.shelves.is_some());
    let grid = lib
        && !focused
        && matches!(app.ui.view, ViewMode::PhotoGrid | ViewMode::SquareGrid)
        && ui.available_height() > 400.
        && ui.available_width() > 430.;
    egui::Panel::bottom("bottom_bar")
        .exact_size(if grid { 72. } else { 46. })
        .frame(Frame::NONE.fill(t.chrome).inner_margin(Margin::symmetric(8, 0)))
        .show(ui, |ui| {
            super::material::rail(ui, ui.max_rect().expand2(vec2(8., 0.)), &t);
            widgets::announce_region(ui, egui::accesskit::Role::Toolbar, i18n::tr("Photo controls"));
            if grid {
                grid_controls(app, ui);
            } else {
                ui.horizontal_centered(|ui| toolbar(app, ui, lib));
            }
        });
    if !app.ui.fullscreen {
        super::readout::show(app, ui, lib);
    }
}

/// Keep edits and navigation in reach while either column scrolls.
pub(crate) fn footer(app: &mut LightcraftApp, ui: &mut Ui, left: bool) {
    if app.ui.workflow.is_none() || ui.available_height() < 230. {
        return;
    }
    let t = Tokens::get(ui.ctx());
    egui::Panel::bottom(if left { "shelf-actions" } else { "editor-actions" })
        .exact_size(46.)
        .frame(Frame::NONE.fill(t.chrome).inner_margin(Margin::symmetric(10, 0)))
        .show(ui, |ui| {
            let r = ui.max_rect().expand2(vec2(10., 0.));
            super::material::rail(ui, r, &t);
            ui.horizontal_centered(|ui| {
                let has = app.session.active().is_some();
                ui.spacing_mut().item_spacing.x = 5.;
                let width = ui.available_width();
                if left {
                    if super::mode(&app.ui) == Some(Mode::Library) {
                        let enabled = crate::menus::ui_enabled(app, "file.addPhotos");
                        super::bar::command_key(app, ui, "file.addPhotos", "Import Photos…", None, enabled, Some(width));
                        return;
                    }
                    let w = Some((width - 5.) / 2.);
                    super::bar::command_key(app, ui, "develop.copy", "Copy Edit Settings", None, has, w);
                    super::bar::command_key(app, ui, "dialog.pasteSettings", "Paste Settings", None, has && app.session.clipboard.is_some(), w);
                } else {
                    let short = (width * 0.16).clamp(40., 58.);
                    for (command, label, enabled) in
                        [("edit.undo", "Undo", !app.session.undo.is_empty()), ("edit.redo", "Redo", !app.session.redo.is_empty())]
                    {
                        super::bar::command_key(app, ui, command, label, None, enabled, Some(short));
                    }
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        let in_tool = matches!(app.ui.right, RightPanel::Crop | RightPanel::Masking | RightPanel::Remove | RightPanel::RedEye);
                        let (cmd, title) = if in_tool { ("tool.done", "Done") } else { ("develop.reset", "Reset") };
                        super::bar::command_key(app, ui, cmd, title, None, has, Some(short));
                        if super::mode(&app.ui) == Some(Mode::Library) {
                            if ui.available_width() > 88. {
                                key(app, ui, "workspace.editActive", "Develop", None, has);
                            }
                            return;
                        }
                        let multi = app.session.selection.ids.len() > 1;
                        let prior = app.session.previous_active.is_some_and(|id| app.session.catalog.photo(id).is_some_and(|ph| !ph.deleted));
                        let w = ui.available_width().min(158.);
                        if w >= 48. {
                            if multi && app.session.auto_sync {
                                let title = match app.ui.right {
                                    RightPanel::Masking | RightPanel::Remove | RightPanel::RedEye => i18n::tr("Auto Sync").to_string(),
                                    _ => i18n::tr_format!("Auto Sync · {n}", n = app.session.selection.ids.len()),
                                };
                                super::bar::command_key(app, ui, "develop.autoSync", &title, Some(true), true, Some(w));
                                return;
                            }
                            let (id, label) =
                                if multi { ("workspace.syncSelection", "Synchronize") } else { ("develop.pastePrevious", "Paste from Previous") };
                            super::bar::command_key(app, ui, id, label, None, has && (multi || prior), Some(w));
                        }
                    });
                }
            });
        });
}

fn panel_notice(app: &LightcraftApp, ui: &mut Ui, line: egui::Rect, t: &Tokens) {
    let Some((message, until)) = app.ui.workflow.as_ref().and_then(|w| w.panel_notice.as_ref()) else { return };
    if app.tick_now() >= *until {
        return;
    }
    let max = (ui.available_rect_before_wrap().right() - line.center().x - 38.).min(ui.available_width());
    if max < 45. {
        return;
    }
    let text = widgets::one_line(ui.painter(), message, t.font(11.5), t.text_label, max);
    let r = ui.label(text).on_hover_text(message);
    ui.ctx().accesskit_node_builder(r.id, |node| node.set_live(egui::accesskit::Live::Polite));
    widgets::register_response("workspace:toolStatus", r.rect, &r);
}

pub(crate) fn status(app: &mut LightcraftApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    egui::Panel::bottom("workspace-status-line").exact_size(25.).frame(Frame::NONE.fill(t.inset).inner_margin(Margin::symmetric(10, 0))).show(
        ui,
        |ui| {
            let line = ui.max_rect();
            ui.spacing_mut().interact_size.y = 21.;
            ui.horizontal_centered(|ui| {
                let count = app.session.visible_shared().1.len();
                let selected = app.session.selection.ids.len();
                let summary = i18n::tr_format!(
                    "{sel_n} selected · {counted}",
                    sel_n = selected,
                    counted = crate::panels::chips::count_text(count, app.session.source_total(), app.session.filter != Default::default())
                );
                let text = if selected > 1 && app.session.auto_sync {
                    match app.ui.right {
                        RightPanel::Masking => i18n::tr("Auto Sync · Only linked masks without individual edits").to_owned(),
                        RightPanel::Remove | RightPanel::RedEye => i18n::tr("Auto Sync · Repairs stay on this photo").to_owned(),
                        _ => i18n::tr_format!("Auto Sync: edits apply to {n} photos", n = selected),
                    }
                } else {
                    summary
                };
                let color = if selected > 1 && app.session.auto_sync { t.accent } else { t.text_label };
                let limit = if line.width() > 680. { line.width() / 2. - 40. } else { (line.width() - 70.).max(1.) };
                let rr = ui
                    .add_sized(
                        vec2(limit.min(ui.painter().layout_no_wrap(text.clone(), t.font(11.5), color).size().x + 2.), 21.),
                        egui::Label::new(RichText::new(&text).font(t.font(11.5)).color(color)).truncate(),
                    )
                    .on_hover_text(text);
                ui.ctx().accesskit_node_builder(rr.id, |node| node.set_live(egui::accesskit::Live::Polite));
                widgets::register_response("workspace:selection", rr.rect, &rr);
                if super::mode(&app.ui) == Some(Mode::Library) {
                    widgets::register_response("grid:count", rr.rect, &rr);
                }
                if line.width() > 800.
                    && rr.rect.right() + 135. < line.center().x
                    && let Some(ph) = app.session.active().and_then(|id| app.session.catalog.photo(id))
                {
                    let dimensions = format!("{} × {}", ph.width, ph.height);
                    ui.label(RichText::new(dimensions).font(t.font(11.)).color(t.text_dim));
                }
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if !app.session.activity.list().is_empty() {
                        super::bar::activity(app, ui, &t);
                    } else if ui.available_width() > 160. {
                        let r = ui.add(egui::Button::new(RichText::new(i18n::tr("Activity")).font(t.font(11.5)).color(t.text_label)).frame(false));
                        if r.clicked() {
                            execute(app, ui, "panel.activity");
                        }
                    }
                    panel_notice(app, ui, line, &t);
                });
            });
            if super::mode(&app.ui) == Some(Mode::Develop) && line.width() > 680. {
                let r = egui::Rect::from_center_size(line.center(), vec2(52., 22.));
                let resp = ui.interact(r, ui.make_persistent_id("strip-handle"), egui::Sense::click());
                let on = app.ui.filmstrip || app.ui.workflow.as_ref().is_some_and(|w| w.manual_strip);
                widgets::announce_selected(&resp, i18n::tr("Filmstrip"), on);
                crate::icons::paint(
                    ui.painter(),
                    egui::Rect::from_center_size(r.center(), vec2(13., 13.)),
                    if on { Icon::ChevronDown } else { Icon::ChevronUp },
                    if resp.hovered() { t.text } else { t.text_dim },
                );
                super::material::key_edges(ui, &t, &resp, false);
                if resp.on_hover_text(i18n::tr("Filmstrip")).clicked() {
                    execute(app, ui, "workspace.filmstrip");
                }
            }
        },
    );
}
