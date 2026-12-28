//! Independent develop drafts: trial adjustments and previews that do not touch the catalog,
//! desktop view or history until they are committed as one undoable step.

use lightcraft_catalog::PhotoId;
use lightcraft_develop::{DevelopSettings, Spot, controls};
use serde_json::{Value, json};

use super::agent_browse::{encode_image, live_photo, parse_format, quality_or};
use super::{CommandSpec, always, bad, cmd};
use crate::agent_state::{DevelopDraft, bool_param, opt_str, photo_version_token};
use crate::{Result, Session};

const OPEN: &str = "agent.draftOpen";
const UPDATE: &str = "agent.draftUpdate";
const RENDER: &str = "agent.draftRender";
const COMMIT: &str = "agent.draftCommit";
const DISCARD: &str = "agent.draftDiscard";

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            read "agent.draftOpen",
            "Open Develop Draft",
            [],
            None,
            "{photoId: u64} → {draftId, photoId, baseVersion} — clones the photo's develop settings; catalog, view and history stay as they are",
            always,
            draft_open
        ),
        cmd!(
            read "agent.draftUpdate",
            "Update Develop Draft",
            [],
            None,
            "{draftId: String, values?: {controlId: number}, spots?: [...], reset?: bool} → {draftId, photoId, changedControls} — writes only the in-memory draft",
            always,
            draft_update
        ),
        cmd!(
            read "agent.draftRender",
            "Render Develop Draft",
            [],
            None,
            "{draftId: String, size?: usize, format?: jpeg|png, quality?: u8} → {draftId, photoId, mimeType, dataBase64, width, height}",
            always,
            draft_render
        ),
        cmd!(
            "agent.draftCommit",
            "Commit Develop Draft",
            [],
            None,
            "{draftId: String, label?: String, expectedVersion?: String} → {photoId, versionToken, committed: true} — one undoable catalog step; a version conflict writes nothing",
            always,
            draft_commit
        ),
        cmd!(
            read "agent.draftDiscard",
            "Discard Develop Draft",
            [],
            None,
            "{draftId: String} → {draftId, discarded: true} — drops the draft with no catalog change",
            always,
            draft_discard
        ),
    ]
}

fn draft_open(s: &mut Session, p: &Value) -> Result<Value> {
    let photo_id = photo_id_param(p, OPEN)?;
    let photo = live_photo(s, photo_id, OPEN)?;
    let settings = (*photo.develop).clone();
    let base_version = photo_version_token(photo);
    let draft_id = s.agent.alloc_draft_id();
    s.agent.drafts.insert(
        draft_id.clone(),
        DevelopDraft { id: draft_id.clone(), photo_id, base_version: base_version.clone(), base_settings: settings.clone(), settings, revision: 0 },
    );
    Ok(json!({"draftId": draft_id, "photoId": photo_id.0, "baseVersion": base_version}))
}

fn draft_update(s: &mut Session, p: &Value) -> Result<Value> {
    let draft_id = require_str(p, "draftId", UPDATE)?;
    let reset = bool_param(p, "reset", UPDATE)?.unwrap_or(false);
    let values = p.get("values").filter(|v| !v.is_null()).cloned();
    let spots = p.get("spots").filter(|v| !v.is_null()).cloned();
    let draft = s.agent.drafts.get_mut(&draft_id).ok_or_else(|| bad(UPDATE, format!("unknown draft `{draft_id}`")))?;
    let mut next = draft.settings.clone();
    if reset {
        next = draft.base_settings.clone();
    }
    let mutated = reset || values.is_some() || spots.is_some();
    let mut changed = Vec::new();
    if let Some(values) = values {
        apply_values(&mut next, &values, &mut changed)?;
    }
    if let Some(spots) = spots {
        next.spots = parse_spots(&spots)?;
        changed.push("spots".into());
    }
    if mutated {
        draft.settings = next;
        draft.revision = draft.revision.saturating_add(1);
    }
    Ok(json!({"draftId": draft.id, "photoId": draft.photo_id.0, "changedControls": changed}))
}

