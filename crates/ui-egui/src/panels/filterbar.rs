//! The library filter bar above the grid: rating (≥ / = / ≤), flags, colour labels, kind,
//! edited state and camera / lens / keyword pickers — every control drives `library.filter`.
//! "Save as Smart Album…" keeps the current view as a live album; "Clear" resets the filter.

use egui::{Color32, Rect, Sense, Stroke, StrokeKind, vec2};
use lightcraft_catalog::{ColorLabel, Flag, MediaKind, RatingOp};
use serde_json::{Value, json};

use crate::LightcraftApp;
use crate::icons::{Icon, paint};
use crate::theme::Tokens;
use crate::widgets::register;

pub const HEIGHT: f32 = 40.0;
/// Bar width (points) below which the controls take two rows.
const WIDE: f32 = 1240.0;

/// Colour-label swatches (UI colours, our own choice).
pub use crate::theme::label_color;

fn filter(app: &mut LightcraftApp, patch: Value) {
    let _ = app.run("library.filter", patch);
}

/// A small label before a group of controls.
fn caption(ui: &mut egui::Ui, text: &str) {
    let t = Tokens::get(ui.ctx());
    ui.label(egui::RichText::new(crate::i18n::tr(text)).font(t.semibold(11.5)).color(t.text_label));
    if crate::workspace::in_workspace(ui.ctx()) {
        ui.add_space(8.);
    }
}

/// A square toggle with an icon or a colour swatch.
fn toggle(ui: &mut egui::Ui, id: &str, on: bool, tip: &str, draw: impl FnOnce(&egui::Painter, Rect, Color32)) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let bank = crate::workspace::in_workspace(ui.ctx());
    let flag = matches!(id, "pick" | "reject" | "none");
    let size = if bank { vec2(if flag { 32. } else { 23. }, 23.) } else { vec2(26., 26.) };
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    crate::widgets::announce_selected(&resp, crate::i18n::tr(tip), on);
    register(ui, format!("filter:{id}"), r);
    let p = ui.painter();
    if bank {
        use crate::workspace::material::{Join, bank_key, lamp};
        let join = match id {
            "pick" | "label-red" => Join::at(0, 3),
            "reject" | "label-purple" => Join::at(2, 3),
            _ => Join::at(1, 3),
        };
        let center = bank_key(ui, &t, &resp, join, on);
        if flag {
            lamp(ui, &t, center - vec2(8., 0.), on);
        }
        let tile = Rect::from_center_size(center + vec2(if flag { 4. } else { 0. }, 0.), vec2(14., 14.));
        draw(p, tile, t.text_label);
        if !flag && on {
            paint(p, tile, Icon::Check, t.text);
        }
        return resp.on_hover_text(crate::i18n::tr(tip));
    }
    if on {
        p.rect_filled(r, 5.0, t.tool_active);
        p.rect_stroke(r, 5.0, Stroke::new(1.0, t.accent), StrokeKind::Inside);
    } else if resp.hovered() {
        p.rect_filled(r, 5.0, t.hover);
    }
    draw(
        p,
        r.shrink(5.0),
        if on {
            t.text
        } else if resp.hovered() {
            t.text_label
        } else {
            t.icon
        },
    );
    resp.on_hover_text(crate::i18n::tr(tip))
}

