//! Keep the crop estimate outside the recipe until the user confirms it.
use crate::{LightcraftApp, i18n::tr, widgets::register};
use lightcraft_engine::cmd::{HighlightJob, HighlightPreview};
use serde_json::json;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

const LABEL: &str = "Preview Highlights";

#[derive(Clone)]
struct Review {
    sample: Arc<HighlightPreview>,
    target: Option<(u32, String)>,
    lo: f64,
    feather: f64,
    texture: egui::TextureHandle,
    coverage: f64,
    first_frame: bool,
}

fn image(ctx: &egui::Context, sample: &HighlightPreview, lo: f64, feather: f64) -> (f64, egui::TextureHandle) {
    let (coverage, grid) = sample.analysis.preview(lo, feather);
    let texture =
        ctx.load_texture("highlight-coverage", egui::ColorImage::from_gray([grid.width, grid.height], &grid.data), egui::TextureOptions::LINEAR);
    (coverage, texture)
}

pub(super) fn start(app: &mut LightcraftApp, ui: &egui::Ui, op: &str) {
    if app.tasks.is_running(LABEL) {
        return;
    }
    let target = if op == "new" {
        None
    } else {
        let Some(mid) = app.session.active_mask else { return };
        Some((mid, op.to_owned()))
    };
    let job = match HighlightJob::prepare(&mut app.session) {
        Ok(job) => job,
        Err(e) => return app.toast_error(ui.ctx(), e),
    };
    let cancel = Arc::new(AtomicBool::new(false));
    ui.ctx().data_mut(|d| d.remove::<Review>(egui::Id::unique(LABEL)));
    let result = crate::tasks::spawn_tracked(
        app,
        LABEL,
        "highlights",
        cancel.clone(),
        move |_| job.read(),
        move |app, ctx, result| {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            let sample = match result {
                Ok(v) => v,
                Err(e) => return app.toast_error(ctx, e),
            };
            if !sample.current(&app.session) || target.as_ref().is_some_and(|(mid, _)| Some(*mid) != app.session.active_mask) {
                return app.toast(ctx, tr("Selection changed. Preview highlights again.").to_owned());
            }
            let (lo, feather) = (sample.analysis.lo, sample.analysis.feather);
            let (coverage, texture) = image(ctx, &sample, lo, feather);
            let review = Review { sample: Arc::new(sample), target, lo, feather, texture, coverage, first_frame: true };
            ctx.data_mut(|d| d.insert_temp(egui::Id::unique(LABEL), review));
        },
    );
    if let Err(e) = result {
        app.toast_error(ui.ctx(), e);
    }
}

pub(crate) fn reviewing_highlights(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<Review>(egui::Id::unique(LABEL)).is_some())
}

fn adjustment(ui: &mut egui::Ui, id: &'static str, label: &'static str, value: &mut f64, initial: f64) -> bool {
    if !crate::workspace::in_workspace(ui.ctx()) {
        return ui.add(egui::Slider::new(value, 0.0..=1.0).fixed_decimals(3).text(tr(label))).changed();
    }
    let mut spec = super::spec(id, label, 0., 1., 0.001, 3, super::Track::Plain);
    spec.default = initial;
    if let Some(v) = crate::widgets::slider(ui, &spec, *value, true, None).value {
        *value = v;
        true
    } else {
        false
    }
}

pub(super) fn show(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let id = egui::Id::unique(LABEL);
    let Some(mut r) = ui.ctx().data(|d| d.get_temp::<Review>(id)) else { return };
    if !r.sample.current(&app.session) || r.target.as_ref().is_some_and(|(mid, _)| Some(*mid) != app.session.active_mask) {
        ui.ctx().data_mut(|d| d.remove::<Review>(id));
        app.toast(ui.ctx(), tr("Selection changed. Preview highlights again.").to_owned());
        return;
    }
    let t = crate::theme::Tokens::get(ui.ctx());
    let heading = ui.label(egui::RichText::new(tr(LABEL)).font(t.semibold(13.)).color(t.text));
    if r.first_frame && app.ui.workflow.is_some() {
        heading.scroll_to_me(Some(egui::Align::TOP));
    }
    let lower = adjustment(ui, "highlightLimit", "Lower limit", &mut r.lo, r.sample.analysis.lo);
    let soft = adjustment(ui, "highlightFeather", "Feather", &mut r.feather, r.sample.analysis.feather);
    if lower || soft {
        (r.coverage, r.texture) = image(ui.ctx(), &r.sample, r.lo, r.feather);
    }
    let size = r.texture.size_vec2();
    let size = size * (ui.available_width() / size.x).min(128. / size.y);
    let image = ui.add(egui::Image::new((r.texture.id(), size)).alt_text(tr("Highlight coverage in this crop")));
    register(ui, "mask:highlightCoverage", image.rect);
    let text = crate::i18n::tr_format!("Estimated coverage {percent}%", percent = format!("{:.1}", r.coverage * 100.));
    let status = ui.label(text);
    ui.ctx().accesskit_node_builder(status.id, |n| n.set_live(egui::accesskit::Live::Polite));
    ui.add_space(6.);
    let (apply, close) = ui
        .horizontal_wrapped(|ui| {
            let apply = crate::button::Button::new("Apply").primary().enabled(r.coverage > 0.).widget("button:applyHighlights").show(ui);
            let cancel = crate::button::Button::new("Cancel").widget("button:cancelHighlights").show(ui);
            if r.first_frame && app.ui.workflow.is_some() {
                cancel.request_focus();
            }
            (apply.clicked(), cancel.clicked())
        })
        .inner;
    if apply {
        let mut p = json!({"kind":"luminanceRange","lo":r.lo,"hi":1.,"loFeather":r.feather,"hiFeather":0.});
        let cmd = if let Some((mid, op)) = &r.target {
            p["id"] = json!(mid);
            p["op"] = json!(op);
            "mask.addComponent"
        } else {
            "mask.add"
        };
        if let Err(e) = app.run(cmd, p) {
            return app.toast_error(ui.ctx(), e);
        }
    }
    let escape = !crate::widgets::escape_taken(ui.ctx())
        && !egui::Popup::is_any_open(ui.ctx())
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if apply || close || escape {
        if app.ui.workflow.is_some() {
            let key = ui.make_persistent_id("return-to-mask-picker");
            ui.data_mut(|d| d.insert_temp(key, true));
        }
        ui.ctx().data_mut(|d| d.remove::<Review>(id));
        ui.ctx().request_repaint();
    } else if r.first_frame || lower || soft {
        r.first_frame = false;
        ui.ctx().data_mut(|d| d.insert_temp(id, r));
    }
}
