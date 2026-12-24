//! The standalone Color Mixer / Point Color view: display data and typed actions only.
use craft::behavior::{NavShape, Proposal};
use craft::theme::Srgba;
use craft::ui::choice::{Checkbox, RadioGroup, Swatch};
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _};
use egui::{Align2, CornerRadius, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use lightcraft_workspace_api::{
    PhotoRef,
    mixer::{Action, Adjust, Band, Group, Mixer, Tab, Targeted, Tool},
};

use crate::{
    basic::{self, Placed, Scope},
    form::measuring,
    hit_area::HitArea,
    icons::{Icon, paint},
    labels::Labels,
    registry::{register, register_response},
    theme::Tokens,
};

pub const KEYS: &[&str] = &[
    "Adjust",
    "Aqua",
    "All",
    "Auto",
    "B&W Mix",
    "B&W Mixer",
    "Blue",
    "Color",
    "Color Mixer",
    "Delete",
    "Green",
    "HSL",
    "Hue",
    "Luminance",
    "Magenta",
    "Mixer",
    "Orange",
    "Pick a colour on the photo with the eyedropper.",
    "Point Color",
    "Purple",
    "Range",
    "Red",
    "Sample a colour on the photo",
    "Saturation",
    "Set the mix from the photo's colours",
    "Targeted Adjustment",
    "Targeted adjustment: drag up/down on the photo to adjust the colours there",
    "Visualize range",
    "Yellow",
    "aqua",
    "blue",
    "green",
    "magenta",
    "orange",
    "purple",
    "red",
    "yellow",
];

const PANEL_LEFT: f32 = 24.0;
const PANEL_RIGHT: f32 = 22.0;

fn panel_margin(top: f32, bottom: f32) -> egui::Margin {
    egui::Margin { left: PANEL_LEFT as i8, right: PANEL_RIGHT as i8, top: top as i8, bottom: bottom as i8 }
}

fn panel_row(ui: &Ui) -> egui::Margin {
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    panel_margin(gap.row, gap.row)
}

fn srgba(color: [u8; 3]) -> Srgba {
    Srgba::rgb(color[0] as f32 / 255.0, color[1] as f32 / 255.0, color[2] as f32 / 255.0)
}

/// One rendered section: typed actions and the scalar rows whose input the adapter applies.
pub struct Shown {
    pub actions: Vec<Action>,
    pub rows: Vec<Placed>,
}

/// Complete Color Mixer / Point Color section, preserving the original layout and automation ids.
pub fn show(ui: &mut Ui, model: &Mixer, scope: Scope, instrument: bool, text: &Labels, options: crate::text_field::Options<'_>) -> Shown {
    let mut shown = Shown { actions: Vec::new(), rows: Vec::new() };
    ui.push_id(("mixer", model.photo), |ui| show_inner(ui, model, scope, instrument, text, options, &mut shown));
    shown
}

/// The Point Color tab alone, for hosts and tests that compose sections separately.
pub fn show_point_color(ui: &mut Ui, model: &Mixer, scope: Scope, text: &Labels, options: crate::text_field::Options<'_>) -> Shown {
    let mut shown = Shown { actions: Vec::new(), rows: Vec::new() };
    ui.push_id(("mixer", model.photo), |ui| point_color(ui, model, scope, text, options, &mut shown));
    shown
}

fn show_inner(ui: &mut Ui, model: &Mixer, scope: Scope, instrument: bool, text: &Labels, options: crate::text_field::Options<'_>, shown: &mut Shown) {
    if model.bw {
        mixer_by_color(ui, model, scope, text, options, shown);
        return;
    }
    let tabs: Vec<(&str, &str)> = Tab::ALL.iter().map(|tab| (text.text(tab.label()), tab.key())).collect();
    let active_tab = Tab::ALL.iter().position(|tab| *tab == model.tab);
    if let Some(index) =
        egui::Frame::NONE.inner_margin(panel_row(ui)).show(ui, |ui| segmented(ui, "mixerTab", &tabs, active_tab, tabs.len(), instrument)).inner
        && let Some(&tab) = Tab::ALL.get(index)
    {
        shown.actions.push(Action::SetTab { photo: model.photo, tab });
    }
    if model.tab == Tab::Point {
        point_color(ui, model, scope, text, options, shown);
        return;
    }
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    let t = Tokens::get(ui.ctx());
    egui::Frame::NONE.inner_margin(panel_margin(gap.row, 0.0)).show(ui, |ui| {
        ui.label(RichText::new(text.text("Adjust")).color(t.text_dim).size(11.5));
    });
    let adjusts: Vec<(&str, &str)> = Adjust::ALL.iter().map(|adjust| (text.text(adjust.label()), adjust.key())).collect();
    let active_adjust = Adjust::ALL.iter().position(|adjust| *adjust == model.adjust);
    if let Some(index) = egui::Frame::NONE
        .inner_margin(panel_row(ui))
        .show(ui, |ui| segmented(ui, "mixerAdjust", &adjusts, active_adjust, adjusts.len(), instrument))
        .inner
        && let Some(&adjust) = Adjust::ALL.get(index)
    {
        shown.actions.push(Action::SetAdjust { photo: model.photo, adjust });
    }
    if model.adjust == Adjust::Color {
        mixer_by_color(ui, model, scope, text, options, shown);
        return;
    }
    let groups: Vec<(&str, &str)> = Group::ALL.iter().map(|group| (text.text(group.label()), group.key())).collect();
    let active_group = Group::ALL.iter().position(|group| *group == model.group).unwrap_or(0);
    egui::Frame::NONE.inner_margin(panel_row(ui)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap.section;
            for ((label, key), group) in groups.iter().zip(Group::ALL) {
                if group_tab(ui, &format!("mixerGroup-{key}"), label, active_group == Group::ALL.iter().position(|g| *g == group).unwrap_or(0)) {
                    shown.actions.push(Action::SetGroup { photo: model.photo, group });
                }
            }
        });
    });
    let active: &[Group] = match model.group {
        Group::Sat => &[Group::Sat],
        Group::Lum => &[Group::Lum],
        Group::All => &[Group::Hue, Group::Sat, Group::Lum],
        Group::Hue => &[Group::Hue],
    };
    let all = active.len() > 1;
    let mut row = 0usize;
    for &group in active {
        let label = text.text(group.label());
        let key = group.key();
        let tool = match group {
            Group::Hue => Targeted::Hue,
            Group::Sat => Targeted::Sat,
            _ => Targeted::Lum,
        };
        let mut margin = panel_margin(if all { gap.section } else { gap.row }, 0.0);
        margin.left -= gap.inline as i8;
        egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap.inline;
                let active = model.tool == Some(Tool::Targeted(tool));
                let button = crate::icon_button::show(
                    ui,
                    &format!("tatMixer-{key}"),
                    Icon::Target,
                    vec2(24.0, 24.0),
                    active,
                    ui.is_enabled(),
                    text.text("Targeted adjustment: drag up/down on the photo to adjust the colours there"),
                );
                if !measuring(ui) {
                    ui.ctx().accesskit_node_builder(button.response.id, |node| {
                        node.set_label(format!("{} ({label})", text.text("Targeted Adjustment")));
                    });
                }
                if button.clicked() {
                    shown.actions.push(Action::ToggleTargeted { photo: model.photo, targeted: tool });
                }
                if all {
                    let r = ui.label(RichText::new(label).color(Tokens::get(ui.ctx()).text).strong().size(12.0));
                    if !measuring(ui) {
                        register(ui, format!("mixerHeading:{key}"), r.rect);
                    }
                }
            });
        });
        for _ in 0..Band::ALL.len() {
            if let Some(s) = model.scalars.get(row) {
                shown.rows.push(basic::scalar(ui, s, row, scope, text, options));
            }
            row += 1;
        }
    }
}

