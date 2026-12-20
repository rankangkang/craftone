//! Rename preview conversion, person-plan rules, keyword counts, and command payloads.

use lightcraft_engine::catalog::{Catalog, keywords::is_under};
use lightcraft_engine::rename::RenamePlan;
use lightcraft_workspace_api::dialogs::rename as api;
use serde_json::{Value, json};

pub fn preview_rows(plans: &[RenamePlan]) -> Vec<api::RenamePreviewRow> {
    plans.iter().map(|plan| api::RenamePreviewRow { id: plan.id, from: plan.from.clone(), to: plan.to.clone() }).collect()
}

pub fn person_plan(cat: &Catalog, from: &str, to: &str) -> api::PersonRenamePlan {
    let to_trim = to.trim();
    if to_trim.is_empty() {
        return api::PersonRenamePlan { faces: 0, needs_merge: false, block: Some(api::BLOCK_EMPTY) };
    }
    if to_trim.chars().count() > 200 || to_trim.chars().any(char::is_control) {
        return api::PersonRenamePlan { faces: 0, needs_merge: false, block: Some(api::BLOCK_INVALID) };
    }
    let from_key = from.trim().to_lowercase();
    let to_key = to_trim.to_lowercase();
    let mut matched = 0usize;
    let mut faces = 0usize;
    let mut needs_merge = false;
    if !from_key.is_empty() {
        for photo in cat.photos().filter(|p| p.in_library()) {
            for region in &photo.meta.regions {
                let is_face = matches!(serde_json::to_value(&region.kind), Ok(Value::String(ref kind)) if kind == "Face");
                if !is_face {
                    continue;
                }
                let Some(name) = region.name.as_deref().map(str::trim).filter(|name| !name.is_empty()) else { continue };
                let key = name.to_lowercase();
                if key == from_key {
                    matched += 1;
                    if region.name.as_deref() != Some(to_trim) {
                        faces += 1;
                    }
                } else if key == to_key {
                    needs_merge = true;
                }
            }
        }
    }
    let block = if matched == 0 {
        Some(api::BLOCK_MISSING)
    } else if faces == 0 {
        Some(api::BLOCK_SAME)
    } else {
        None
    };
    api::PersonRenamePlan { faces, needs_merge: block.is_none() && needs_merge && from_key != to_key, block }
}

pub fn keyword_count(cat: &Catalog, from: &str) -> usize {
    cat.photos().filter(|photo| photo.meta.keywords.iter().any(|keyword| is_under(keyword, from))).count()
}

pub fn batch_params(template: &str, start: u32) -> Value {
    json!({"template": template, "start": start})
}

pub fn keyword_params(from: &str, to: &str) -> Value {
    json!({"from": from, "to": to})
}

pub fn person_params(from: &str, to: &str, merge: bool) -> Value {
    json!({"from": from, "to": to.trim(), "merge": merge})
}
