//! Import settings snapshot, validation and command adaptation.

use lightcraft_engine::Session;
use lightcraft_workspace_api::settings::{
    AutoImportError, CameraDefault, ImportAction, ImportSettings, PresetEntry, RegionFrame, XmpNaming, XmpSettings,
};
use serde_json::{Value, json};

use super::Command;

/// Host-owned Import inputs that do not live in the engine Session.
#[derive(Clone, Copy, Debug, Default)]
pub struct ImportHost<'a> {
    pub import_dropped_directly: bool,
    pub can_pick_folder: bool,
    /// `app.ui.auto_import_error`: the folder that failed and the full error text.
    pub auto_import_error: Option<(&'a str, &'a str)>,
    pub draft_scope: u64,
    pub preset_cache_key: u64,
}

/// Cameras of the raws in the library plus those with a stored default, sorted and deduplicated.
pub fn cameras(session: &Session) -> Vec<String> {
    let mut cameras: Vec<String> = session
        .catalog
        .photos()
        .filter(|photo| photo.kind == lightcraft_engine::catalog::MediaKind::Raw && !photo.meta.camera.is_empty())
        .map(|photo| photo.meta.camera.clone())
        .chain(session.import_defaults.cameras.iter().map(|camera| camera.camera.clone()))
        .collect();
    cameras.sort_by_key(|camera| camera.to_lowercase());
    cameras.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    cameras
}

fn presets(session: &Session) -> Vec<PresetEntry> {
    session
        .presets
        .iter()
        .map(|preset| PresetEntry {
            id: preset.id.clone(),
            name: preset.name.clone(),
            group: preset.group.clone(),
            builtin: preset.builtin,
            favorite: preset.favorite,
        })
        .collect()
}

/// Compose the Import snapshot.
pub fn import_settings(session: &Session, host: ImportHost<'_>) -> ImportSettings {
    let d = &session.import_defaults;
    let xmp = &session.xmp;
    let region_frame = match serde_json::to_value(xmp.region_frame).ok().and_then(|value| value.as_str().map(str::to_owned)).as_deref() {
        Some("stored") => RegionFrame::Stored,
        _ => RegionFrame::Detect,
    };
    let auto_import_error = host.auto_import_error.and_then(|(folder, error)| {
        (d.auto_folder.as_deref() == Some(folder)).then(|| {
            let reason = error.strip_prefix(folder).and_then(|rest| rest.strip_prefix(": ")).unwrap_or(error);
            AutoImportError { folder: folder.to_owned(), reason: reason.to_owned() }
        })
    });
    ImportSettings {
        presets: presets(session),
        preset_cache_key: host.preset_cache_key,
        raw_preset: d.raw_preset.clone(),
        per_camera: d.per_camera,
        cameras: cameras(session),
        camera_defaults: d.cameras.iter().map(|camera| CameraDefault { camera: camera.camera.clone(), preset: camera.preset.clone() }).collect(),
        other_preset: d.other_preset.clone(),
        copyright: d.copyright.clone(),
        creator: d.creator.clone(),
        metadata_presets: session.metadata_presets.iter().map(|preset| preset.name.clone()).collect(),
        metadata_preset: d.metadata_preset.clone(),
        xmp: XmpSettings {
            auto_write: xmp.auto_write,
            naming: match xmp.naming {
                lightcraft_engine::sidecar::SidecarNaming::Full => XmpNaming::Full,
                lightcraft_engine::sidecar::SidecarNaming::Stem => XmpNaming::Stem,
            },
            region_frame,
        },
        import_dropped_directly: host.import_dropped_directly,
        show_on_card: d.show_on_card,
        auto_folder: d.auto_folder.clone(),
        auto_copy: d.auto_copy,
        auto_album: d.auto_album.clone(),
        auto_import_error,
        can_pick_folder: host.can_pick_folder,
        library_open: session.library.is_some(),
        draft_scope: host.draft_scope,
    }
}

/// A stable cache key for the localized preset list.
pub fn preset_cache_key(generation: u64, language_code: &str) -> u64 {
    let mut key = generation.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    for byte in language_code.bytes() {
        key = key.rotate_left(5) ^ u64::from(byte);
    }
    key
}

/// Validate an Import action before the host applies or adapts it.
pub fn validate_import_action(settings: &ImportSettings, action: &ImportAction) -> Result<(), String> {
    let has_preset = |id: &str| settings.presets.iter().any(|preset| preset.id == id);
    match action {
        ImportAction::SetRawPreset(Some(id)) | ImportAction::SetOtherPreset(Some(id)) if !has_preset(id) => {
            Err(format!("unknown preset `{id}` (see preset.list)"))
        }
        ImportAction::SetCamera { camera, preset, .. } => {
            if camera.trim().is_empty() {
                return Err("each camera default needs a camera (make + model)".into());
            }
            if let Some(id) = preset
                && !has_preset(id)
            {
                return Err(format!("unknown preset `{id}` (see preset.list)"));
            }
            Ok(())
        }
        ImportAction::SetMetadataPreset(Some(name)) if !settings.metadata_presets.iter().any(|preset| preset.eq_ignore_ascii_case(name)) => {
            Err(format!("unknown metadata preset `{name}` (see metadata.presets)"))
        }
        _ => Ok(()),
    }
}