fn mixer_by_color(ui: &mut Ui, model: &Mixer, scope: Scope, text: &Labels, options: crate::text_field::Options<'_>, shown: &mut Shown) {
    let t = Tokens::get(ui.ctx());
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    if let Some(band) = band_picker(ui, model, text) {
        shown.actions.push(Action::SetBand { photo: model.photo, band });
    }
    egui::Frame::NONE.inner_margin(panel_margin(0.0, gap.row)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap.inline;
            let (r, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
            paint(ui.painter(), r, Icon::Target, t.icon);
            let items: &[(Targeted, &'static str)] = if model.bw {
                &[(Targeted::Lum, "B&W Mix")]
            } else {
                &[(Targeted::Hue, "Hue"), (Targeted::Sat, "Saturation"), (Targeted::Lum, "Luminance")]
            };
            for &(target, label) in items {
                let active = model.tool == Some(Tool::Targeted(target));
                let button = crate::text_button::show_owned(
                    ui,
                    &format!("tatMixer-{}", target.key()),
                    text.text(label),
                    active,
                    egui::Id::unique(("mixer-button", model.photo)),
                )
                .on_hover_text(text.text("Targeted adjustment: drag up/down on the photo to adjust the colours there"));
                if button.clicked() {
                    shown.actions.push(Action::ToggleTargeted { photo: model.photo, targeted: target });
                }
            }
        });
    });
    let mut row = 0usize;
    if model.bw {
        egui::Frame::NONE.inner_margin(panel_margin(0.0, gap.row)).show(ui, |ui| {
            ui.horizontal(|ui| {
                let button = crate::text_button::show_owned(ui, "bwAuto", text.text("Auto"), false, egui::Id::unique(("mixer-button", model.photo)))
                    .on_hover_text(text.text("Set the mix from the photo's colours"));
                if button.clicked() {
                    shown.actions.push(Action::AutoBwMix { photo: model.photo });
                }
            });
        });
        if let Some(s) = model.scalars.first() {
            shown.rows.push(basic::scalar(ui, s, 0, scope, text, options));
        }
    } else {
        for _ in 0..Targeted::ALL.len() {
            if let Some(s) = model.scalars.get(row) {
                shown.rows.push(basic::scalar(ui, s, row, scope, text, options));
            }
            row += 1;
        }
    }
}

