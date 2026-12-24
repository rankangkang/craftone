//! Session adapters for Detail canvas snapshots and registered commands.

use lightcraft_engine::{Session, catalog::PhotoId};
use lightcraft_workspace_api::{PhotoRef, detail::InteractionOwner};
use serde_json::Value;

pub mod brush;
pub mod crop;
pub mod info;
pub mod lens_blur;
pub mod masks;
pub mod point_pick;
pub mod retouch;

pub use crop::Cache as CropCache;
pub use point_pick::PointPick;

pub(crate) fn active_photo(s: &Session, photo: PhotoRef) -> Result<PhotoId, String> {
    let id = crate::photos::resolve(s, photo)?;
    if s.active() != Some(id) {
        return Err("The displayed photo has changed".into());
    }
    Ok(id)
}

/// Validate an interaction owner against the live engine interaction for `photo`.
pub(crate) fn owner_serial(s: &Session, photo: PhotoRef, owner: Option<InteractionOwner>) -> Result<Option<u64>, String> {
    let Some(owner) = owner else { return Ok(None) };
    if owner.photo != photo {
        return Err("The gesture belongs to another photo".into());
    }
    let id = crate::photos::resolve(s, owner.photo)?;
    if s.active() != Some(id)
        || owner.serial == 0
        || s.interaction_serial() != Some(owner.serial)
        || s.interaction.as_ref().is_none_or(|interaction| interaction.photo != id)
    {
        return Err("The gesture is no longer active".into());
    }
    Ok(Some(owner.serial))
}

pub(crate) fn add_serial(params: &mut Value, serial: Option<u64>) {
    if let Some(serial) = serial
        && let Some(object) = params.as_object_mut()
    {
        object.insert("interaction".into(), Value::from(serial));
    }
}
