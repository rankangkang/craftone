//! Object-aware lowering for the local editing tools.
use crate::{edit::Command, photos};
use lightcraft_engine::{
    Session,
    develop::{Mask, Spot, SpotMode},
};
use lightcraft_workspace_api::tools::{Layer, Local, LocalRequest, Repair};
use serde_json::json;

pub fn layer<'a>(s: &Session, m: &'a Mask) -> Layer<'a> {
    Layer { id: m.id, name: &m.name, selected: s.active_mask == Some(m.id), visible: m.visible, inverted: m.invert, count: m.components.len() }
}

pub fn repair(spot: &Spot, index: usize, position: [f32; 2]) -> Repair {
    let kind = match spot.mode {
        SpotMode::Heal => "Heal",
        SpotMode::Clone => "Clone",
        SpotMode::Remove => "Remove",
        SpotMode::Fill => "Content-Aware",
    };
    Repair { index, position, kind }
}

pub fn local(s: &Session, request: LocalRequest<'_>) -> Result<Command, String> {
    let photo = photos::resolve(s, request.photo)?;
    if Some(photo) != s.active() {
        return Err("The active photo has changed".into());
    }
    Ok(match request.action {
        Local::Select(id) => ("mask.select", json!({"id":id})),
        Local::Visible(id) => ("mask.visible", json!({"id":id})),
        Local::Invert(id) => ("mask.invert", json!({"id":id})),
        Local::Rename(id, name) => ("mask.rename", json!({"id":id,"name":name})),
        Local::RenameComponent(id, i, name) => ("mask.component", json!({"id":id,"component":i,"action":"rename","name":name})),
        Local::PickSpot(i) => ("spot.select", json!({"index":i})),
        Local::RefreshSpot(i) | Local::DeleteSpot(i) => {
            if s.active_spot != Some(i) {
                return Err("Select a spot".into());
            }
            (if matches!(request.action, Local::RefreshSpot(_)) { "spot.refreshSource" } else { "spot.delete" }, json!({}))
        }
        Local::Catchlight(index, on) => ("redeye.catchlight", json!({"index":index,"on":on})),
        Local::DeleteEye(index) => ("redeye.delete", json!({"index":index})),
    })
}