/// A dropdown showing `current`; `items` are (label, filter patch, selected).
fn picker(app: &mut LightcraftApp, ui: &mut egui::Ui, id: &str, current: &str, active: bool, items: Vec<(String, Value, bool)>) {
    let t = Tokens::get(ui.ctx());
    let r = if id == "ratingOp" && crate::workspace::in_workspace(ui.ctx()) {
        let (r, resp) = ui.allocate_exact_size(vec2(30., 23.), Sense::click());
        crate::widgets::announce(&resp, format!("{} {}", crate::i18n::tr("Rating"), current));
        register(ui, "dropdown:filter-ratingOp", r);
        let at = crate::workspace::material::bank_key(ui, &t, &resp, crate::workspace::material::Join::at(0, 2), false);
        ui.painter().text(at, egui::Align2::CENTER_CENTER, current, t.semibold(12.), t.text);
        resp
    } else {
        crate::widgets::dropdown(
            ui,
            &format!("filter-{id}"),
            if active && matches!(id, "camera" | "lens" | "keyword") { current } else { crate::i18n::tr(current) },
            t.font(12.5),
            if active { t.text } else { t.text_label },
        )
    };
    if active {
        ui.painter().rect_stroke(r.rect.expand(2.0), 4.0, Stroke::new(1.0, t.accent.gamma_multiply(0.7)), StrokeKind::Outside);
    }
    let mut chosen = None;
    egui::Popup::menu(&r).show(|ui| {
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            for (label, patch, sel) in &items {
                if ui
                    .selectable_label(
                        *sel,
                        if matches!(id, "camera" | "lens" | "keyword") && patch.get(id).is_some_and(|value| !value.is_null()) {
                            label.as_str()
                        } else {
                            crate::i18n::tr(label)
                        },
                    )
                    .clicked()
                {
                    chosen = Some(patch.clone());
                }
            }
        });
    });
    if let Some(p) = chosen {
        filter(app, p);
    }
}

