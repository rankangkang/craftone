//! SAM 3 model snapshot, hand-install policy and command planning from the live session.

use lightcraft_engine::Session;
use lightcraft_engine::segment;
use lightcraft_workspace_api::dialogs::sam_model as api;
use serde_json::{Value, json};

pub fn download_snapshot(status: &segment::DownloadStatus) -> api::DownloadSnapshot {
    api::DownloadSnapshot {
        running: status.running,
        done: status.done,
        total: status.total,
        file: status.file.clone(),
        error: status.error.clone(),
        cancelled: status.cancelled,
        finished: status.finished,
    }
}

/// Snapshot the live segmenter. `can_open_folder` reflects the host's opener and menu gate.
pub fn snapshot(session: &Session, can_open_folder: bool) -> api::SamSnapshot {
    let seg = &session.segmenter;
    api::SamSnapshot {
        installed: seg.installed(),
        download: download_snapshot(&seg.download_status()),
        dir: seg.dir.as_ref().map(|dir| dir.display().to_string()),
        mirrors: seg.mirrors(),
        can_open_folder,
        model_bytes: segment::MODEL_BYTES,
        license_name: segment::LICENSE_NAME.to_owned(),
        license_url: segment::LICENSE_URL.to_owned(),
    }
}

/// No SAM 3 model, no download running and nowhere to download it from: installing by hand is
/// all the dialog can offer.
pub fn sam_by_hand_segmenter(seg: &segment::Segmenter) -> bool {
    api::sam_by_hand(seg.installed(), seg.download_status().running, seg.mirrors().is_empty())
}

pub fn sam_by_hand(session: &Session) -> bool {
    sam_by_hand_segmenter(&session.segmenter)
}

pub fn download_command() -> (&'static str, Value) {
    ("segment.model.download", json!({"acknowledged": true}))
}
