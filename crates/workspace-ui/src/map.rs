//! Map bars and pin menu. The host supplies counts and available sources.
use crate::{form::register, labels::Labels, theme::Tokens};
use egui::{FontId, Rect, Stroke, StrokeKind, pos2, vec2};
use lightcraft_workspace_api::map as v;
pub fn filter_bar(ui: &mut egui::Ui, canvas: Rect, model: &v::FilterBar, labels: &Labels) -> Option<v::Filter> {
    if crate::form::measuring(ui) {
        return None;
    }
    let t = Tokens::get(ui.ctx());
    let compact = canvas.width() < 980.;
    let bar_rect =
        Rect::from_min_size(pos2(canvas.left() + 16., canvas.top() + 14.), vec2((canvas.width() - 32.).max(1.), heights(canvas.width())[0] - 14.));
    register(ui, "map:filterBar", bar_rect);

    let bar_bg = t.chrome;
    ui.painter().rect_filled(bar_rect, 6.0, bar_bg);
    ui.painter().rect_stroke(bar_rect, 6.0, Stroke::new(1.0, t.button_border), StrokeKind::Inside);

    let mut chosen = None;
    let mut bar_ui = ui.new_child(egui::UiBuilder::new().max_rect(bar_rect));
    if compact {
        bar_ui.spacing_mut().item_spacing.y = 4.;
        bar_ui.add_space(6.);
        bar_ui.horizontal(|ui| {
            ui.add_space(8.);
            ui.label(egui::RichText::new(labels.text("Location Filter:")).strong().color(t.text));
            if canvas.width() >= 400. {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(10.);
                    ui.label(egui::RichText::new(format!("{:.4}°, {:.4}°", model.center[0], model.center[1])).small().color(t.text_dim));
                });
            }
        });
        if canvas.width() < 400. {
            bar_ui.horizontal(|ui| {
                ui.add_space(8.);
                ui.label(egui::RichText::new(format!("{:.4}°, {:.4}°", model.center[0], model.center[1])).small().color(t.text_dim));
            });
        }
        let filters = [
            (v::Filter::Visible, "Visible On Map", model.counts[0]),
            (v::Filter::Tagged, "Tagged", model.counts[1]),
            (v::Filter::Untagged, "Untagged", model.counts[2]),
            (v::Filter::None, "None", model.counts[3]),
        ];
        if canvas.width() < 400. {
            for (f, name, n) in filters {
                bar_ui.horizontal(|ui| {
                    ui.add_space(8.);
                    let b = ui.selectable_label(model.filter == f, format!("{} ({n})", labels.text(name)));
                    register(ui, format!("map:filter:{}", f.id()), b.rect);
                    if b.clicked() && model.filter != f {
                        chosen = Some(f)
                    }
                });
            }
        } else {
            bar_ui.horizontal_wrapped(|ui| {
                ui.add_space(8.);
                for (f, name, n) in filters {
                    let b = ui.selectable_label(model.filter == f, format!("{} ({n})", labels.text(name)));
                    register(ui, format!("map:filter:{}", f.id()), b.rect);
                    if b.clicked() && model.filter != f {
                        chosen = Some(f)
                    }
                }
            });
        }
    } else {
        bar_ui.horizontal_centered(|ui| {
            ui.add_space(8.0);
            ui.label(egui::RichText::new(labels.text("Location Filter:")).strong().color(t.text));
            ui.add_space(8.0);

            let filters = [
                (v::Filter::Visible, "Visible On Map", model.counts[0]),
                (v::Filter::Tagged, "Tagged", model.counts[1]),
                (v::Filter::Untagged, "Untagged", model.counts[2]),
                (v::Filter::None, "None", model.counts[3]),
            ];

            for (f, name, n) in filters {
                let active = model.filter == f;
                let btn = ui.selectable_label(active, format!("{} ({n})", labels.text(name)));
                register(ui, format!("map:filter:{}", f.id()), btn.rect);
                if btn.clicked() && !active {
                    chosen = Some(f);
                }
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(10.0);
                ui.label(egui::RichText::new(format!("{:.4}°, {:.4}°", model.center[0], model.center[1])).small().color(t.text_dim));
            });
        });
    }
    chosen
}
/// What the bottom toolbar can show, `(key, label)`, in its order.
pub const TOOLBAR_ITEMS: [(&str, &str); 6] =
    [("style", "Map Style"), ("tracklog", "Tracklog"), ("fit", "Fit to Photos"), ("zoom", "Zoom"), ("pins", "Hide Pins"), ("lock", "Lock Markers")];