fn draft_render(s: &mut Session, p: &Value) -> Result<Value> {
    let draft_id = require_str(p, "draftId", RENDER)?;
    let size = clamp_size(p, 1024, 64, 4096, RENDER)?;
    let format = parse_format(p, "jpeg", RENDER)?;
    let quality = quality_or(p, 85, RENDER)?;
    let (photo_id, settings) = {
        let draft = s.agent.drafts.get(&draft_id).ok_or_else(|| bad(RENDER, format!("unknown draft `{draft_id}`")))?;
        (draft.photo_id, draft.settings.clone())
    };
    live_photo(s, photo_id, RENDER)?;
    let image = render_settings(s, photo_id, &settings, size, RENDER)?;
    let (mime, bytes) = encode_image(&image, format, quality, RENDER)?;
    Ok(json!({
        "draftId": draft_id,
        "photoId": photo_id.0,
        "mimeType": mime,
        "dataBase64": craft_mime::transfer::base64(&bytes),
        "width": image.width,
        "height": image.height,
    }))
}

fn draft_commit(s: &mut Session, p: &Value) -> Result<Value> {
    let draft_id = require_str(p, "draftId", COMMIT)?;
    let (photo_id, base_version, settings) = {
        let draft = s.agent.drafts.get(&draft_id).ok_or_else(|| bad(COMMIT, format!("unknown draft `{draft_id}`")))?;
        (draft.photo_id, draft.base_version.clone(), draft.settings.clone())
    };
    let photo = live_photo(s, photo_id, COMMIT)?;
    let current = photo_version_token(photo);
    let expected = opt_str(p, "expectedVersion", COMMIT)?.unwrap_or(&base_version);
    if current != expected {
        return Err(bad(COMMIT, format!("photo {} version conflict: expected {expected}, actual {current}", photo_id.0)));
    }
    let label = opt_str(p, "label", COMMIT)?.unwrap_or("Agent Draft");
    let op = s.develop_op(photo_id, settings, label).ok_or_else(|| bad(COMMIT, format!("photo {} was not found", photo_id.0)))?;
    s.commit(label, op)?;
    s.agent.drafts.remove(&draft_id);
    let photo = live_photo(s, photo_id, COMMIT)?;
    Ok(json!({"photoId": photo_id.0, "versionToken": photo_version_token(photo), "committed": true}))
}

fn draft_discard(s: &mut Session, p: &Value) -> Result<Value> {
    let draft_id = require_str(p, "draftId", DISCARD)?;
    if s.agent.drafts.remove(&draft_id).is_none() {
        return Err(bad(DISCARD, format!("unknown draft `{draft_id}`")));
    }
    Ok(json!({"draftId": draft_id, "discarded": true}))
}

fn apply_values(settings: &mut DevelopSettings, values: &Value, changed: &mut Vec<String>) -> Result<()> {
    let Some(map) = values.as_object() else {
        return Err(bad(UPDATE, "`values` must be an object of control values"));
    };
    for (control, value) in map {
        let number = value.as_f64().filter(|n| n.is_finite()).ok_or_else(|| bad(UPDATE, format!("control `{control}` must be a finite number")))?;
        if controls::find(control).is_none() {
            return Err(bad(UPDATE, format!("unknown control `{control}`")));
        }
        if control == "wb.temp" || control == "wb.tint" {
            settings.wb.mode = lightcraft_develop::WbMode::Custom;
        }
        if !controls::set(settings, control, number) {
            return Err(bad(UPDATE, format!("control `{control}` cannot be set")));
        }
        changed.push(control.clone());
    }
    Ok(())
}

fn parse_spots(value: &Value) -> Result<Vec<Spot>> {
    serde_json::from_value(value.clone()).map_err(|e| bad(UPDATE, format!("`spots` must be a list of spots: {e}")))
}

pub(super) fn render_settings(s: &mut Session, id: PhotoId, settings: &DevelopSettings, size: usize, cmd: &str) -> Result<lightcraft_raster::Rgba8> {
    lightcraft_pipeline::check_output_size(size, size).map_err(|e| bad(cmd, e))?;
    let job = s.preview_job(id, size, size, true, settings).ok_or_else(|| bad(cmd, format!("no such photo {}", id.0)))?;
    let result = job.run();
    s.cache_source_read_only(&result);
    result.rendered.map(|r| r.image).map_err(|e| bad(cmd, e))
}

fn photo_id_param(p: &Value, cmd: &str) -> Result<PhotoId> {
    p.get("photoId").and_then(Value::as_u64).map(PhotoId).ok_or_else(|| bad(cmd, "`photoId` must be a photo id"))
}

