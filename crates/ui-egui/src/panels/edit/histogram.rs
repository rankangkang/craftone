use std::sync::Arc;

#[cfg(test)]
use super::Rect;
use super::hdr_flow::{LayoutFlow, hdr_histogram_key, sdr_histogram_key};
#[cfg(test)]
use super::sliders::reset_tip;
use super::{Histogram, LightcraftApp, PhotoId, RichText, RightPanel, Slot, Tokens, divider, json, vec2};
use lightcraft_workspace_api::{
    PhotoRef,
    histogram::{Action, HdrBins, Histogram as ApiHistogram},
    scopes::ScopeKind,
};
use lightcraft_workspace_runtime::histogram as histogram_runtime;
#[cfg(test)]
use lightcraft_workspace_ui::histogram::clip_button_colors;
use lightcraft_workspace_ui::{histogram as histogram_view, labels::Labels};

// ------------------------------------------------------------------------------ histogram

/// The current photo's output histogram (separate from the Tone Curve's input).
pub(super) fn preview_histogram(app: &LightcraftApp, id: PhotoId) -> Option<lightcraft_raster::Histogram> {
    app.renderer
        .textures
        .get(&Slot::Main)
        .filter(|t| t.photo == id)
        .and_then(|t| t.histogram.clone())
        .or_else(|| app.renderer.textures.get(&Slot::Thumb(id)).and_then(|t| t.histogram.clone()))
}

/// An HDR edit's histogram stays an HDR histogram: some renders carry only their 8-bit image's
/// (a drag's drafts, a cached thumbnail or stand-in), and showing those would swap the panel to
/// the SDR layout and back while a slider moves. Every render with HDR bins replaces the one kept for the photo, so
/// the histogram still follows the edit live. An SDR edit likewise never shows an HDR histogram
/// (one rendered before HDR was turned off, or a stale thumbnail's): it keeps its last SDR one.
fn steady_hdr_histogram(ctx: &egui::Context, id: PhotoId, hdr_edit: bool, hist: Option<Histogram>) -> Option<Histogram> {
    let (hdr_key, sdr_key) = (hdr_histogram_key(id), sdr_histogram_key(id));
    match hist {
        Some(h) if h.hdr.is_some() => {
            ctx.data_mut(|d| d.insert_temp(hdr_key, h.clone()));
            if hdr_edit { Some(h) } else { ctx.data(|d| d.get_temp::<Histogram>(sdr_key)) }
        }
        Some(h) => {
            ctx.data_mut(|d| d.insert_temp(sdr_key, h.clone()));
            if hdr_edit { ctx.data(|d| d.get_temp::<Histogram>(hdr_key)).or(Some(h)) } else { Some(h) }
        }
        None if hdr_edit => ctx.data(|d| d.get_temp::<Histogram>(hdr_key)),
        None => None,
    }
}

/// The histogram of the last drag's small HDR render, while an HDR edit of `id` is being dragged. It stays in
/// `Renderer` after the drag, so an edit with HDR switched off must not read it: its drags would show the old HDR
/// histogram (`dragging`: a drag of an HDR edit is on).
fn live_hdr_histogram(live: Option<&(PhotoId, u64, Histogram)>, id: PhotoId, dragging: bool) -> Option<Histogram> {
    live.filter(|l| dragging && l.0 == id).map(|l| l.2.clone())
}

fn histogram_height(app: &LightcraftApp, ui: &egui::Ui) -> f32 {
    lightcraft_workspace_ui::develop::histogram_height(
        app.ui.presentation().workspace_controls,
        app.ui.right.is_edit_tool() && app.ui.right != RightPanel::Edit,
        ui,
    )
}

fn api_histogram(source: &Histogram) -> ApiHistogram {
    let bins = |values: &[u32]| std::array::from_fn(|i| values.get(i).copied().unwrap_or(0));
    ApiHistogram {
        r: bins(&source.r),
        g: bins(&source.g),
        b: bins(&source.b),
        luma: bins(&source.luma),
        total: source.total,
        hdr: source.hdr.map(|b| HdrBins { from: b.from, stops: b.stops }),
        hdr_union: source.hdr_union,
    }
}

fn words(ctx: &egui::Context) -> Arc<Labels> {
    type Cached = (crate::i18n::Locale, Arc<Labels>);
    let language = crate::i18n::language();
    let id = egui::Id::unique("workspace-histogram-words");
    if let Some((_, text)) = ctx.data(|data| data.get_temp::<Cached>(id)).filter(|(old, _)| *old == language) {
        return text;
    }
    let text = Arc::new(Labels::new(histogram_view::KEYS.iter().map(|key| (*key, crate::i18n::tr(key).to_owned()))));
    ctx.data_mut(|data| data.insert_temp(id, (language, text.clone())));
    text
}

