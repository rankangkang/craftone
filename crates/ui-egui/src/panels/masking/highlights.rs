//! Host preview jobs, textures and dispatch for the highlight recovery review.
use std::sync::Arc;

use lightcraft_engine::cmd::{HighlightJob, HighlightPreview};
use lightcraft_workspace_api::masking::{CreateAction, HighlightReview, HighlightTarget, MaskOp};
use lightcraft_workspace_runtime::masking as runtime;
use lightcraft_workspace_ui::{
    labels::Labels,
    masking::{self as masking_view, HighlightView},
};

use crate::{LightcraftApp, i18n::tr};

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

fn review_id() -> egui::Id {
    egui::Id::unique(LABEL)
}

fn image(ctx: &egui::Context, sample: &HighlightPreview, lo: f64, feather: f64) -> (f64, egui::TextureHandle) {
    let (coverage, grid) = sample.analysis.preview(lo, feather);
    let texture =
        ctx.load_texture("highlight-coverage", egui::ColorImage::from_gray([grid.width, grid.height], &grid.data), egui::TextureOptions::LINEAR);
    (coverage, texture)
}

pub(super) fn start(app: &mut LightcraftApp, ctx: &egui::Context, op: &str) {
    if app.tasks.is_running(LABEL) {
        return;
    }
    let target = if op == "new" {
        None
    } else {
        let Some(mid) = app.runtime().session().active_mask else { return };
        Some((mid, op.to_owned()))
    };
    let job = match HighlightJob::prepare(app.runtime_mut().session_mut()) {
        Ok(job) => job,
        Err(e) => return app.toast_error(ctx, e),
    };
    clear(ctx);
    if let Err(e) = crate::tasks::submit(app, LABEL, crate::tasks::Work::Highlights(Box::new(job), target), Default::default()) {
        app.toast_error(ctx, e);
    }
}

pub(crate) fn sampled(app: &mut LightcraftApp, ctx: &egui::Context, result: Result<HighlightPreview, String>, target: Option<(u32, String)>) {
    let sample = match result {
        Ok(v) => v,
        Err(e) => return app.toast_error(ctx, e),
    };
    if !sample.current(app.runtime().session()) || target.as_ref().is_some_and(|(mid, _)| Some(*mid) != app.runtime().session().active_mask) {
        return app.toast(ctx, tr("Selection changed. Preview highlights again.").to_owned());
    }
    let (lo, feather) = (sample.analysis.lo, sample.analysis.feather);
    let (coverage, texture) = image(ctx, &sample, lo, feather);
    let review = Review { sample: Arc::new(sample), target, lo, feather, texture, coverage, first_frame: true };
    ctx.data_mut(|data| data.insert_temp(review_id(), review));
}

pub(crate) fn reviewing_highlights(ctx: &egui::Context) -> bool {
    ctx.data(|data| data.get_temp::<Review>(review_id()).is_some())
}

pub(super) fn clear(ctx: &egui::Context) {
    ctx.data_mut(|data| data.remove::<Review>(review_id()));
}

/// Host-resolved inputs for the independent highlight review view.
pub(super) struct ViewData {
    pub model: HighlightReview,
    pub lo: f64,
    pub feather: f64,
    pub coverage: f64,
    pub texture: (egui::TextureId, egui::Vec2),
    pub first_frame: bool,
}

pub(super) fn data(app: &mut LightcraftApp, ui: &egui::Ui) -> Option<ViewData> {
    let review = ui.ctx().data(|data| data.get_temp::<Review>(review_id()))?;
    let Some(active) = app.runtime().active_photo_id() else {
        clear(ui.ctx());
        return None;
    };
    let photo = lightcraft_workspace_runtime::photos::key(app.runtime().session(), active);
    let target = review.target.as_ref().map(|(mask, op)| HighlightTarget { mask: *mask, op: MaskOp::parse(op).unwrap_or(MaskOp::Add) });
    if !review.sample.current(app.runtime().session())
        || !runtime::highlight_target_current(app.runtime().session(), photo, target)
        || review.target.as_ref().is_some_and(|(mid, _)| Some(*mid) != app.runtime().session().active_mask)
    {
        clear(ui.ctx());
        app.toast(ui.ctx(), tr("Selection changed. Preview highlights again.").to_owned());
        return None;
    }
    let model = HighlightReview {
        token: 0,
        photo,
        target,
        initial_lo: review.sample.analysis.lo,
        initial_feather: review.sample.analysis.feather,
        workspace: app.ui.presentation().workspace_controls,
        workflow_open: app.ui.workflow.is_some(),
    };
    Some(ViewData {
        model,
        lo: review.lo,
        feather: review.feather,
        coverage: review.coverage,
        texture: (review.texture.id(), review.texture.size_vec2()),
        first_frame: review.first_frame,
    })
}

/// Persist the view's slider values, regenerate the coverage texture and age the first-frame flag.
pub(super) fn finish_view(ctx: &egui::Context, values: Option<(f64, f64)>) {
    let Some(mut review) = ctx.data(|data| data.get_temp::<Review>(review_id())) else { return };
    if let Some((lo, feather)) = values {
        review.lo = lo;
        review.feather = feather;
        let (coverage, texture) = image(ctx, &review.sample, lo, feather);
        review.coverage = coverage;
        review.texture = texture;
    }
    review.first_frame = false;
    ctx.data_mut(|data| data.insert_temp(review_id(), review));
}

pub(super) fn view<'a>(data: &'a ViewData) -> HighlightView<'a> {
    HighlightView {
        model: &data.model,
        lo: data.lo,
        feather: data.feather,
        coverage: data.coverage,
        texture: data.texture,
        first_frame: data.first_frame,
    }
}

/// Draw the Classic creation-status highlight review and return its typed actions.
pub(super) fn show(app: &mut LightcraftApp, ui: &mut egui::Ui, text: &Labels) -> Vec<CreateAction> {
    let Some(data) = self::data(app, ui) else { return Vec::new() };
    let shown = masking_view::highlight_review(ui, view(&data), text);
    finish_view(ui.ctx(), shown.values);
    shown.actions
}