fn point_color(ui: &mut Ui, model: &Mixer, scope: Scope, text: &Labels, options: crate::text_field::Options<'_>, shown: &mut Shown) {
    let t = Tokens::get(ui.ctx());
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    let n = model.point_colors.len();
    egui::Frame::NONE.inner_margin(panel_row(ui)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap.inline;
            let active = model.tool == Some(Tool::PointColor);
            let full = n >= model.max_point_colors;
            let picker = crate::icon_button::show(
                ui,
                "pointColorPicker",
                Icon::Picker,
                vec2(26.0, 26.0),
                active,
                !full && ui.is_enabled(),
                text.text("Sample a colour on the photo"),
            );
            if picker.clicked() {
                shown.actions.push(Action::TogglePointColorPicker { photo: model.photo });
            }
            if n > 0
                && let Some(index) = swatches(ui, model.photo, &model.point_colors, model.point_color_index, text)
            {
                shown.actions.push(Action::SelectPointColor { photo: model.photo, index });
            }
        });
    });
    if n == 0 {
        egui::Frame::NONE.inner_margin(panel_row(ui)).show(ui, |ui| {
            ui.label(RichText::new(text.text("Pick a colour on the photo with the eyedropper.")).size(12.0).color(t.text_dim));
        });
        return;
    }
    let mut row = 0usize;
    for _ in 0..4 {
        if let Some(s) = model.scalars.get(row) {
            shown.rows.push(basic::scalar(ui, s, row, scope, text, options));
        }
        row += 1;
    }
    basic::subtitle(ui, text.text("Range"));
    for _ in 0..4 {
        if let Some(s) = model.scalars.get(row) {
            shown.rows.push(basic::scalar(ui, s, row, scope, text, options));
        }
        row += 1;
    }
    egui::Frame::NONE.inner_margin(panel_row(ui)).show(ui, |ui| {
        ui.horizontal(|ui| {
            if let Some(on) = visualize(ui, model.photo, model.visualize_range, text) {
                shown.actions.push(Action::SetVisualizeRange { photo: model.photo, on });
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let button = crate::text_button::show_owned(
                    ui,
                    "pointColorDelete",
                    text.text("Delete"),
                    false,
                    egui::Id::unique(("mixer-button", model.photo)),
                );
                if button.clicked() {
                    shown.actions.push(Action::DeletePointColor { photo: model.photo, index: model.point_color_index });
                }
            });
        });
    });
}