fn toggle_scope(app: &mut LightcraftApp, ui: &egui::Ui, id: PhotoId, kind: ScopeKind) {
    let photo = PhotoRef { library: app.runtime().library_generation(), id: id.0 };
    let stack = crate::panels::scopes::api_stack(&app.ui.scopes);
    let Ok(((command, params), _)) = histogram_runtime::scope_menu(app.runtime().session(), photo, &stack, kind) else { return };
    if app.run(command, params).is_err() {
        return;
    }
    let scope = crate::panels::scopes::scope_of(kind);
    let Some(row) = crate::panels::scopes::SCOPES.iter().find(|row| row.scope == scope) else { return };
    let now = crate::panels::scopes::shown(&app.ui, scope);
    app.toast(ui.ctx(), crate::i18n::tr(if now { row.shown_message } else { row.hidden_message }));
}

/// The histogram, its clipping buttons and the EXIF strip, drawn above the Edit panel's scrolling sliders
/// ([`crate::panels::right::show`]).
pub(crate) fn histogram(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let hdr_edit = app.runtime().session().develop_of(id).is_some_and(|d| d.hdr.enabled);
    // a drag of an HDR edit: its drafts have no HDR histogram, so a small render beside them
    // gives one (at its own pace: the drafts don't wait for it)
    let interacting = app.runtime().session().interaction.is_some();
    if interacting && hdr_edit {
        let edge = lightcraft_pipeline::HDR_HISTOGRAM_DRAG_EDGE;
        let apply_crop = app.ui.right != RightPanel::Crop;
        if let Some(job) = app.runtime_mut().session_mut().render_job(id, edge, edge, false, apply_crop)
            && app.renderer.live_hdr_histogram.as_ref().is_none_or(|l| l.1 != job.key)
        {
            app.renderer.request(Slot::HdrHistogram, job, 95);
        }
    }
    let live = live_hdr_histogram(app.renderer.live_hdr_histogram.as_ref(), id, interacting && hdr_edit);
    // else the loupe render of this photo, else its thumbnail (grid view before the loupe has
    // rendered it)
    let hist = live.or_else(|| preview_histogram(app, id));
    let hist = steady_hdr_histogram(ui.ctx(), id, hdr_edit, hist);
    // the SDR ⇄ HDR layout change flows instead of cutting
    let flow = LayoutFlow::of(ui.ctx(), id, hist.as_ref());

    let current = hist.as_ref().map(api_histogram);
    let sdr = flow.sdr().map(api_histogram);
    let hdr = flow.hdr().map(api_histogram);
    let leaving = flow.leaving().map(api_histogram);
    let hdr_bins = flow.hdr().and_then(|h| h.hdr).map(|b| HdrBins { from: b.from, stops: b.stops });
    let legend_bins = flow.hdr_bins();
    let headroom = legend_bins.map(|b| app.runtime().session().develop_of(id).map_or(b.stops, |d| d.hdr.max_ev as f32));

    let photo = PhotoRef { library: app.runtime().library_generation(), id: id.0 };
    let zones = histogram_runtime::zones(app.runtime().session(), photo).ok();
    let exif = histogram_runtime::camera_summary(app.runtime().session(), photo).ok();
    let clipping = crate::panels::histogram::api_clipping(&app.ui);
    let clipped = hist.as_ref().map(|h| {
        let (low, high) = h.clipping();
        (low > 0.003, high > 0.003)
    });
    let scopes = std::array::from_fn(|i| crate::panels::scopes::shown(&app.ui, crate::panels::scopes::SCOPES[i].scope));
    let model = histogram_view::Model {
        photo,
        workspace: app.ui.presentation().workspace_controls,
        height: histogram_height(app, ui),
        curve: histogram_view::Curve {
            current: current.as_ref(),
            sdr: sdr.as_ref(),
            hdr: hdr.as_ref(),
            leaving: leaving.as_ref(),
            morph: flow.morph,
            from: hdr_bins.map_or(255.0, |b| b.from as f32),
            hdr_bins: legend_bins,
            headroom,
            visualize_hdr: app.ui.hdr_visualize,
        },
        zones: zones.as_ref().map_or(&[], |zones| zones.as_slice()),
        clipping,
        clipped,
        exif: exif.as_ref(),
        scopes,
    };
    let text = words(ui.ctx());
    let output = histogram_view::show(ui, &model, &mut app.caches.histogram, text.as_ref());
    for action in output.actions {
        match action {
            Action::Zone(action) => crate::panels::histogram::apply_zone_action(app, &action),
            Action::Clipping(side) => {
                let _ = app.run("view.clipping", histogram_runtime::clipping_params(side));
            }
            Action::ToggleScope(kind) => toggle_scope(app, ui, id, kind),
        }
    }
}