/// Apply an Import action to the snapshot. Command/IO actions return `false` and stay for the host.
pub fn apply_import_action(settings: &mut ImportSettings, action: &ImportAction) -> Result<bool, String> {
    validate_import_action(settings, action)?;
    let before = settings.clone();
    match action {
        ImportAction::SetRawPreset(id) => settings.raw_preset.clone_from(id),
        ImportAction::SetPerCamera(on) => settings.per_camera = *on,
        ImportAction::SetCamera { camera, preset, remove } => {
            settings.camera_defaults.retain(|entry| !entry.camera.eq_ignore_ascii_case(camera));
            if !remove {
                settings.camera_defaults.push(CameraDefault { camera: camera.clone(), preset: preset.clone() });
            }
        }
        ImportAction::SetOtherPreset(id) => settings.other_preset.clone_from(id),
        ImportAction::SetCopyright(text) => settings.copyright = text.trim().to_owned(),
        ImportAction::SetCreator(text) => settings.creator = text.trim().to_owned(),
        ImportAction::SetMetadataPreset(name) => settings.metadata_preset.clone_from(name),
        ImportAction::SetAutoWriteXmp(on) => settings.xmp.auto_write = *on,
        ImportAction::SetXmpNaming(naming) => settings.xmp.naming = *naming,
        ImportAction::SetRegionFrame(frame) => settings.xmp.region_frame = *frame,
        ImportAction::SetImportDropped(on) => settings.import_dropped_directly = *on,
        ImportAction::SetShowOnCard(on) => settings.show_on_card = *on,
        ImportAction::SetAutoCopy(on) => settings.auto_copy = *on,
        ImportAction::SetAutoAlbum(name) => {
            let trimmed = name.trim();
            settings.auto_album = (!trimmed.is_empty()).then(|| trimmed.to_owned());
        }
        ImportAction::ChooseAutoImportFolder | ImportAction::TurnOffAutoImport => return Ok(false),
    }
    Ok(*settings != before)
}

fn preset_json(preset: &Option<String>) -> Value {
    match preset {
        Some(id) => json!(id),
        None => Value::Null,
    }
}

/// The `library.autoImport` command for a folder chosen in the host picker.
pub fn auto_import_folder_command(folder: &str) -> Command {
    ("library.autoImport", json!({"folder": folder}))
}

/// Adapt an Import action to a registered command when it has one.
pub fn import_command(settings: &ImportSettings, action: &ImportAction) -> Result<Option<Command>, String> {
    validate_import_action(settings, action)?;
    Ok(match action {
        ImportAction::SetRawPreset(preset) => Some(("library.preferences", json!({"import": {"rawPreset": preset_json(preset)}}))),
        ImportAction::SetPerCamera(on) => Some(("library.preferences", json!({"import": {"perCamera": on}}))),
        ImportAction::SetCamera { camera, preset, remove } => Some((
            "library.preferences",
            if *remove {
                json!({"camera": {"camera": camera, "remove": true}})
            } else {
                json!({"camera": {"camera": camera, "preset": preset_json(preset)}})
            },
        )),
        ImportAction::SetOtherPreset(preset) => Some(("library.preferences", json!({"import": {"otherPreset": preset_json(preset)}}))),
        ImportAction::SetCopyright(text) => Some(("library.preferences", json!({"import": {"copyright": text.trim()}}))),
        ImportAction::SetCreator(text) => Some(("library.preferences", json!({"import": {"creator": text.trim()}}))),
        ImportAction::SetMetadataPreset(name) => {
            Some(("library.preferences", json!({"import": {"metadataPreset": name.clone().unwrap_or_default()}})))
        }
        ImportAction::SetAutoWriteXmp(on) => Some(("library.xmpPreferences", json!({"autoWrite": on}))),
        ImportAction::SetXmpNaming(naming) => {
            let naming = if *naming == XmpNaming::Full { "full" } else { "stem" };
            Some(("library.xmpPreferences", json!({"naming": naming})))
        }
        ImportAction::SetRegionFrame(frame) => {
            let frame = if *frame == RegionFrame::Stored { "stored" } else { "detect" };
            Some(("library.xmpPreferences", json!({"regionFrame": frame})))
        }
        ImportAction::SetShowOnCard(on) => Some(("library.preferences", json!({"import": {"showOnCard": on}}))),
        ImportAction::TurnOffAutoImport => Some(("library.autoImport", json!({"folder": null}))),
        ImportAction::SetAutoCopy(on) => Some(("library.autoImport", json!({"copy": on}))),
        ImportAction::SetAutoAlbum(name) => Some(("library.autoImport", json!({"album": name.trim()}))),
        ImportAction::SetImportDropped(_) | ImportAction::ChooseAutoImportFolder => None,
    })
}