fn segmented(ui: &mut Ui, id: &str, items: &[(&str, &str)], active: Option<usize>, per_row: usize, instrument: bool) -> Option<usize> {
    let t = Tokens::get(ui.ctx());
    let per_row = per_row.max(1);
    let gap = if instrument { 0.0 } else { 4.0 };
    let w = ui.available_width();
    let seg_w = ((w - gap * (per_row as f32 - 1.0)) / per_row as f32).max(24.0);
    let mut clicked = None;
    for (row_i, row) in items.chunks(per_row).enumerate() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (j, (label, key)) in row.iter().enumerate() {
                let i = row_i * per_row + j;
                let (_, r) = ui.allocate_space(vec2(seg_w, 24.0));
                if measuring(ui) {
                    let fill = if active == Some(i) { t.pressed } else { t.button };
                    ui.painter().rect_filled(r, CornerRadius::same(4), fill);
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, *label, t.semibold(11.5), t.text);
                    continue;
                }
                let resp = HitArea::new((*label).to_owned(), ui.scope_id().with(("segment", id, *key)))
                    .widget(format!("button:{id}-{key}"))
                    .selected(active == Some(i))
                    .show_at(ui, r);
                let fill = if active == Some(i) {
                    t.pressed
                } else if resp.hovered() {
                    t.hover
                } else {
                    t.button
                };
                let p = ui.painter();
                p.rect_filled(r, CornerRadius::same(4), fill);
                p.text(r.center(), Align2::CENTER_CENTER, *label, t.semibold(11.5), t.text);
                resp.face_under_ring();
                if resp.clicked() {
                    clicked = Some(i);
                }
            }
        });
    }
    clicked
}

/// A word tab (Hue, Saturation…): bright and underlined when it is the one shown.
fn group_tab(ui: &mut Ui, id: &str, label: &str, active: bool) -> bool {
    let t = Tokens::get(ui.ctx());
    let font = t.semibold(11.5);
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font.clone(), t.text);
    let (_, r) = ui.allocate_space(vec2(galley.size().x, 20.0));
    if measuring(ui) {
        ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, label, font, if active { t.text } else { t.text_dim });
        if active {
            ui.painter().line_segment([pos2(r.left(), r.bottom() - 1.0), pos2(r.right(), r.bottom() - 1.0)], Stroke::new(1.5, t.text));
        }
        return false;
    }
    let resp = HitArea::new(label.to_owned(), ui.scope_id().with(("mixer-group", id))).widget(format!("button:{id}")).selected(active).show_at(ui, r);
    let colour = if active || resp.hovered() { t.text } else { t.text_dim };
    ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, label, font, colour);
    if active {
        ui.painter().line_segment([pos2(r.left(), r.bottom() - 1.0), pos2(r.right(), r.bottom() - 1.0)], Stroke::new(1.5, t.text));
    }
    resp.face_under_ring();
    resp.clicked()
}

fn band_picker(ui: &mut Ui, model: &Mixer, text: &Labels) -> Option<Band> {
    let label = text.text(if model.bw { "B&W Mixer" } else { "Color Mixer" }).to_owned();
    let labels: Vec<String> = Band::ALL.iter().map(|band| text.text(band.key()).to_owned()).collect();
    let real = !measuring(ui);
    let interactive = real && ui.is_enabled();
    egui::Frame::NONE
        .inner_margin(panel_row(ui))
        .show(ui, |ui| {
            let width = ui.available_width().min((ui.clip_rect().right() - ui.cursor().left()).max(1.0)).max(1.0);
            let measure = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
            let sizes: Vec<_> = Band::ALL
                .iter()
                .enumerate()
                .map(|(index, _)| {
                    Swatch::new(labels[index].clone(), srgba(model.band_colors[index])).member(index as u8).measure_in(&measure, Proposal::Ideal)
                })
                .collect();
            let side = sizes.iter().map(|size| size.x.max(size.y)).fold(1.0_f32, f32::max);
            let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap.inline;
            let mut columns = Band::ALL.len();
            while columns > 1 && columns as f32 * side + (columns - 1) as f32 * gap > width {
                columns /= 2;
            }
            let chosen = model.band.index() as u8;
            let group = || {
                RadioGroup::new(label.clone(), Bind::given(chosen))
                    .id_salt(("mixer-band-picker", model.photo))
                    .nav(NavShape::Flat)
                    .enabled(interactive)
            };
            let mut measure_body = |ui: &mut Ui, _: &mut craft::ui::contract::BodyCx<'_>| {
                ui.spacing_mut().item_spacing.y = gap;
                for start in (0..Band::ALL.len()).step_by(columns) {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for _ in start..(start + columns).min(Band::ALL.len()) {
                            ui.allocate_space(vec2(side, side));
                        }
                    });
                }
            };
            let size = group().measure_in(&measure, Proposal::Ideal, &mut measure_body);
            let (rect, _) = ui.allocate_exact_size(vec2(width, size.y.max(side)), Sense::hover());
            if !real {
                return None;
            }
            let mut activated = None;
            let mut body = |ui: &mut Ui, _: &mut craft::ui::contract::BodyCx<'_>| {
                ui.spacing_mut().item_spacing.y = gap;
                for start in (0..Band::ALL.len()).step_by(columns) {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for index in start..(start + columns).min(Band::ALL.len()) {
                            let shown = Swatch::new(labels[index].clone(), srgba(model.band_colors[index]))
                                .member(index as u8)
                                .id_salt(("mixer-band", model.photo, Band::ALL[index].key()))
                                .show(ui);
                            if !measuring(ui) {
                                register_response(format!("mixerBand:{}", Band::ALL[index].key()), shown.response.interact_rect, &shown.response);
                                if interactive && shown.response.enabled() && shown.clicked {
                                    activated = Some(index);
                                }
                            }
                        }
                    });
                }
            };
            let shown = group().show_at(ui, rect, &mut body);
            if !interactive {
                return None;
            }
            shown.output.events.committed().copied().map(usize::from).or(activated).and_then(|index| Band::ALL.get(index).copied())
        })
        .inner
}

