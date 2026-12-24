//! Photo Merge commands: `merge.hdr`, `merge.panorama`, `merge.hdrPanorama`, `merge.hdrBatch`.
//!
//! Run synchronously here (CLI, MCP, control channel); the desktop UI plans the same job with
//! [`Session::plan_merge`] and runs it on a worker thread. `preview: true` merges ≤ 1024 px frames
//! and (with `previewPath`) writes the rendered preview as PNG instead of adding a photo.

use lightcraft_catalog::PhotoId;
use serde_json::{Value, json};

use super::{CommandSpec, bad, bool_or, cmd, str_param};
use crate::{Result, Session};

fn can_merge(s: &Session) -> std::result::Result<(), String> {
    if cfg!(target_arch = "wasm32") && s.media.file_bytes.is_none() {
        return Err("Photo Merge needs access to the photo files".into());
    }
    // the photo count is checked when run (an explicit `ids` parameter may name them)
    if s.catalog.photos().nth(1).is_none() { Err("the library has fewer than 2 photos".into()) } else { Ok(()) }
}

fn run(s: &mut Session, id: &str, p: &Value) -> Result<Value> {
    let (kind, finish) = crate::merge::parse(id, p)?;
    let ids: Vec<PhotoId> = s.targets(p)?;
    let inspect: Option<usize> =
        serde_json::from_value(p.get("inspectSource").cloned().unwrap_or(Value::Null)).map_err(|e| bad(id, e.to_string()))?;
    if !bool_or(p, "preview", false) {
        if inspect.is_some() || p.get("center").is_some() {
            return Err(bad(id, "Full-size comparison requires preview mode"));
        }
        return s.merge_now(kind, finish, &ids);
    }
    let center: [f64; 2] = serde_json::from_value(p.get("center").cloned().unwrap_or(json!([0.5, 0.5]))).map_err(|e| bad(id, e.to_string()))?;
    if center.iter().any(|c| !(0.0..=1.0).contains(c)) || (p.get("center").is_some() && inspect.is_none()) {
        return Err(bad(id, "Use a normalized center with inspectSource"));
    }
    let mut job = s.plan_merge(kind, finish, &ids, true)?;
    job.inspect_source = inspect;
    let mut out = job.run(&|_, _| true).map_err(|e| bad(id, e))?;
    if let Some(cmp) = out.comparison {
        out.info["sourcePoint"] = json!(cmp.source_point(center));
        out.info["center"] = json!(center);
        out.preview = Some(cmp.view(center, [512, 512]));
    }
    let mut info = out.info;
    if let (Some(path), Some(img)) = (str_param(p, "previewPath"), &out.preview) {
        let png = lightcraft_codecs::encode_png(&lightcraft_codecs::EncodeImage::rgba8(img), &lightcraft_codecs::EncodeMeta::default())
            .map_err(|e| bad(id, e.to_string()))?;
        s.check_write_target(path).map_err(|e| bad(id, e))?;
        crate::export::write_file(path, &png).map_err(|e| bad(id, e))?;
        info["previewPath"] = json!(path);
    }
    if let Some(img) = &out.preview {
        info["previewSize"] = json!([img.width, img.height]);
    }
    Ok(info)
}

/// `merge.hdrBatch`: an HDR merge of each bracket set among the photos ([`lightcraft_catalog::Catalog::bracket_sets`]),
/// one after the other. A set that fails is reported and the others still run.
fn run_batch(s: &mut Session, p: &Value) -> Result<Value> {
    const ID: &str = "merge.hdrBatch";
    let (kind, finish) = crate::merge::parse("merge.hdr", p)?;
    let ids: Vec<PhotoId> = s.targets(p)?;
    let sets = s.catalog.bracket_sets(&ids);
    if sets.is_empty() {
        return Err(bad(ID, crate::merge::NO_BRACKET_SETS));
    }
    let (mut merged, mut failed) = (Vec::new(), Vec::new());
    for set in sets {
        match s.merge_now(kind.clone(), finish.clone(), &set) {
            Ok(v) => merged.push(v),
            Err(e) => failed.push(json!({"photos": set.iter().map(|p| p.0).collect::<Vec<_>>(), "error": e.to_string()})),
        }
    }
    Ok(json!({"merged": merged, "failed": failed}))
}

