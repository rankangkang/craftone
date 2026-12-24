use super::{
    Align2, ControlSpec, DevelopSettings, LightcraftApp, PhotoId, Section, Sense, SliderOut, Tokens, Track, Value, divider, json, pos2, vec2,
};
use crate::state::InteractionOwner;
use crate::widgets::{PANEL_LEFT, panel_row, slider_on};
use crate::workspace::editing::apply;
use lightcraft_workspace_api::edit::Adjustment;

/// Commit a slider interaction: begin → live updates → end, so a drag is one undo step, and a typed value, a key
/// step or a reset (which begin and stop at once) is one too. An abandoned drag cancels the interaction it began,
/// which restores the settings from before it without an undo step — unless an edit was committed to the photo
/// during the drag, which stays and is not restored over.
pub fn apply_slider_out(
    app: &mut LightcraftApp,
    spec: &ControlSpec,
    out: SliderOut,
    mut set: impl FnMut(&mut LightcraftApp, f64) -> Result<Value, String>,
) {
    if out.cancelled {
        if app.ui.dragging_control.as_deref() == Some(spec.id) {
            // Cancel only the interaction this drag began. The control's id names the slider, not the engine's
            // interaction: an automation client can have begun its own in the middle of the drag
            // (`develop.beginInteraction` ends the drag's), and that one's settings are not the drag's to restore.
            if owns_live(app) {
                let _ = app.run("develop.cancelInteraction", json!({}));
            }
            release(app);
        }
        return;
    }
    if out.drag_started {
        let begun = app.run("develop.beginInteraction", json!({"label": spec.label})).is_ok();
        app.ui.dragging_control = Some(spec.id.to_string());
        // a begin that failed began no interaction this drag may later end or cancel
        app.ui.dragging_interaction = if begun { app.runtime().session().interaction.as_ref().map(InteractionOwner::of) } else { None };
    }
    if let Some(v) = out.value {
        let _ = set(app, v);
    }
    if out.drag_stopped {
        // As with a cancel: only the drag's own interaction is ended. One another client began in its place is
        // that client's to finish.
        if owns_live(app) {
            let _ = app.run("develop.endInteraction", json!({}));
        }
        release(app);
    }
}

/// Whether the session's live engine interaction is the one the dragged control's slider began. A drag that
/// recorded no interaction (`None`) has only its control's id to go on, as before.
fn owns_live(app: &LightcraftApp) -> bool {
    app.ui.dragging_interaction.as_ref().is_none_or(|owner| owner.is_live(app.runtime().session()))
}

/// The drag is over: it owns no engine interaction any more.
fn release(app: &mut LightcraftApp) {
    app.ui.dragging_control = None;
    app.ui.dragging_interaction = None;
}

pub(crate) fn control(app: &mut LightcraftApp, ui: &mut egui::Ui, d: &DevelopSettings, id: &str, enabled: bool) {
    let Some((spec, parameter)) = lightcraft_workspace_runtime::edit::global(d, id, enabled) else { return };
    let v = parameter.value;
    // a typed draft or a gesture belongs to the photo it began on
    let out = slider_on(ui, spec, v, enabled, None, egui::Id::unique(app.runtime().active_photo_id()), app.ui.settings.temp_scale);
    apply(app, spec, out, Adjustment::Global(id));
}

/// Relative temperature scale for rendered (non-raw) files: −100..100 ↔ Kelvin via mired shift.
pub(super) const REL_TEMP: ControlSpec = ControlSpec {
    id: "wb.tempRel",
    label: "Temp",
    section: Section::Color,
    min: -100.0,
    max: 100.0,
    default: 0.0,
    step: 1.0,
    decimals: 0,
    track: Track::Temp,
};

pub(super) const REL_TINT: ControlSpec = ControlSpec {
    id: "wb.tintRel",
    label: "Tint",
    section: Section::Color,
    min: -100.0,
    max: 100.0,
    default: 0.0,
    step: 1.0,
    decimals: 0,
    track: Track::Tint,
};

pub(super) use lightcraft_workspace_runtime::edit::{kelvin as rel_to_k, relative_temperature as k_to_rel};

pub fn sub_title(ui: &mut egui::Ui, title: &str) {
    let t = Tokens::get(ui.ctx());
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    ui.painter().text(pos2(r.left() + PANEL_LEFT, r.center().y + 4.0), Align2::LEFT_CENTER, crate::i18n::tr(title), t.semibold(13.0), t.text_label);
}

