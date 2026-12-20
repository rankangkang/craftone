//! Assisted Culling settings view.

use std::ops::RangeInclusive;

use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _};
use craft::ui::display::{Shade, Text};
use craft::ui::layout_components::Stack;
use craft::ui::runtime::env::ThemeScope;
use craft::ui::text::NumberField;
use craft::ui::value_drag::{Slider, SliderScale};
use egui::Ui;
use lightcraft_workspace_api::dialogs::cull::{self as api, CullSettings};

use crate::form::measuring;
use crate::labels::Labels;
use crate::registry;
use crate::text_field::Edges;

use super::controls;

pub const KEYS: &[&str] = &[
    "Cut",
    "Copy",
    "Paste",
    "Select All",
    "Reject below focus",
    "Blurry photos below the score are flagged as rejects.",
    "0: nothing is rejected.",
    "Pick the sharpest photo of each burst",
    "Stack each burst, best photo on top",
    "Burst: shots at most this far apart",
    "Burst: how alike (loose … strict)",
    "Lower it when a panning or moving burst splits into several groups.",
    "Regroup bursts I arranged by hand",
    "Put bursts right by dragging in Window → Bursts: the first photo of a burst is its pick, and culling again keeps what you arranged.",
    "Scores stay on the photos: filter or make smart albums with Focus and Best of Similar Shots.",
    "1 day",
];

pub const FORMAT_KEYS: &[&str] = &[
    "the {n} selected photos",
    "the {} photos in view",
    "Scores {scope} for focus and exposure and finds similar shots taken within seconds of each other (bursts).",
];

fn register(ui: &Ui, id: &str, response: &egui::Response) {
    if !measuring(ui) {
        registry::register_response(id, response.rect, response);
    }
}

/// A normal drag range and a separate exact-entry range: rendering must not squeeze
/// typed similarity values (including 0 and 1) back into the track's 0.70-0.99.
pub fn number(ui: &mut Ui, id: &str, label: &str, value: &mut f32, similarity: bool) {
    let mut current = f64::from(*value);
    let (drag, typed, step, decimals) = if similarity { (0.70..=0.99, 0.0..=1.0, 0.001, 3) } else { (0.0..=80.0, 0.0..=80.0, 1.0, 0) };
    ui.horizontal(|ui| {
        // Keep the historical field id on the real slider hit target. The exact
        // editor remains immediately after the track for existing typed-entry clients.
        let width = ui.spacing().slider_width;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 24.0), egui::Sense::hover());
        let slider = Slider::new(Bind::bound(&mut current), drag).id_salt((id, "track")).label(label.to_owned()).step(step).show_at(ui, rect);
        register(ui, &format!("slider:{id}"), &slider.response);
        let mut exact = Some(current);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(68.0, 24.0), egui::Sense::hover());
        let shown = NumberField::new(label.to_owned(), Bind::bound(&mut exact))
            .id_salt((id, "number"))
            .range(typed)
            .step(step)
            .snap_typed(true)
            .commit_decimals(decimals)
            .fixed_decimals(decimals)
            .show_at(ui, rect);
        register(ui, &format!("value:{id}"), &shown.response);
        register(ui, id, &slider.response);
        if let Some(exact) = exact.filter(|value| value.is_finite()) {
            current = exact;
        }
        Text::new(label.to_owned()).show(ui);
    });
    if !measuring(ui) {
        *value = current as f32;
    }
}

fn gap(ui: &mut Ui, labels: &Labels, field_edges: Option<Edges>, burst_gap: &mut f32) {
    gap_control(
        ui,
        labels,
        GapControl {
            field_edges,
            name: "field:cullGap",
            value_name: "value:cullGap",
            label: labels.text("Burst: shots at most this far apart"),
            track: 1.0..=600.0,
            caption: true,
        },
        burst_gap,
    );
}

pub struct GapControl<'a> {
    pub field_edges: Option<Edges>,
    pub name: &'a str,
    pub value_name: &'a str,
    pub label: &'a str,
    pub track: RangeInclusive<f64>,
    pub caption: bool,
}