fn toolbar_items_menu(ui: &mut egui::Ui, state: &mut v::BarState, labels: &Labels) {
    let menu = crate::icon_button::show(
        ui,
        "map:toolbar",
        crate::icons::Icon::ChevronDown,
        vec2(20., 20.),
        false,
        true,
        labels.text("Choose what the toolbar shows"),
    );
    egui::Popup::menu(&menu.response).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        for (key, label) in TOOLBAR_ITEMS {
            let mut on = !state.toolbar_hidden.iter().any(|hidden| hidden == key);
            let row = ui.checkbox(&mut on, labels.text(label));
            register(ui, format!("map:toolbar:{key}"), row.rect);
            if row.clicked() {
                state.toolbar_hidden.retain(|hidden| hidden != key);
                if !on {
                    state.toolbar_hidden.push(key.to_string());
                }
            }
        }
    });
}

pub fn toolbar(ui: &mut egui::Ui, canvas: Rect, model: &v::Controls, state: &mut v::BarState, labels: &Labels) -> Vec<v::Action> {
    if crate::form::measuring(ui) {
        return Vec::new();
    }
    let mut actions = Vec::new();
    let t = Tokens::get(ui.ctx());
    let hidden = state.toolbar_hidden.clone();
    let shown = |key: &str| !hidden.iter().any(|h| h == key);
    let bar_h = heights(canvas.width())[1];
    let bar_rect = Rect::from_min_max(pos2(canvas.left(), canvas.bottom() - bar_h), canvas.max);

    ui.painter().rect_filled(bar_rect, 0.0, t.chrome);
    ui.painter().line_segment([pos2(bar_rect.left(), bar_rect.top()), pos2(bar_rect.right(), bar_rect.top())], Stroke::new(1.0, t.button_border));

    let mut bar_ui = ui.new_child(egui::UiBuilder::new().max_rect(bar_rect));
    if canvas.width() >= 980. {
        bar_ui.horizontal_centered(|ui| {
            ui.add_space(12.0);
            toolbar_items_menu(ui, state, labels);
            if shown("style") {
                ui.add_space(12.0);
                ui.label(egui::RichText::new(labels.text("Map Style:")).small().color(t.text_dim));

                let offered = &model.sources;
                let items: Vec<_> = offered.iter().enumerate().map(|(i, p)| (i, labels.text(&p.label), p.id.as_str())).collect();
                let current = offered.iter().position(|p| p.id == model.current).unwrap_or(usize::MAX);
                if let Some(i) = crate::value_menu::value_menu(ui, "map:style", labels.text("Map Style"), "", &items, current, None)
                    && let Some(source) = offered.get(i).filter(|p| p.id != model.current)
                {
                    actions.push(v::Action::Source(source.id.clone()));
                }
            }
            if shown("tracklog") {
                ui.add_space(12.0);
                actions.extend(crate::tracks::button(ui, &model.track, model.can_load, labels).into_iter().map(v::Action::Track));
            }
            if shown("fit") {
                ui.add_space(6.0);
                let fit = ui.button(labels.text("Fit to Photos"));
                register(ui, "map:fit", fit.rect);
                if fit.clicked() {
                    actions.push(v::Action::FitPhotos);
                }
            }
            if shown("zoom") {
                ui.add_space(12.0);
                if ui.button("-").on_hover_text(labels.text("Zoom Out")).clicked() {
                    state.zoom = (state.zoom - 1.0).max(model.min_zoom);
                }
                let slider = ui.add(egui::Slider::new(&mut state.zoom, model.min_zoom..=model.max_zoom).show_value(false));
                ui.ctx().accesskit_node_builder(slider.id, |n| n.set_label(labels.text("Zoom").to_owned()));
                if ui.button("+").on_hover_text(labels.text("Zoom In")).clicked() {
                    state.zoom = (state.zoom + 1.0).min(model.max_zoom);
                }
            }
            if shown("pins") {
                ui.add_space(12.0);
                let pins_btn = ui.selectable_label(!state.show_pins, labels.text("Hide Pins"));
                register(ui, "map:hidePins", pins_btn.rect);
                if pins_btn.on_hover_text(labels.text("Hide the photo pins (H); saved locations and the track log stay")).clicked() {
                    state.show_pins = !state.show_pins;
                }
            }
            if shown("lock") {
                ui.add_space(6.0);
                let lock_btn = ui.selectable_label(state.locked, labels.text("Lock Markers"));
                register(ui, "map:lockMarkers", lock_btn.rect);
                if lock_btn.on_hover_text(labels.text("Pins can't be dragged to move photos")).clicked() {
                    state.locked = !state.locked;
                }
            }
        });
    } else {
        bar_ui.spacing_mut().item_spacing.y = 0.;
        let rows = if canvas.width() >= 500. { 2 } else { 4 };
        for row in 0..rows {
            bar_ui.allocate_ui_with_layout(vec2(canvas.width(), 36.), egui::Layout::left_to_right(egui::Align::Center), |ui| match (rows, row) {
                (_, 0) => {
                    ui.add_space(12.0);
                    toolbar_items_menu(ui, state, labels);
                    if shown("style") {
                        ui.add_space(6.0);
                        ui.label(egui::RichText::new(labels.text("Map Style:")).small().color(t.text_dim));

                        let offered = &model.sources;
                        let items: Vec<_> = offered.iter().enumerate().map(|(i, p)| (i, labels.text(&p.label), p.id.as_str())).collect();
                        let current = offered.iter().position(|p| p.id == model.current).unwrap_or(usize::MAX);
                        if let Some(i) = crate::value_menu::value_menu(ui, "map:style", labels.text("Map Style"), "", &items, current, None)
                            && let Some(source) = offered.get(i).filter(|p| p.id != model.current)
                        {
                            actions.push(v::Action::Source(source.id.clone()));
                        }
                    }
                    if rows == 2 {
                        if shown("tracklog") {
                            ui.add_space(12.0);
                            actions.extend(crate::tracks::button(ui, &model.track, model.can_load, labels).into_iter().map(v::Action::Track));
                        }
                        if shown("fit") {
                            ui.add_space(6.0);
                            let fit = ui.button(labels.text("Fit to Photos"));
                            register(ui, "map:fit", fit.rect);
                            if fit.clicked() {
                                actions.push(v::Action::FitPhotos);
                            }
                        }
                    }
                }
                (4, 1) => {
                    if shown("tracklog") {
                        ui.add_space(12.0);
                        actions.extend(crate::tracks::button(ui, &model.track, model.can_load, labels).into_iter().map(v::Action::Track));
                    }
                    if shown("fit") {
                        ui.add_space(6.0);
                        let fit = ui.button(labels.text("Fit to Photos"));
                        register(ui, "map:fit", fit.rect);
                        if fit.clicked() {
                            actions.push(v::Action::FitPhotos);
                        }
                    }
                }
                (4, 2) | (2, 1) => {
                    ui.spacing_mut().slider_width = if rows == 4 { (canvas.width() - 90.).max(40.) } else { 100. };
                    if shown("zoom") {
                        ui.add_space(12.0);
                        if ui.button("-").on_hover_text(labels.text("Zoom Out")).clicked() {
                            state.zoom = (state.zoom - 1.0).max(model.min_zoom);
                        }
                        let slider = ui.add(egui::Slider::new(&mut state.zoom, model.min_zoom..=model.max_zoom).show_value(false));
                        ui.ctx().accesskit_node_builder(slider.id, |n| n.set_label(labels.text("Zoom").to_owned()));
                        if ui.button("+").on_hover_text(labels.text("Zoom In")).clicked() {
                            state.zoom = (state.zoom + 1.0).min(model.max_zoom);
                        }
                    }

                    if rows == 2 {
                        if shown("pins") {
                            ui.add_space(12.0);
                            let pins_btn = ui.selectable_label(!state.show_pins, labels.text("Hide Pins"));
                            register(ui, "map:hidePins", pins_btn.rect);
                            if pins_btn.on_hover_text(labels.text("Hide the photo pins (H); saved locations and the track log stay")).clicked() {
                                state.show_pins = !state.show_pins;
                            }
                        }
                        if shown("lock") {
                            ui.add_space(6.0);
                            let lock_btn = ui.selectable_label(state.locked, labels.text("Lock Markers"));
                            register(ui, "map:lockMarkers", lock_btn.rect);
                            if lock_btn.on_hover_text(labels.text("Pins can't be dragged to move photos")).clicked() {
                                state.locked = !state.locked;
                            }
                        }
                    }
                }
                _ => {
                    if shown("pins") {
                        ui.add_space(12.0);
                        let pins_btn = ui.selectable_label(!state.show_pins, labels.text("Hide Pins"));
                        register(ui, "map:hidePins", pins_btn.rect);
                        if pins_btn.on_hover_text(labels.text("Hide the photo pins (H); saved locations and the track log stay")).clicked() {
                            state.show_pins = !state.show_pins;
                        }
                    }
                    if shown("lock") {
                        ui.add_space(6.0);
                        let lock_btn = ui.selectable_label(state.locked, labels.text("Lock Markers"));
                        register(ui, "map:lockMarkers", lock_btn.rect);
                        if lock_btn.on_hover_text(labels.text("Pins can't be dragged to move photos")).clicked() {
                            state.locked = !state.locked;
                        }
                    }
                }
            });
        }
    }
    // the tile provider's credit, always visible at the map's bottom right, just above the toolbar
    // (tile licences require it; in its own place so a long credit never covers the toolbar's
    // buttons); an Esri layer's comes from its metadata once fetched
    let credit = model.credit.clone();
    if !credit.is_empty() {
        let p = ui.painter();
        let g = p.layout(credit, FontId::proportional(10.0), t.map_credit_text, (canvas.width() - 24.0).max(40.0));
        let r = Rect::from_min_size(pos2(canvas.right() - g.size().x - 8.0, bar_rect.top() - g.size().y - 6.0), g.size() + vec2(8.0, 4.0));
        p.rect_filled(r, 2.0, t.map_credit_plate);
        p.galley(r.min + vec2(4.0, 2.0), g, t.map_credit_text);
        register(ui, "map:attribution", r);
    }
    actions
}