// ------------------------------------------------------------------------------ soft proofing

/// The Soft Proofing strip under the histogram: proof profile, gamut warnings, Create Proof Copy.
pub(super) fn soft_proofing(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    use craft::ui::buttons::Button;
    use craft::ui::contract::{Props as _, Show as _, ShowContainer as _, Trigger};
    use craft::ui::controls::disclosure::DisclosureGlyph;
    use craft::ui::menu::{Menu, MenuItem};
    use lightcraft_engine::pipeline::OutputSpace;
    let t = Tokens::get(ui.ctx());
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    egui::Frame::NONE.inner_margin(crate::widgets::panel_margin(gap.section, gap.section)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(crate::i18n::tr("Soft Proofing")).color(t.text).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                use craft::ui::choice::Swatch;
                let mut dest = app.ui.proof.dest_warning;
                let mut disp = app.ui.proof.display_warning;
                let real = !proof_measuring(ui);
                for (name, label, rgb, on) in [
                    ("button:proofDestWarning", "Show destination gamut warning", [255u8, 40, 40], &mut dest),
                    ("button:proofDisplayWarning", "Show display gamut warning", [40, 90, 255], &mut disp),
                ] {
                    let (id, rect) = ui.allocate_space(vec2(18.0, 18.0));
                    // The warning's own colour, as encoded sRGB, is the face: the swatch stays pressed while the warning is on.
                    let color = craft::theme::Srgba::rgb(f32::from(rgb[0]) / 255.0, f32::from(rgb[1]) / 255.0, f32::from(rgb[2]) / 255.0);
                    let out = Swatch::new(crate::i18n::tr(label).to_owned(), color)
                        .id(id)
                        .selected(*on)
                        .tooltip(crate::i18n::tr(label).to_owned())
                        .show_at(ui, rect);
                    if real {
                        crate::widgets::register_response(name, rect, &out.response);
                        if out.clicked {
                            *on = !*on;
                        }
                    }
                }
                if dest != app.ui.proof.dest_warning || disp != app.ui.proof.display_warning {
                    let _ = app.run("view.softProof", json!({"destWarning": dest, "displayWarning": disp}));
                }
            });
        });
        ui.add_space(gap.row);
        ui.horizontal(|ui| {
            ui.label(RichText::new(crate::i18n::tr("Profile:")).color(t.text_label));
            let cur = app.ui.proof.space;
            let device = app.ui.proof_profile.as_ref().map(|(_, n)| n.clone());
            let shown = device.clone().unwrap_or_else(|| cur.label().to_string());
            let mut pick = false;
            let (_, face_rect) = ui.allocate_space(vec2(170.0, 24.0));
            let face = Button::new(crate::i18n::tr("Profile"))
                .painted(shown)
                .trailing_icon(DisclosureGlyph::dropdown())
                .id_salt("proof-space")
                .show_at(ui, face_rect);
            let real = !proof_measuring(ui);
            if real {
                crate::widgets::register_response("dropdown:proofProfile", face_rect, &face.response);
            }
            Menu::new(crate::i18n::tr("Profile").to_owned()).id_salt("proof-space-menu").values().opened_by(&face.response, Trigger::Click).show(
                ui,
                |ui, _| {
                    let real = !proof_measuring(ui);
                    for s in OutputSpace::ALL {
                        let row = MenuItem::new(s.label().to_owned())
                            .id_salt(("proof-space-item", s.label()))
                            .entry_checked(device.is_none() && cur == s)
                            .show(ui);
                        if real && row.ran {
                            let _ = app.run("view.softProof", json!({"space": s}));
                        }
                    }
                    if let Some(n) = &device {
                        let _ = MenuItem::new(n.clone()).id_salt("proof-space-device").entry_checked(true).show(ui);
                    }
                    if app.services.pick_display_profile.is_some() {
                        let row = MenuItem::new(crate::i18n::tr("Other…").to_owned()).id_salt("proof-space-other").show(ui);
                        if real && row.ran {
                            pick = true;
                        }
                    }
                },
            );
            if pick
                && let Some(path) = app.services.pick_display_profile.as_mut().and_then(|pick| pick().into_iter().next())
                && let Err(e) = app.run("view.softProof", json!({"profile": path}))
            {
                app.toast(ui.ctx(), e);
            }
        });
        if app.ui.proof_profile.is_some() {
            ui.add_space(gap.row);
            let mut intent = app.ui.proof_intent;
            let mut paper = app.ui.proof_paper_ink;
            proof_options(ui, &mut intent, &mut paper);
            if intent != app.ui.proof_intent {
                let _ = app.run("view.softProof", json!({"intent": intent.name()}));
            }
            if paper != app.ui.proof_paper_ink {
                let _ = app.run("view.softProof", json!({"paperInk": paper}));
            }
        }
        ui.add_space(gap.row);
        if proof_button(ui, "button:createProofCopy", "Create Proof Copy", false) {
            let target = app.ui.proof_profile.as_ref().map_or_else(|| app.ui.proof.space.label().to_string(), |(_, n)| n.clone());
            let name = crate::i18n::tr_format!("Proof Copy ({})", target);
            if app.run("photo.virtualCopy", json!({"ids": [id.0], "name": name})).is_ok() {
                app.toast(ui.ctx(), crate::i18n::tr("Proof copy created"));
            }
        }
    });
    divider(ui);
}