pub(super) fn section(
    app: &mut LightcraftApp,
    ui: &mut egui::Ui,
    d: &DevelopSettings,
    id: &str,
    title: &str,
    body: impl FnOnce(&mut LightcraftApp, &mut egui::Ui, &DevelopSettings),
) {
    use lightcraft_workspace_ui::sections::{self, Action};
    let photo = lightcraft_workspace_runtime::edit::target(app.runtime().session(), lightcraft_workspace_api::edit::Object::Global).map(|t| t.photo);
    let open = app.ui.section_open(id);
    for action in sections::section(
        ui,
        sections::State {
            owner: app.ui.presentation().workspace_controls.then_some(photo).flatten(),
            id,
            open,
            enabled: (id != "wb").then(|| d.section_enabled(id)),
            single: app.ui.single_panel,
            workspace: app.ui.presentation().workspace_controls,
        },
        sections::Text { title: crate::i18n::tr(title), eye: crate::i18n::tr("Show / hide"), solo: crate::i18n::tr("Solo Mode") },
    ) {
        let result = match action {
            Action::Toggle { solo } => app.run(&format!("section.{id}"), json!({"solo":solo})),
            Action::Enabled(on) => photo
                .ok_or_else(|| "No photo selected".to_string())
                .and_then(|photo| {
                    lightcraft_workspace_runtime::edit::section_change(
                        app.runtime().session(),
                        lightcraft_workspace_api::edit::SectionChange { photo, section: id.into(), enabled: on },
                    )
                })
                .and_then(|(id, p)| app.run(id, p)),
            Action::Solo(on) => app.run("view.soloSections", json!({"on":on})),
        };
        if let Err(e) = result {
            app.toast(ui.ctx(), e);
        }
    }
    if open {
        body(app, ui, d);
    }
    divider(ui);
}

// ------------------------------------------------------------------------------ HDR

/// The Light panel's HDR settings while HDR editing is on (the switch itself is the HDR button
/// next to B&W): Visualize HDR range and the headroom limit. They slide open and shut with the
/// histogram's change of layout; another photo shows its own at once.
pub(super) fn hdr_row(app: &mut LightcraftApp, ui: &mut egui::Ui, d: &DevelopSettings, id: PhotoId) {
    super::hdr_flow::drawer(ui, egui::Id::unique(("hdrSettings", id)), d.hdr.enabled, |ui| hdr_settings(app, ui, d));
}

fn hdr_settings(app: &mut LightcraftApp, ui: &mut egui::Ui, d: &DevelopSettings) {
    egui::Frame::NONE.inner_margin(panel_row(ui)).show(ui, |ui| {
        use craft::behavior::Proposal;
        use craft::ui::choice::Checkbox;
        use craft::ui::contract::{Bind, Props as _, Show as _, Sizing};

        let current = app.ui.hdr_visualize;
        let help = "Grey below SDR white; yellow, orange, red, magenta up to 1, 2, 3 and over 3 stops above it";
        let checkbox = || {
            // This is a global app preference, not a photo develop value. No per-photo copy is kept.
            Checkbox::new(Bind::given(current)).id_salt("hdr-visualize").label("Visualize HDR").tooltip(help).sizing(Sizing::FillWidth)
        };
        if ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx()) {
            // The animated parent still receives geometry, but speculative passes must not mount or activate the control.
            let child = ui.new_child(egui::UiBuilder::new().max_rect(ui.available_rect_before_wrap()).sizing_pass().invisible());
            let size = checkbox().measure_in(&child, Proposal::Ideal);
            ui.allocate_exact_size(size, egui::Sense::hover());
            return;
        }
        let shown = checkbox().show(ui);
        crate::widgets::register_response("check:hdrVisualize", shown.response.interact_rect, &shown.response);
        if let Some(on) = shown.events.committed().copied().filter(|on| ui.is_enabled() && *on != current) {
            app.ui.hdr_visualize = on;
        }
    });
    control(app, ui, d, "hdr.maxEv", true);
}