fn project(s: &mut Session, p: &Value) -> Result<Value> {
    let id = super::photo_id(p, "merge.project")?.or_else(|| s.active()).ok_or_else(|| bad("merge.project", "Select a merge master"))?;
    s.merge_project(id)
}

fn rebuild(s: &mut Session, p: &Value) -> Result<Value> {
    let recipe = project(s, p)?;
    let mut options = recipe["params"].clone();
    if let Some(changes) = p.get("changes") {
        let changes = changes.as_object().ok_or_else(|| bad("merge.rebuild", "Expected an object of changes"))?;
        for (key, value) in changes {
            if options.get(key).is_none() {
                return Err(bad("merge.rebuild", format!("Unknown merge option {key}")));
            }
            options[key] = value.clone();
        }
    }
    options["ids"] = recipe["ids"].clone();
    for k in ["preview", "previewPath", "inspectSource", "center"] {
        if let Some(v) = p.get(k) {
            options[k] = v.clone();
        }
    }
    run(s, recipe["command"].as_str().ok_or_else(|| bad("merge.rebuild", "Missing project type"))?, &options)
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(query "merge.project","Read Merge Project",[],None,"{id?} → {command, ids, params}",super::always,project),
        cmd!(
            "merge.rebuild",
            "Rebuild Merge Project",
            [],
            None,
            "{id?, changes?: option overrides, preview=false, previewPath?, inspectSource?: 1-based frame, center?: [x,y]}",
            can_merge,
            rebuild
        ),
        cmd!(
            "merge.stack",
            "Image Stack",
            [],
            None,
            "{ids?, master=auto|dng32|tiff32, mode=focus|mean|robustMean|median|add|lighten|darken|screen|starTrails, align=true (off for starTrails), darkFrame? (1-based), gapPixels=0..8, trailDecay=0..100, sequence=false, disabled?: [1-based frame numbers], strokes?: [{source: 1-based frame, action: keep|exclude, radius, points: [[x,y]]}], autoSettings=true, stack=false, preview=false, previewPath?, inspectSource?: 1-based frame, center?: [x,y]}",
            can_merge,
            |s, p| run(s, "merge.stack", p)
        ),
        cmd!(
            "merge.hdr",
            "HDR Merge",
            [],
            None,
            "{ids?, master=auto|dng32|tiff32, align=true, deghost=none|low|medium|high, autoSettings=true, stack=false, preview=false, showOverlay=false, previewPath?, inspectSource?: 1-based frame, center?: [x,y]}",
            can_merge,
            |s, p| run(s, "merge.hdr", p)
        ),
        cmd!(
            "merge.panorama",
            "Panorama Merge",
            [],
            None,
            "{ids?, master=auto|dng32|tiff32, projection=auto|spherical|cylindrical|perspective, boundaryWarp=0..100, autoCrop=false, fillEdges=false, autoSettings=true, stack=false, maxMegapixels=full size (≤ 512, held to memory), preview=false, previewPath?, inspectSource?: 1-based frame, center?: [x,y]}",
            can_merge,
            |s, p| run(s, "merge.panorama", p)
        ),
        cmd!(
            "merge.hdrPanorama",
            "HDR Panorama Merge",
            [],
            None,
            "{ids?, master=auto|dng32|tiff32, bracket=0 (auto from EXIF), align, deghost, projection, boundaryWarp, autoCrop, fillEdges, autoSettings, stack, preview, previewPath?, inspectSource?: 1-based frame, center?: [x,y]}",
            can_merge,
            |s, p| run(s, "merge.hdrPanorama", p)
        ),
        cmd!(
            "merge.hdrBatch",
            "HDR for Each Bracket Set",
            ["Photo", "Photo Merge"],
            None,
            "{ids?, master=auto|dng32|tiff32, align=true, deghost=none|low|medium|high, autoSettings=true, stack=false}: an HDR merge of each bracket set among the photos (each stack, then photos taken less than a second apart at exposures ≥ ½ EV apart) → {merged: [{id, path, …}], failed: [{photos, error}]}",
            can_merge,
            run_batch
        ),
    ]
}