// These controls publish their real SDK response, never a second hover-only hit owner.
fn proof_measuring(ui: &egui::Ui) -> bool {
    ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx())
}

fn proof_register(ui: &egui::Ui, id: &str, response: &egui::Response) {
    if !proof_measuring(ui) {
        crate::widgets::register_response(id, response.rect, response);
    }
}

fn proof_button(ui: &mut egui::Ui, id: &str, label: &str, selected: bool) -> bool {
    use craft::ui::buttons::Button;
    use craft::ui::contract::{Props as _, Show as _};
    let shown = Button::new(crate::i18n::tr(label).to_owned()).id_salt(id).selected(selected).show(ui);
    proof_register(ui, id, &shown.response);
    !proof_measuring(ui) && shown.clicked()
}

/// Edit local proposals only; the caller retains the device-profile gate and command dispatch.
fn proof_options(ui: &mut egui::Ui, intent: &mut lightcraft_engine::proof::ProofIntent, paper: &mut bool) {
    use craft::ui::choice::Checkbox;
    use craft::ui::contract::{Bind, Props as _, Show as _};
    use lightcraft_engine::proof::ProofIntent;
    let mut proposed = *intent;
    ui.horizontal(|ui| {
        ui.label(RichText::new(crate::i18n::tr("Intent:")).color(Tokens::get(ui.ctx()).text_label));
        for (i, label) in [(ProofIntent::Perceptual, "Perceptual"), (ProofIntent::Relative, "Relative")] {
            if proof_button(ui, &format!("button:proofIntent-{}", i.name()), label, *intent == i) {
                proposed = i;
            }
        }
    });
    ui.add_space(craft::ui::runtime::env::Env::of(ui).tokens.space.gap.row);
    let mut value = *paper;
    let shown = Checkbox::new(Bind::bound(&mut value)).id_salt("proofPaperInk").label(crate::i18n::tr("Simulate Paper & Ink").to_owned()).show(ui);
    proof_register(ui, "button:proofPaperInk", &shown.response);
    // Native egui sizing and SDK speculative measurement must not commit a draft.
    if !proof_measuring(ui) {
        *intent = proposed;
        *paper = value;
    }
}