pub fn remove_gps(ui: &mut egui::Ui, count: usize, labels: &Labels) -> bool {
    if crate::form::measuring(ui) {
        return false;
    }
    let label = if count == 1 { "Remove GPS Coordinates" } else { "Remove GPS Coordinates of These Photos" };
    let b = ui.button(labels.text(label));
    register(ui, "map:pinMenu:removeGps", b.rect);
    b.clicked()
}

pub const KEYS: &[&str] = &[
    "Fit to Photos",
    "Zoom",
    "Zoom In",
    "Zoom Out",
    "Hide Pins",
    "Hide the photo pins (H); saved locations and the track log stay",
    "Location Filter:",
    "Lock Markers",
    "Map Style",
    "Map Style:",
    "Pins can't be dragged to move photos",
    "Visible On Map",
    "Tagged",
    "Untagged",
    "None",
    "Remove GPS Coordinates",
    "Remove GPS Coordinates of These Photos",
    "Copy Coordinates",
    "Create Album…",
    "Add GPS Coordinates to Selected Photos",
    "Paste Coordinates to Selected Photos",
    "Previous photo",
    "Next photo",
    "Choose what the toolbar shows",
    "OpenStreetMap",
    "OpenTopoMap",
    "Esri Streets",
    "Esri Outdoor (topographic)",
    "Offline (no tiles)",
    "Custom tile server",
];

/// Top exclusion (including margin), bottom toolbar. Hidden navigation preference is retained.
pub fn heights(width: f32) -> [f32; 2] {
    v::heights(width)
}