pub(crate) fn show(app: &mut LightcraftApp, ui: &mut egui::Ui, page: Option<crate::workspace::FilterPage>) {
    let t = Tokens::get(ui.ctx());
    // one row when there is room, else the metadata pickers and actions go to a second row
    let narrow = page == Some(crate::workspace::FilterPage::Properties) && ui.available_width() < 742.;
    let two_rows = narrow || page.is_none() && ui.available_width() < WIDE;
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), if two_rows { 2.0 * HEIGHT - 8.0 } else { HEIGHT }), Sense::hover());
    ui.painter().rect_filled(bar, 0.0, t.chrome);
    ui.painter().line_segment([bar.left_bottom(), bar.right_bottom()], Stroke::new(1.0, t.divider));
    register(ui, "filterbar", bar);
    let f = app.session.filter.clone();
    let row = |ui: &mut egui::Ui, i: f32| {
        let r = Rect::from_min_size(bar.min + vec2(16.0, 4.0 + i * (HEIGHT - 8.0)), vec2(bar.width() - 32.0, HEIGHT - 8.0));
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)));
        c.spacing_mut().item_spacing.x = if page.is_some() { 0. } else { 4. };
        c
    };
    let mut row1 = row(ui, 0.0);
    let mut row2 = row(ui, 1.0);
    if page != Some(crate::workspace::FilterPage::Metadata) {
        let ui = &mut row1;

        // flags: several can be on at once (any of them matches), as in Lightroom Classic
        caption(ui, "Flag");
        let chosen: Vec<Flag> = f.flags_shown().unwrap_or_default();
        for (id, icon, flag, tip) in [
            ("pick", Icon::FlagPick, Flag::Pick, "Picked"),
            ("none", Icon::Circle, Flag::None, "Unflagged"),
            ("reject", Icon::FlagReject, Flag::Reject, "Rejected"),
        ] {
            let on = chosen.contains(&flag);
            let color = match flag {
                Flag::Pick if on => t.pick,
                Flag::Reject if on => t.reject,
                _ => Color32::TRANSPARENT,
            };
            let icon = if on && flag == Flag::Pick { Icon::FlagPickFilled } else { icon };
            let resp = toggle(ui, id, on, tip, |p, r, c| paint(p, r, icon, if color == Color32::TRANSPARENT { c } else { color }));
            if resp.clicked() {
                // in the bar's order, so the chip reads the same whichever was clicked first
                let names: Vec<String> = [Flag::Pick, Flag::Reject, Flag::None]
                    .into_iter()
                    .filter(|x| if *x == flag { !on } else { chosen.contains(x) })
                    .map(|x| format!("{x:?}").to_lowercase())
                    .collect();
                filter(app, json!({"flag": Value::Null, "flags": names}));
            }
        }
        ui.add_space(14.0);

        // rating: operator + stars
        caption(ui, "Rating");
        let op_label = match f.rating_op {
            RatingOp::AtLeast => "≥",
            RatingOp::Exactly => "=",
            RatingOp::AtMost => "≤",
        };
        picker(
            app,
            ui,
            "ratingOp",
            op_label,
            false,
            [("≥  at least", "atLeast", RatingOp::AtLeast), ("=  exactly", "exactly", RatingOp::Exactly), ("≤  at most", "atMost", RatingOp::AtMost)]
                .into_iter()
                .map(|(l, k, op)| (l.to_string(), json!({"ratingOp": k}), f.rating_op == op))
                .collect(),
        );
        if let Some(r) = crate::rating::Rating::new("filter", f.rating).automation_ids("filter:star").show(ui) {
            filter(app, json!({"rating": r}));
        }
        ui.add_space(14.0);

        // colour labels
        caption(ui, "Label");
        // several labels can be on at once (any of them matches); lit are those `label` and `labels` both let through
        let chosen: Vec<ColorLabel> = f.labels_shown().unwrap_or_default();
        for l in ColorLabel::ALL {
            let on = chosen.contains(&l);
            let name = format!("{l:?}").to_lowercase();
            let tip = crate::i18n::tr_format!("{} label (click more labels to show any of them)", crate::i18n::color_label(&app.session.catalog, l));
            let resp = toggle(ui, &format!("label-{name}"), on, &tip, |p, r, _| {
                if page.is_some() {
                    let swatch = r.shrink(1.5);
                    p.rect_filled(swatch, 1., label_color(l));
                    p.rect_stroke(swatch, 1., Stroke::new(0.7, t.text.gamma_multiply(0.38)), StrokeKind::Inside);
                } else {
                    p.circle_filled(r.center(), 5.5, label_color(l));
                }
            });
            if resp.clicked() {
                let mut next = chosen.clone();
                if on {
                    next.retain(|x| *x != l);
                } else {
                    next.push(l);
                }
                next.sort();
                let names: Vec<String> = next.iter().map(|x| format!("{x:?}").to_lowercase()).collect();
                filter(app, json!({"label": Value::Null, "labels": names}));
            }
        }
        ui.add_space(14.0);

        let ui = if narrow { &mut row2 } else { ui };
        ui.spacing_mut().item_spacing.x = 6.;
        // kind + edited
        let kind_label = match f.kind {
            None => "All types",
            Some(MediaKind::Image) => "Photos",
            Some(MediaKind::Raw) => "Raw",
            Some(MediaKind::Video) => "Videos",
        };
        let kind_label = match f.merged.as_deref() {
            Some("hdr") => "HDR",
            Some("panorama") => "Panoramas",
            Some("hdrPanorama") => "HDR Panoramas",
            Some(_) => "Merged",
            None => kind_label,
        };
        picker(
            app,
            ui,
            "kind",
            kind_label,
            f.kind.is_some() || f.merged.is_some(),
            [
                ("All types", Value::Null, None),
                ("Photos", json!("image"), Some(MediaKind::Image)),
                ("Raw", json!("raw"), Some(MediaKind::Raw)),
                ("Videos", json!("video"), Some(MediaKind::Video)),
            ]
            .into_iter()
            .map(|(l, v, k)| (l.to_string(), json!({"kind": v, "merged": null}), f.kind == k && f.merged.is_none()))
            .chain(
                [("HDR", "hdr"), ("Panoramas", "panorama"), ("HDR Panoramas", "hdrPanorama")]
                    .into_iter()
                    .map(|(l, m)| (l.to_string(), json!({"kind": null, "merged": m}), f.merged.as_deref() == Some(m))),
            )
            .collect(),
        );
        let edited_label = match f.edited {
            None => "Edited or not",
            Some(true) => "Edited",
            Some(false) => "Unedited",
        };
        picker(
            app,
            ui,
            "edited",
            edited_label,
            f.edited.is_some(),
            [("Edited or not", Value::Null, None), ("Edited", json!(true), Some(true)), ("Unedited", json!(false), Some(false))]
                .into_iter()
                .map(|(l, v, e)| (l.to_string(), json!({"edited": v}), f.edited == e))
                .collect(),
        );
    }
    if page == Some(crate::workspace::FilterPage::Properties) {
        return;
    }
    // metadata pickers
    let ui: &mut egui::Ui = if two_rows { &mut row2 } else { &mut row1 };
    ui.spacing_mut().item_spacing.x = 5.;
    let values = app.caches.filter_values(&app.session.catalog);
    let (cameras, lenses, keywords) = (values.cameras.clone(), values.lenses.clone(), values.keywords.clone());
    for (id, key, all_label, current, values) in [
        ("camera", "camera", "Camera", f.camera.clone(), cameras),
        ("lens", "lens", "Lens", f.lens.clone(), lenses),
        ("keyword", "keyword", "Keyword", f.keyword.clone(), keywords),
    ] {
        let mut items = vec![(format!("Any {}", all_label.to_lowercase()), json!({key: Value::Null}), current.is_none())];
        items.extend(values.into_iter().map(|v| (v.clone(), json!({key: v.clone()}), current.as_deref() == Some(v.as_str()))));
        let shown = current.clone().unwrap_or_else(|| all_label.to_string());
        let shown = if shown.chars().count() > 22 { format!("{}…", shown.chars().take(21).collect::<String>()) } else { shown };
        picker(app, ui, id, &shown, current.is_some(), items);
    }

    // save / clear
    ui.add_space(14.0);
    let filtering = app.session.filter != Default::default();
    let save = ui.add_enabled(filtering, egui::Button::new(egui::RichText::new(crate::i18n::tr("Save as Smart Album…")).font(t.font(12.5))));
    register(ui, "button:filterSave", save.rect);
    if save.clicked() {
        let _ = app.run("dialog.newSmartAlbum", json!({}));
    }
    let clear = ui.add_enabled(filtering, egui::Button::new(egui::RichText::new(crate::i18n::tr("Clear")).font(t.font(12.5))));
    register(ui, "button:filterClear", clear.rect);
    if clear.clicked() {
        app.ui.search.clear();
        let _ = app.run("library.clearFilter", json!({}));
    }
    // filter presets: apply one, save the current filter, delete
    let presets = crate::widgets::dropdown(ui, "filterPresets", crate::i18n::tr("Presets"), t.font(12.5), t.text);
    register(ui, "button:filterPresets", presets.rect);
    egui::Popup::menu(&presets).show(|ui| {
        let names: Vec<String> = app.session.filter_presets.iter().map(|f| f.name.clone()).collect();
        for n in &names {
            let r = ui.button(n);
            if r.clicked() {
                let _ = app.run("filter.applyPreset", json!({"name": n}));
            }
            crate::widgets::context_menu(&r, |ui| {
                if ui.button(crate::i18n::tr("Delete Preset")).clicked() {
                    let _ = app.run("filter.deletePreset", json!({"name": n}));
                }
            });
        }
        if names.is_empty() {
            ui.label(egui::RichText::new(crate::i18n::tr("No filter presets yet")).color(t.text_dim));
        }
        ui.separator();
        if ui.add_enabled(filtering, egui::Button::new(crate::i18n::tr("Save Current Filter as Preset…"))).clicked() {
            crate::panels::dialogs::prompt(app, "Save Filter Preset", "Preset name", "", "filter.savePreset", json!({}), "name");
        }
    });
}