#[cfg(test)]
#[path = "soft_proof_wave155_tests.rs"]
mod soft_proof_wave155_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// The two clipping chevrons were a fixed dark-grey tile (`from_gray(60)`) with a dimmed mark: on
    /// a light theme they were near-black tiles on a light panel, and the mark barely read.
    #[test]
    fn the_clipping_chevron_stands_3_to_1_against_its_tile_in_every_theme() {
        use crate::theme::ThemeKind;
        for kind in ThemeKind::ALL {
            let t = Tokens::for_kind(kind);
            for (active, hovered, clipped) in
                [(false, false, false), (false, false, true), (false, true, false), (true, false, false), (true, true, true)]
            {
                let (tile, mark) = clip_button_colors(&t, active, hovered, clipped);
                let c = crate::widgets::button::contrast(mark, tile);
                assert!(c >= 3.0, "{kind:?} active={active} hovered={hovered} clipped={clipped}: chevron {c:.2}:1 on its tile");
            }
            // the idle tile is the theme's own raised fill, not a fixed gray, and a quiet one next to the plot's backdrop
            let (idle, _) = clip_button_colors(&t, false, false, false);
            assert_ne!(idle, t.field, "{kind:?}: the tile vanishes into the histogram's backdrop");
            assert!(crate::widgets::button::contrast(idle, t.field) < 3.0, "{kind:?}: the tile is a heavy block, not a quiet raised fill");
        }
    }

    #[test]
    fn an_hdr_edit_keeps_its_hdr_histogram_through_8_bit_renders() {
        let ctx = egui::Context::default();
        let id = PhotoId(7);
        let sdr = Histogram::of_hdr(&[], 5.0);
        let sdr = Histogram { hdr: None, ..sdr };
        let hdr = |v: f32| Histogram::of_hdr(&[[v, v, v]], 5.0);
        // nothing kept yet: what arrives
        assert_eq!(steady_hdr_histogram(&ctx, id, true, Some(sdr.clone())), Some(sdr.clone()));
        assert_eq!(steady_hdr_histogram(&ctx, id, true, Some(hdr(2.0))), Some(hdr(2.0)));
        // a cached thumbnail's 8-bit histogram (or none) doesn't swap the panel to SDR
        assert_eq!(steady_hdr_histogram(&ctx, id, true, Some(sdr.clone())), Some(hdr(2.0)));
        assert_eq!(steady_hdr_histogram(&ctx, id, true, None), Some(hdr(2.0)));
        // the next HDR render replaces it: the histogram follows the slider
        assert_eq!(steady_hdr_histogram(&ctx, id, true, Some(hdr(4.0))), Some(hdr(4.0)));
        assert_eq!(steady_hdr_histogram(&ctx, id, true, Some(sdr.clone())), Some(hdr(4.0)));
        // HDR turned off: the SDR histogram at once; other photos keep their own
        assert_eq!(steady_hdr_histogram(&ctx, id, false, Some(sdr.clone())), Some(sdr.clone()));
        // an SDR edit never shows an HDR histogram (a stale thumbnail's): its last SDR one instead,
        // or none yet
        assert_eq!(steady_hdr_histogram(&ctx, id, false, Some(hdr(4.0))), Some(sdr.clone()));
        assert_eq!(steady_hdr_histogram(&ctx, PhotoId(9), false, Some(hdr(4.0))), None);
        assert_eq!(steady_hdr_histogram(&ctx, PhotoId(8), true, Some(sdr.clone())), Some(sdr));
    }

    /// Issue #2819: the last HDR drag's histogram is kept in `Renderer`; with HDR switched off, a drag must not read it.
    #[test]
    fn a_drag_with_hdr_off_does_not_read_the_last_hdr_drags_histogram() {
        let id = PhotoId(7);
        let kept = (id, 3, Histogram::of_hdr(&[[2.0, 2.0, 2.0]], 5.0));
        assert!(kept.2.hdr.is_some());
        // a drag of an HDR edit: the small HDR render's histogram
        assert_eq!(live_hdr_histogram(Some(&kept), id, true), Some(kept.2.clone()));
        // HDR switched off, a drag of the SDR edit: the panel's own (SDR) histogram
        assert_eq!(live_hdr_histogram(Some(&kept), id, false), None);
        // another photo, or nothing rendered yet
        assert_eq!(live_hdr_histogram(Some(&kept), PhotoId(8), true), None);
        assert_eq!(live_hdr_histogram(None, id, true), None);
    }

    /// Issue #1751: Windows and Linux read Ctrl where macOS reads Cmd, and a rebound shortcut shows.
    #[test]
    fn reset_tooltip_names_the_shortcut_of_this_platform() {
        let keymap = crate::shortcuts::Keymap::new();
        assert_eq!(reset_tip(&keymap, false), "Reset all edits (Ctrl+Shift+R)");
        assert_eq!(reset_tip(&keymap, true), "Reset all edits (⇧⌘R)");
        let rebound: crate::shortcuts::Keymap = [("develop.reset".to_string(), "Cmd+Alt+R".to_string())].into();
        assert_eq!(reset_tip(&rebound, false), "Reset all edits (Ctrl+Alt+R)");
        let unbound: crate::shortcuts::Keymap = [("develop.reset".to_string(), String::new())].into();
        assert_eq!(reset_tip(&unbound, false), "Reset all edits");
    }
}