fn point_color_gap(ui: &Ui) -> f32 {
    craft::ui::runtime::env::Env::of(ui).tokens.space.gap.inline
}

/// Point Color swatches, one radio group with distinct ids even when two colours match.
pub fn swatches(ui: &mut Ui, photo: PhotoRef, colors: &[[u8; 3]], selected: usize, text: &Labels) -> Option<usize> {
    let measuring_now = measuring(ui);
    let gap = point_color_gap(ui);
    let label = text.text("Point Color").to_owned();
    let labels: Vec<String> = (0..colors.len()).map(|index| format!("{} {}", text.text("Point Color"), index + 1)).collect();
    let measure = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
    let sizes: Vec<_> = colors
        .iter()
        .enumerate()
        .map(|(index, color)| Swatch::new(labels[index].clone(), srgba(*color)).member(index as u8).measure_in(&measure, Proposal::Ideal))
        .collect();
    let side = sizes.iter().map(|size| size.x.max(size.y)).fold(1.0_f32, f32::max);
    let group_enabled = ui.is_enabled();
    let chosen = selected.min(usize::from(u8::MAX)) as u8;
    let group =
        || RadioGroup::new(label.clone(), Bind::given(chosen)).id_salt(("pointColorSamples", photo)).nav(NavShape::Flat).enabled(group_enabled);
    let width = ui.available_width().max(1.0);
    let child =
        ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(ui.cursor().min, vec2(width, f32::INFINITY))).sizing_pass().invisible());
    let mut measure_body = |ui: &mut Ui, _: &mut craft::ui::contract::BodyCx<'_>| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for _ in colors {
                ui.allocate_space(vec2(side, side));
            }
        });
    };
    let size = group().measure_in(&child, Proposal::Ideal, &mut measure_body);
    let (rect, _) = ui.allocate_exact_size(vec2(size.x.min(width), size.y.max(24.0)), Sense::hover());
    if measuring_now {
        return None;
    }
    let mut body = |ui: &mut Ui, _: &mut craft::ui::contract::BodyCx<'_>| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (index, color) in colors.iter().enumerate() {
                let id = format!("pointColor:{index}");
                let shown = Swatch::new(labels[index].clone(), srgba(*color)).member(index as u8).id_salt(("pointColor", photo, index)).show(ui);
                if !measuring(ui) {
                    register_response(id, shown.response.rect, &shown.response);
                }
            }
        });
    };
    let shown = group().show_at(ui, rect, &mut body);
    if !ui.is_enabled() {
        return None;
    }
    shown.output.events.committed().copied().map(usize::from)
}

/// Point Color "Visualize range": a local binding commits only on a real pass.
pub fn visualize(ui: &mut Ui, photo: PhotoRef, on: bool, text: &Labels) -> Option<bool> {
    let label = text.text("Visualize range").to_owned();
    let checkbox = || Checkbox::new(Bind::given(on)).id_salt(("pointColorVisualize", photo)).label(label.clone());
    if measuring(ui) {
        let child = ui.new_child(egui::UiBuilder::new().max_rect(ui.available_rect_before_wrap()).sizing_pass().invisible());
        let size = checkbox().measure_in(&child, Proposal::Ideal);
        ui.allocate_space(size);
        return None;
    }
    let shown = Checkbox::new(Bind::given(on)).id_salt(("pointColorVisualize", photo)).label(label).show(ui);
    register_response("pointColorVisualize", shown.response.rect, &shown.response);
    if !ui.is_enabled() {
        return None;
    }
    shown.events.committed().copied().filter(|value| *value != on)
}
