//! Assisted culling parameters and pure gap helpers.

use lightcraft_workspace_api::dialogs::cull as api;
use serde_json::{Value, json};

pub fn cull_params(reject_below: f32, pick_best: bool, burst_gap: f32, similarity: f32) -> Value {
    let mut params = json!({"pickBest": pick_best, "burstGap": burst_gap, "similarity": similarity});
    if reject_below > 0.0 {
        params["rejectBelow"] = json!(reject_below);
    }
    params
}

pub fn analyze_params(settings: &api::CullSettings) -> Value {
    let mut params = cull_params(settings.reject_below, settings.pick_best, settings.burst_gap, settings.similarity);
    params["stackGroups"] = json!(settings.stack_groups);
    params["resetBursts"] = json!(settings.reset_bursts);
    params
}

pub fn parse_gap(text: &str, day_label: &str) -> Option<f64> {
    api::parse_gap(text, day_label)
}

pub fn fmt_gap(value: f64, day_label: &str) -> String {
    api::fmt_gap(value, day_label)
}