/// The preview-only notice's Reload from Disk: re-read the photo's file (a raw a newer version can
/// decode, whose drive was offline when the library opened) in the background; a toast says what
/// came of it once it's done (`crate::reload`).
pub(crate) fn reload_preview_only(app: &mut LightcraftApp, ctx: &egui::Context, id: PhotoId) {
    let photo = lightcraft_workspace_runtime::photos::key(app.runtime().session(), id);
    let command = lightcraft_workspace_runtime::header::command(
        app.runtime().session(),
        &lightcraft_workspace_api::header::Action::Reload { photo },
        None,
        None,
    );
    match command.and_then(|(id, params)| app.run(id, params)) {
        Err(e) => crate::reload::report_error(app, ctx, e),
        Ok(r) if r["background"] == true => {}
        // No file was scheduled. The background callback reports individual file errors.
        Ok(_) if app.runtime().session().catalog.photo(id).is_some_and(|p| p.preview_only.is_none()) => {
            app.toast(ctx, crate::i18n::tr("This raw is now developed from its raw data"));
        }
        Ok(_) => app.toast(ctx, crate::i18n::tr("This raw variant still can't be decoded")),
    }
}

/// The Reset button's tooltip with the reset shortcut as this platform writes it (issue #1751).
pub(super) fn reset_tip(keymap: &crate::shortcuts::Keymap, mac: bool) -> String {
    let base = crate::i18n::tr("Reset all edits");
    match crate::shortcuts::shortcut_of(keymap, "develop.reset") {
        Some(sc) => format!("{base} ({})", crate::menubar::shortcut_text(sc, mac)),
        None => base.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header_buttons(ui: &mut egui::Ui, bw: bool, hdr: bool, reset_tip: &str) -> lightcraft_workspace_ui::header::Clicks {
        let labels = lightcraft_workspace_ui::labels::Labels::new(
            ["Auto", "B&W", "HDR", "Reset"].into_iter().map(|key| (key, crate::i18n::tr(key).to_owned())),
        );
        let photo = lightcraft_workspace_api::PhotoRef { library: 0, id: 0 };
        lightcraft_workspace_ui::header::standard_buttons(ui, bw, hdr, reset_tip, &labels, photo)
    }

    /// The Edit header's buttons never cover each other or run past the panel, in any language: a button that doesn't
    /// fit starts the next row, and Reset stays right-aligned. Before, Reset covered HDR in 11 of the 18 languages at
    /// the default 222 pt (German *Zurücksetzen* among them) and in all but the two Chinese ones at some width. 200 pt
    /// is about the narrowest panel (`RIGHT_WIDTH.min` less the margins).
    #[test]
    fn edit_header_buttons_do_not_overlap_in_any_language() {
        use crate::i18n::Locale;
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        crate::theme::apply(&ctx);
        let mut wrapped = Vec::new();
        for &locale in Locale::ALL {
            crate::i18n::set_language(locale);
            for width in [200.0, 222.0, 260.0, 400.0] {
                let mut rects = Vec::new();
                for frame in 0..2 {
                    let raw = crate::headless::HeadlessView::raw_input(vec2(width, 200.0), 1.0, frame as f64 / 60.0, vec![]);
                    let mut out = ctx.run_ui(raw, |ui| {
                        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
                            header_buttons(ui, false, false, "");
                        });
                    });
                    out.textures_delta.clear();
                    rects = crate::widgets::take_registry(&ctx);
                }
                let get = |id: &str| rects.iter().find(|(i, _)| i == id).map(|(_, r)| *r).unwrap();
                let buttons = ["button:auto", "button:bw", "button:hdr", "button:reset"].map(get);
                for (i, a) in buttons.iter().enumerate() {
                    assert!(a.right() <= width + 0.5, "{locale:?} {width}: button {i} past the edge: {a:?}");
                    for b in &buttons[i + 1..] {
                        assert!(!a.intersects(b.shrink(0.5)), "{locale:?} {width}: {a:?} overlaps {b:?}");
                    }
                }
                let [_, _, hdr, reset] = buttons;
                assert!((reset.right() - width).abs() < 0.5, "{locale:?} {width}: Reset stays right-aligned: {reset:?}");
                if reset.top() > hdr.top() {
                    wrapped.push((locale, width));
                }
            }
        }
        crate::i18n::set_language(Locale::En);
        assert!(wrapped.contains(&(Locale::De, 222.0)), "German wraps in the default panel: {wrapped:?}");
        // English keeps its single row from the default width up
        assert!(!wrapped.iter().any(|&(l, w)| l == Locale::En && w >= 222.0), "{wrapped:?}");
    }
}

#[cfg(test)]
#[path = "quick_develop_flow_tests.rs"]
mod quick_develop_flow_tests;

#[cfg(test)]
#[path = "hdr_visualize_flow_tests.rs"]
mod hdr_visualize_flow_tests;

#[cfg(test)]
#[path = "section_solo_flow_tests.rs"]
mod section_solo_flow_tests;
