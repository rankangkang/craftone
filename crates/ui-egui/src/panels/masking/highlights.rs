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
            let review = Review { sample: Arc::new(sample), target, lo, feather, texture, coverage };
            ctx.data_mut(|d| d.insert_temp(egui::Id::unique(LABEL), review));
        },
    );
    if let Err(e) = result {
        app.toast_error(ui.ctx(), e);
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
    ui.label(tr(LABEL));
    let lower = ui.add(egui::Slider::new(&mut r.lo, 0.0..=1.0).fixed_decimals(3).text(tr("Lower limit")));
    let soft = ui.add(egui::Slider::new(&mut r.feather, 0.0..=1.0).fixed_decimals(3).text(tr("Feather")));
    if lower.changed() || soft.changed() {
        (r.coverage, r.texture) = image(ui.ctx(), &r.sample, r.lo, r.feather);
    }
    let size = r.texture.size_vec2();
    let size = size * (ui.available_width() / size.x).min(128. / size.y);
    ui.add(egui::Image::new((r.texture.id(), size)).alt_text(tr("Highlight coverage in this crop")));
    let text = crate::i18n::tr_format!("Estimated coverage {percent}%", percent = format!("{:.1}", r.coverage * 100.));
    let status = ui.label(text);
    ui.ctx().accesskit_node_builder(status.id, |n| n.set_live(egui::accesskit::Live::Polite));
    let (apply, close) = ui
        .horizontal_wrapped(|ui| {
            let apply = ui.add_enabled(r.coverage > 0., egui::Button::new(tr("Apply")));
            let cancel = ui.button(tr("Cancel"));
            register(ui, "button:applyHighlights", apply.rect);
            register(ui, "button:cancelHighlights", cancel.rect);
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
    if apply || close || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        ui.ctx().data_mut(|d| d.remove::<Review>(id));
    } else if lower.changed() || soft.changed() {
        ui.ctx().data_mut(|d| d.insert_temp(id, r));
    }
}