/// A time gap in seconds: a logarithmic track over `track`, and its written value to read or type,
/// from none to a day whatever the track covers.
pub fn gap_control(ui: &mut Ui, labels: &Labels, control: GapControl<'_>, value: &mut f32) {
    let GapControl { field_edges, name, value_name, label, track, caption } = control;
    let burst_gap = value;
    let mut current = f64::from(*burst_gap);
    ui.horizontal(|ui| {
        let width = ui.spacing().slider_width;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 24.0), egui::Sense::hover());
        let mut on_track = current.clamp(*track.start(), *track.end());
        let shown_on_track = on_track;
        let slider = Slider::new(Bind::bound(&mut on_track), track.clone())
            .id_salt((name, "track"))
            .label(label.to_owned())
            .scale(SliderScale::Log)
            .show_at(ui, rect);
        register(ui, name, &slider.response);
        if !measuring(ui) && on_track != shown_on_track {
            current = on_track.round();
        }
        // The written value: what is typed is read when it is committed; while it is edited the draft stays.
        let draft_id = egui::Id::unique((value_name, "draft"));
        let mut text: String = ui.data(|data| data.get_temp(draft_id)).unwrap_or_else(|| api::fmt_gap(current, labels.text("1 day")));
        let options = crate::text_field::Options {
            menu: [labels.text("Cut"), labels.text("Copy"), labels.text("Paste"), labels.text("Select All")],
            edges: field_edges,
        };
        let field = crate::text_field::TextField::singleline(value_name, &mut text).label(label).width(80.0).select_on_focus(true).show(ui, options);
        if !measuring(ui) {
            if field.committed()
                && let Some(typed) = api::parse_gap(&text, labels.text("1 day"))
            {
                current = typed.clamp(0.0, f64::from(api::MAX_BURST_GAP));
            }
            if field.editing {
                ui.data_mut(|data| data.insert_temp(draft_id, text));
            } else {
                ui.data_mut(|data| data.remove::<String>(draft_id));
            }
        }
        if caption {
            Text::new(label.to_owned()).show(ui);
        }
    });
    if !measuring(ui) {
        *burst_gap = current as f32;
    }
}

/// Production culling controls; the parent dialog still owns Cancel/OK and modality.
pub fn body(
    ui: &mut Ui,
    labels: &Labels,
    field_edges: Option<Edges>,
    mode: craft::theme::Mode,
    settings: &mut CullSettings,
    selected: usize,
    visible: usize,
) {
    let scope = if selected > 1 {
        labels.format("the {n} selected photos", &[("n", selected.to_string())])
    } else {
        labels.format("the {} photos in view", &[("", visible.to_string())])
    };
    let intro = labels
        .format("Scores {scope} for focus and exposure and finds similar shots taken within seconds of each other (bursts).", &[("scope", scope)]);
    Stack::new().theme(ThemeScope::new().mode(mode)).show(ui, |ui, _| {
        Text::new(intro.clone()).show(ui);
        ui.add_space(6.0);
        number(ui, "field:cullReject", labels.text("Reject below focus"), &mut settings.reject_below, false);
        Text::new(
            labels
                .text(if settings.reject_below > 0.0 { "Blurry photos below the score are flagged as rejects." } else { "0: nothing is rejected." })
                .to_owned(),
        )
        .shade(Shade::Muted)
        .show(ui);
        controls::check_as(ui, "cull-pick-best", "check:cullPick", labels.text("Pick the sharpest photo of each burst"), &mut settings.pick_best);
        controls::check_as(
            ui,
            "cull-stack-groups",
            "check:cullStack",
            labels.text("Stack each burst, best photo on top"),
            &mut settings.stack_groups,
        );
        ui.add_space(6.0);
        gap(ui, labels, field_edges, &mut settings.burst_gap);
        number(ui, "field:cullSimilar", labels.text("Burst: how alike (loose … strict)"), &mut settings.similarity, true);
        if !measuring(ui) {
            settings.clamp_burst();
        }
        Text::new(labels.text("Lower it when a panning or moving burst splits into several groups.").to_owned()).shade(Shade::Muted).show(ui);
        controls::check_as(
            ui,
            "cull-reset-bursts",
            "check:cullResetBursts",
            labels.text("Regroup bursts I arranged by hand"),
            &mut settings.reset_bursts,
        );
        Text::new(labels.text(
            "Put bursts right by dragging in Window → Bursts: the first photo of a burst is its pick, and culling again keeps what you arranged.",
        ).to_owned())
        .shade(Shade::Muted)
        .show(ui);
        Text::new(labels.text("Scores stay on the photos: filter or make smart albums with Focus and Best of Similar Shots.").to_owned())
            .shade(Shade::Muted)
            .show(ui);
    });
}