fn require_str(p: &Value, key: &str, cmd: &str) -> Result<String> {
    opt_str(p, key, cmd)?.filter(|s| !s.is_empty()).map(str::to_string).ok_or_else(|| bad(cmd, format!("missing `{key}`")))
}

fn clamp_size(p: &Value, default: usize, min: usize, max: usize, cmd: &str) -> Result<usize> {
    match p.get("size").filter(|v| !v.is_null()) {
        None => Ok(default),
        Some(_) => Ok(super::index_req(p, "size", cmd)?.clamp(min, max)),
    }
}

#[cfg(test)]
mod tests {
    use lightcraft_develop::controls;
    use serde_json::json;

    use super::*;
    use crate::Session;
    use crate::agent_state::photo_version_token;

    fn demo() -> Session {
        Session::with_demo()
    }

    fn first_id(s: &Session) -> u64 {
        s.catalog.photos().find(|p| !p.deleted).map(|p| p.id.0).expect("demo photo")
    }

    fn decode_b64(text: &str) -> Vec<u8> {
        const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let (mut out, mut acc, mut bits) = (Vec::new(), 0u32, 0u32);
        for c in text.bytes().take_while(|c| *c != b'=') {
            acc = (acc << 6) | A.iter().position(|a| *a == c).expect("b64") as u32;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((acc >> bits) as u8);
                acc &= (1 << bits) - 1;
            }
        }
        out
    }

    fn mean_luma(bytes: &[u8]) -> f64 {
        let img = lightcraft_codecs::decode(bytes, lightcraft_codecs::DecodeOptions::default()).unwrap().to_srgb8();
        img.data.iter().map(|p| (p[0] as f64 + p[1] as f64 + p[2] as f64) / 3.0).sum::<f64>() / img.data.len() as f64
    }

    #[test]
    fn draft_preview_does_not_touch_catalog_until_commit_or_discard() {
        let mut s = demo();
        let id = first_id(&s);
        s.execute("library.select", &json!({"ids": [id]})).unwrap();
        let before_sel = s.selection.clone();
        let before_filter = s.filter.clone();
        let before_dev = s.catalog.photo(PhotoId(id)).unwrap().develop.clone();
        let before_hist = s.catalog.photo(PhotoId(id)).unwrap().history.len();
        let undo_before = s.undo.len();

        let opened = s.execute(OPEN, &json!({"photoId": id})).unwrap();
        assert_eq!(opened["draftId"], "draft-1");
        assert_eq!(opened["photoId"], id);
        let catalog_preview = s.render_now(PhotoId(id), 96, 96).unwrap();
        s.execute(UPDATE, &json!({"draftId": "draft-1", "values": {"light.exposure": 2.0}})).unwrap();
        let rendered = s.execute(RENDER, &json!({"draftId": "draft-1", "size": 96, "format": "png"})).unwrap();
        assert_eq!(rendered["photoId"], id);
        let draft_luma = mean_luma(&decode_b64(rendered["dataBase64"].as_str().unwrap()));
        let catalog_bytes =
            lightcraft_codecs::encode_png(&lightcraft_codecs::EncodeImage::rgba8(&catalog_preview.image), &lightcraft_codecs::EncodeMeta::default())
                .unwrap();
        let catalog_luma = mean_luma(&catalog_bytes);
        assert!(draft_luma > catalog_luma + 5.0, "draft +2 EV should be brighter: {draft_luma} vs {catalog_luma}");
        assert_eq!(s.catalog.photo(PhotoId(id)).unwrap().develop.as_ref(), before_dev.as_ref());
        assert_eq!(s.catalog.photo(PhotoId(id)).unwrap().history.len(), before_hist);
        assert_eq!(s.undo.len(), undo_before);
        assert_eq!(s.selection, before_sel);
        assert_eq!(s.filter, before_filter);

        s.execute(DISCARD, &json!({"draftId": "draft-1"})).unwrap();
        assert_eq!(s.catalog.photo(PhotoId(id)).unwrap().develop.as_ref(), before_dev.as_ref());
        assert_eq!(s.undo.len(), undo_before);
        assert!(s.agent.drafts.get("draft-1").is_none());
    }

    #[test]
    fn draft_commit_is_one_undo_and_rejects_a_stale_version() {
        let mut s = demo();
        let id = first_id(&s);
        let before = (*s.catalog.photo(PhotoId(id)).unwrap().develop).clone();
        let undo_before = s.undo.len();
        let opened = s.execute(OPEN, &json!({"photoId": id})).unwrap();
        let token = opened["baseVersion"].as_str().unwrap().to_string();
        s.execute(UPDATE, &json!({"draftId": opened["draftId"], "values": {"light.exposure": 1.5}})).unwrap();
        let committed = s.execute(COMMIT, &json!({"draftId": opened["draftId"], "expectedVersion": token, "label": "Trial look"})).unwrap();
        assert_eq!(committed["committed"], true);
        assert_eq!(s.undo.len(), undo_before + 1);
        let exposure = controls::get(&s.catalog.photo(PhotoId(id)).unwrap().develop, "light.exposure").unwrap();
        assert!((exposure - 1.5).abs() < 1e-9);
        s.execute("edit.undo", &json!({})).unwrap();
        assert_eq!(s.catalog.photo(PhotoId(id)).unwrap().develop.as_ref(), &before);

        let opened = s.execute(OPEN, &json!({"photoId": id})).unwrap();
        s.execute(UPDATE, &json!({"draftId": opened["draftId"], "values": {"light.contrast": 20.0}})).unwrap();
        s.execute("library.select", &json!({"ids": [id]})).unwrap();
        s.execute("develop.set", &json!({"control": "light.exposure", "value": 0.4})).unwrap();
        let after_conflict_prep = (*s.catalog.photo(PhotoId(id)).unwrap().develop).clone();
        let undo_mid = s.undo.len();
        let err = s.execute(COMMIT, &json!({"draftId": opened["draftId"]})).unwrap_err().to_string();
        assert!(err.contains("version conflict"), "{err}");
        assert_eq!(s.catalog.photo(PhotoId(id)).unwrap().develop.as_ref(), &after_conflict_prep);
        assert_eq!(s.undo.len(), undo_mid);
        assert!(s.agent.drafts.get(opened["draftId"].as_str().unwrap()).is_some());
        let _ = photo_version_token(s.catalog.photo(PhotoId(id)).unwrap());
    }

    #[test]
    fn draft_update_is_atomic_and_bumps_revision_only_when_it_commits() {
        let mut s = demo();
        let id = first_id(&s);
        let opened = s.execute(OPEN, &json!({"photoId": id})).unwrap();
        let draft_id = opened["draftId"].as_str().unwrap().to_string();
        let before = s.agent.drafts.get(&draft_id).unwrap().settings.clone();
        let revision = s.agent.drafts.get(&draft_id).unwrap().revision;

        let err = s
            .execute(UPDATE, &json!({"draftId": draft_id, "reset": true, "values": {"light.exposure": 1.0, "no.such.control": 2.0}}))
            .unwrap_err()
            .to_string();
        assert!(err.contains("unknown control"), "{err}");
        let draft = s.agent.drafts.get(&draft_id).unwrap();
        assert_eq!(draft.settings, before, "a refused update leaves the settings untouched");
        assert_eq!(draft.revision, revision, "a refused update does not bump the revision");

        s.execute(UPDATE, &json!({"draftId": draft_id, "values": {"light.exposure": 1.0}})).unwrap();
        let after = s.agent.drafts.get(&draft_id).unwrap();
        assert!(after.revision > revision, "a successful update bumps the revision");
        assert!((controls::get(&after.settings, "light.exposure").unwrap() - 1.0).abs() < 1e-9);
        let after_revision = after.revision;

        let err = s.execute(UPDATE, &json!({"draftId": draft_id, "values": {"light.contrast": 30.0}, "spots": "bad"})).unwrap_err().to_string();
        assert!(err.contains("spots"), "{err}");
        let draft = s.agent.drafts.get(&draft_id).unwrap();
        assert_eq!(draft.revision, after_revision, "an invalid spots list does not commit the values either");
        assert!((controls::get(&draft.settings, "light.contrast").unwrap() - controls::get(&before, "light.contrast").unwrap()).abs() < 1e-9);

        assert!(s.execute(UPDATE, &json!({"draftId": draft_id, "reset": "yes"})).is_err());
        let err = s.execute(COMMIT, &json!({"draftId": draft_id, "expectedVersion": 7})).unwrap_err().to_string();
        assert!(err.contains("expectedVersion"), "{err}");
        assert!(s.agent.drafts.get(&draft_id).is_some(), "a wrong-typed expectedVersion commits nothing");
    }
}
