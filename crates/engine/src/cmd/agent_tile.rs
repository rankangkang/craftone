//! 1:1 sub-region tile previews and cross-tile heal/clone spots.

use lightcraft_catalog::PhotoId;
use lightcraft_develop::{DevelopSettings, Spot, SpotMode};
use lightcraft_geom::Point;
use lightcraft_pipeline::PixelWindow;
use lightcraft_raster::Rgba8;
use serde_json::{Value, json};

use super::agent_browse::{encode_image, live_photo, parse_format, quality_or};
use super::masks::SPOT_SIZE;
use super::{CommandSpec, always, bad, cmd, f64_or};
use crate::agent_state::{TileToken, opt_str, photo_version_token};
use crate::{Result, Session};

const TILE: &str = "agent.tilePreview";
const HEAL: &str = "agent.crossTileHeal";

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            read "agent.tilePreview",
            "Agent Tile Preview",
            [],
            None,
            "{photoId?: u64, draftId?: String, rectNorm?: [x,y,w,h], rectPx?: [x,y,w,h], maxSize?: usize, format?: png|jpeg, quality?: u8} → {tileId, photoId, draftId?, versionToken, imageSize, regionPx, regionNorm, outputSize, mimeType, dataBase64, scale}",
            always,
            tile_preview
        ),
        cmd!(
            "agent.crossTileHeal",
            "Cross-Tile Heal or Clone",
            [],
            None,
            "{targetTileId, target: [x,y], sourceTileId, source: [x,y], radius?, feather?, opacity?, mode?: heal|clone, coordSpace?: norm|px, expectedVersion?} → {photoId, draftId?, targetNorm, sourceNorm, spotCount, versionToken?}",
            always,
            cross_tile_heal
        ),
    ]
}

fn tile_preview(s: &mut Session, p: &Value) -> Result<Value> {
    let max_size = clamp_usize(p, "maxSize", 1024, 64, 2048, TILE)?;
    let format = parse_format(p, "png", TILE)?;
    let quality = quality_or(p, 92, TILE)?;
    let target = resolve_target(s, p, TILE)?;
    let (image_w, image_h) = native_size(s, target.photo_id, &target.settings)?;
    let region = parse_region(p, image_w, image_h, TILE)?;
    let rendered = render_region(
        s,
        TileRender { id: target.photo_id, settings: &target.settings, full_w: image_w, full_h: image_h, window: region.px, max_size, cmd: TILE },
    )?;
    let tile_id = s.agent.alloc_tile_id();
    let token = TileToken {
        id: tile_id.clone(),
        photo_id: target.photo_id,
        draft_id: target.draft_id.clone(),
        draft_revision: target.draft_revision,
        version_token: target.version_token.clone(),
        image_w,
        image_h,
        region_px: [region.px.x, region.px.y, region.px.w, region.px.h],
        region_norm: region.norm,
        output_w: rendered.image.width,
        output_h: rendered.image.height,
    };
    let (mime, bytes) = encode_image(&rendered.image, format, quality, TILE)?;
    let mut out = json!({
        "tileId": token.id,
        "photoId": target.photo_id.0,
        "versionToken": target.version_token,
        "imageSize": [token.image_w, token.image_h],
        "regionPx": [region.px.x, region.px.y, region.px.w, region.px.h],
        "regionNorm": token.region_norm,
        "outputSize": [token.output_w, token.output_h],
        "scale": rendered.scale,
        "mimeType": mime,
        "dataBase64": craft_mime::transfer::base64(&bytes),
    });
    s.agent.tiles.insert(tile_id, token);
    if let Some(draft_id) = target.draft_id {
        out["draftId"] = json!(draft_id);
    }
    Ok(out)
}

fn cross_tile_heal(s: &mut Session, p: &Value) -> Result<Value> {
    let target_id = require_str(p, "targetTileId", HEAL)?;
    let source_id = require_str(p, "sourceTileId", HEAL)?;
    let target_tile = s.agent.tiles.get(&target_id).cloned().ok_or_else(|| bad(HEAL, format!("unknown tile `{target_id}`")))?;
    let source_tile = s.agent.tiles.get(&source_id).cloned().ok_or_else(|| bad(HEAL, format!("unknown tile `{source_id}`")))?;
    if target_tile.photo_id != source_tile.photo_id {
        return Err(bad(HEAL, "target and source tiles must belong to the same photo"));
    }
    if target_tile.draft_id != source_tile.draft_id {
        return Err(bad(HEAL, "target and source tiles must share the same draft"));
    }
    if target_tile.version_token != source_tile.version_token {
        return Err(bad(HEAL, "target and source tiles have different version tokens"));
    }
    if target_tile.draft_revision != source_tile.draft_revision {
        return Err(bad(HEAL, "target and source tiles have different draft revisions"));
    }
    let space = opt_str(p, "coordSpace", HEAL)?.unwrap_or("norm");
    if space != "norm" && space != "px" {
        return Err(bad(HEAL, "`coordSpace` must be norm or px"));
    }
    let expected = opt_str(p, "expectedVersion", HEAL)?;
    let frame = tile_frame(s, &target_tile, expected, HEAL)?;
    let target_pt = point_param(p, "target", HEAL)?;
    let source_pt = point_param(p, "source", HEAL)?;
    let target_norm = map_tile_point(&target_tile, &frame, target_pt, space, HEAL)?;
    let source_norm = map_tile_point(&source_tile, &frame, source_pt, space, HEAL)?;
    let spot = heal_spot(p, target_norm, source_norm)?;
    if let Some(draft_id) = target_tile.draft_id.clone() {
        return apply_to_draft(s, &draft_id, &target_tile, spot, target_norm, source_norm);
    }
    apply_to_photo(s, &target_tile, expected, spot, target_norm, source_norm)
}

struct Target {
    photo_id: PhotoId,
    draft_id: Option<String>,
    draft_revision: Option<u64>,
    version_token: String,
    settings: DevelopSettings,
}

struct Region {
    px: PixelWindow,
    norm: [f64; 4],
}

struct RenderedTile {
    image: Rgba8,
    scale: f64,
}

struct TileRender<'a> {
    id: PhotoId,
    settings: &'a DevelopSettings,
    full_w: usize,
    full_h: usize,
    window: PixelWindow,
    max_size: usize,
    cmd: &'a str,
}

fn resolve_target(s: &Session, p: &Value, cmd: &str) -> Result<Target> {
    if let Some(draft_id) = opt_str(p, "draftId", cmd)?.filter(|id| !id.is_empty()) {
        let draft = s.agent.drafts.get(draft_id).ok_or_else(|| bad(cmd, format!("unknown draft `{draft_id}`")))?;
        if let Some(photo_id) = p.get("photoId").and_then(Value::as_u64)
            && photo_id != draft.photo_id.0
        {
            return Err(bad(cmd, "`photoId` does not match the draft"));
        }
        let photo = live_photo(s, draft.photo_id, cmd)?;
        return Ok(Target {
            photo_id: draft.photo_id,
            draft_id: Some(draft_id.to_string()),
            draft_revision: Some(draft.revision),
            version_token: photo_version_token(photo),
            settings: draft.settings.clone(),
        });
    }
    let photo_id = match p.get("photoId").and_then(Value::as_u64) {
        Some(id) => PhotoId(id),
        None => s.active().ok_or_else(|| bad(cmd, "pass `photoId` or `draftId`"))?,
    };
    let photo = live_photo(s, photo_id, cmd)?;
    Ok(Target { photo_id, draft_id: None, draft_revision: None, version_token: photo_version_token(photo), settings: (*photo.develop).clone() })
}

fn native_size(s: &Session, id: PhotoId, settings: &DevelopSettings) -> Result<(usize, usize)> {
    let photo = s.catalog.photo(id).ok_or_else(|| bad(TILE, format!("no such photo {}", id.0)))?;
    let (w, h) = lightcraft_pipeline::native_output_size(photo.width.max(1) as usize, photo.height.max(1) as usize, settings);
    Ok(((w.round() as usize).max(1), (h.round() as usize).max(1)))
}

fn parse_region(p: &Value, image_w: usize, image_h: usize, cmd: &str) -> Result<Region> {
    if let Some(rect) = p.get("rectPx").filter(|v| !v.is_null()) {
        let [x, y, w, h] = four_nums(rect, "rectPx", cmd)?;
        if w <= 0.0 || h <= 0.0 {
            return Err(bad(cmd, "`rectPx` width and height must be positive"));
        }
        let px = PixelWindow { x: x.max(0.0) as usize, y: y.max(0.0) as usize, w: w.round().max(1.0) as usize, h: h.round().max(1.0) as usize }
            .clamped(image_w, image_h);
        return Ok(Region { px, norm: px_to_norm(px, image_w, image_h) });
    }
    if let Some(rect) = p.get("rectNorm").filter(|v| !v.is_null()) {
        let [x, y, w, h] = four_nums(rect, "rectNorm", cmd)?;
        if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) || w <= 0.0 || h <= 0.0 || x + w > 1.0 + 1e-9 || y + h > 1.0 + 1e-9 {
            return Err(bad(cmd, "`rectNorm` must be [x, y, w, h] inside 0..=1"));
        }
        let px = PixelWindow {
            x: (x * image_w as f64).floor() as usize,
            y: (y * image_h as f64).floor() as usize,
            w: (w * image_w as f64).round().max(1.0) as usize,
            h: (h * image_h as f64).round().max(1.0) as usize,
        }
        .clamped(image_w, image_h);
        return Ok(Region { px, norm: [x, y, w, h] });
    }
    Err(bad(cmd, "pass `rectNorm` or `rectPx`"))
}

fn px_to_norm(px: PixelWindow, image_w: usize, image_h: usize) -> [f64; 4] {
    let iw = image_w.max(1) as f64;
    let ih = image_h.max(1) as f64;
    [px.x as f64 / iw, px.y as f64 / ih, px.w as f64 / iw, px.h as f64 / ih]
}

fn render_region(s: &mut Session, spec: TileRender<'_>) -> Result<RenderedTile> {
    let image = render_window(s, spec.id, spec.settings, spec.full_w, spec.full_h, spec.window, spec.cmd)?;
    let long = image.width.max(image.height);
    if long <= spec.max_size {
        return Ok(RenderedTile { image, scale: 1.0 });
    }
    let fitted = crate::media::fit_for_display(&image, spec.max_size, spec.max_size);
    let scale = fitted.width as f64 / image.width.max(1) as f64;
    Ok(RenderedTile { image: fitted, scale })
}

fn render_window(
    s: &mut Session,
    id: PhotoId,
    settings: &DevelopSettings,
    full_w: usize,
    full_h: usize,
    window: PixelWindow,
    cmd: &str,
) -> Result<Rgba8> {
    if let Some(job) = window_job(s, id, settings, full_w, full_h, window) {
        let result = job.run();
        s.cache_source_read_only(&result);
        return result.rendered.map(|r| r.image).map_err(|e| bad(cmd, e));
    }
    let full = render_full(s, id, settings, full_w, full_h, cmd)?;
    Ok(full.crop(window.x, window.y, window.w, window.h))
}

fn window_job(
    s: &mut Session,
    id: PhotoId,
    settings: &DevelopSettings,
    full_w: usize,
    full_h: usize,
    window: PixelWindow,
) -> Option<crate::media::RenderJob> {
    let photo = s.catalog.photo(id)?;
    let same = photo.develop.as_ref() == settings;
    let src_w = photo.width.max(1) as usize;
    let src_h = photo.height.max(1) as usize;
    let lens = photo.embedded_lens.clone();
    let mut job = if same { s.region_job(id, full_w, full_h, window, true)? } else { s.preview_job(id, full_w, full_h, true, settings)? };
    if !same {
        let frame = lightcraft_pipeline::geometry::Frame::with_lens(src_w, src_h, settings, true, lens.as_deref());
        let ppl = frame.px_per_long(full_w);
        lightcraft_pipeline::spots::window_for_reads_checked(settings, &frame, full_w, full_h, ppl, window.clamped(full_w, full_h))?;
        job.request.window = Some(window);
        job.key ^= (window.x as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
            ^ (window.y as u64).rotate_left(7)
            ^ (window.w as u64).rotate_left(13)
            ^ (window.h as u64).rotate_left(19);
    }
    Some(job)
}

fn render_full(s: &mut Session, id: PhotoId, settings: &DevelopSettings, full_w: usize, full_h: usize, cmd: &str) -> Result<Rgba8> {
    lightcraft_pipeline::check_output_size(full_w, full_h).map_err(|e| bad(cmd, e))?;
    let job = s.preview_job(id, full_w, full_h, true, settings).ok_or_else(|| bad(cmd, format!("no such photo {}", id.0)))?;
    let result = job.run();
    s.cache_source_read_only(&result);
    result.rendered.map(|r| r.image).map_err(|e| bad(cmd, e))
}

/// The renderer's frame for the photo/draft the tiles were rendered with. A draft tile is refused
/// after the draft changes; a catalog tile is refused after the photo's version changes.
fn tile_frame(s: &Session, tile: &TileToken, expected: Option<&str>, cmd: &str) -> Result<lightcraft_pipeline::geometry::Frame> {
    let photo = live_photo(s, tile.photo_id, cmd)?;
    let settings = if let Some(draft_id) = tile.draft_id.as_deref() {
        let draft = s.agent.drafts.get(draft_id).ok_or_else(|| bad(cmd, format!("unknown draft `{draft_id}`")))?;
        if draft.photo_id != tile.photo_id {
            return Err(bad(cmd, "draft photo does not match the tiles"));
        }
        if Some(draft.revision) != tile.draft_revision {
            return Err(bad(cmd, "draft changed since this tile was rendered; preview a new tile"));
        }
        if let Some(expected) = expected {
            let current = photo_version_token(photo);
            if expected != current {
                return Err(bad(cmd, format!("photo {} version conflict: expected {expected}, actual {current}", tile.photo_id.0)));
            }
        }
        draft.settings.clone()
    } else {
        let current = photo_version_token(photo);
        if current != tile.version_token {
            return Err(bad(cmd, format!("photo {} version conflict: tile {}, actual {current}", tile.photo_id.0, tile.version_token)));
        }
        if let Some(expected) = expected
            && expected != current
        {
            return Err(bad(cmd, format!("photo {} version conflict: expected {expected}, actual {current}", tile.photo_id.0)));
        }
        (*photo.develop).clone()
    };
    let src_w = photo.width.max(1) as usize;
    let src_h = photo.height.max(1) as usize;
    Ok(lightcraft_pipeline::geometry::Frame::with_lens(src_w, src_h, &settings, true, photo.embedded_lens.as_deref()))
}

fn map_tile_point(tile: &TileToken, frame: &lightcraft_pipeline::geometry::Frame, point: [f64; 2], space: &str, cmd: &str) -> Result<[f64; 2]> {
    let (u, v) = if space == "px" {
        if point[0] < 0.0 || point[1] < 0.0 || point[0] > tile.output_w as f64 || point[1] > tile.output_h as f64 {
            return Err(bad(cmd, "pixel coordinates must lie inside the tile"));
        }
        (point[0] / tile.output_w.max(1) as f64, point[1] / tile.output_h.max(1) as f64)
    } else {
        if !(0.0..=1.0).contains(&point[0]) || !(0.0..=1.0).contains(&point[1]) {
            return Err(bad(cmd, "normalized coordinates must be in 0..=1"));
        }
        (point[0], point[1])
    };
    // The tile is a window of the cropped/straightened output; the renderer's frame maps output
    // pixels back to the photo's transformed (oriented, uncropped) normalized coordinates.
    let full_x = tile.region_px[0] as f64 + u * tile.region_px[2] as f64;
    let full_y = tile.region_px[1] as f64 + v * tile.region_px[3] as f64;
    let mapped = frame.out_to_norm(tile.image_w, tile.image_h).apply(Point::new(full_x, full_y));
    let (x, y) = (mapped.x, mapped.y);
    if !x.is_finite() || !y.is_finite() || !(-1e-6..=1.0 + 1e-6).contains(&x) || !(-1e-6..=1.0 + 1e-6).contains(&y) {
        return Err(bad(cmd, "mapped coordinates must stay in 0.0..=1.0"));
    }
    Ok([x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)])
}

fn heal_spot(p: &Value, target: [f64; 2], source: [f64; 2]) -> Result<Spot> {
    let mode = match opt_str(p, "mode", HEAL)?.unwrap_or("heal") {
        "heal" => SpotMode::Heal,
        "clone" => SpotMode::Clone,
        other => return Err(bad(HEAL, format!("`mode` must be heal or clone, not `{other}`"))),
    };
    Ok(Spot {
        mode,
        points: vec![Point::new(target[0], target[1])],
        size: f64_or(p, "radius", 0.02).clamp(SPOT_SIZE.0, SPOT_SIZE.1),
        feather: f64_or(p, "feather", 50.0).clamp(0.0, 100.0),
        opacity: f64_or(p, "opacity", 100.0).clamp(0.0, 100.0),
        source_offset: Some(Point::new(source[0] - target[0], source[1] - target[1])),
        auto_source: Some(false),
        sync: None,
    })
}

fn apply_to_draft(s: &mut Session, draft_id: &str, tile: &TileToken, spot: Spot, target_norm: [f64; 2], source_norm: [f64; 2]) -> Result<Value> {
    let draft = s.agent.drafts.get_mut(draft_id).ok_or_else(|| bad(HEAL, format!("unknown draft `{draft_id}`")))?;
    if draft.photo_id != tile.photo_id {
        return Err(bad(HEAL, "draft photo does not match the tiles"));
    }
    if Some(draft.revision) != tile.draft_revision {
        return Err(bad(HEAL, "draft changed since this tile was rendered; preview a new tile"));
    }
    draft.settings.spots.push(spot);
    draft.revision = draft.revision.saturating_add(1);
    Ok(json!({
        "photoId": tile.photo_id.0,
        "draftId": draft_id,
        "targetNorm": target_norm,
        "sourceNorm": source_norm,
        "spotCount": draft.settings.spots.len(),
    }))
}

fn apply_to_photo(
    s: &mut Session,
    tile: &TileToken,
    expected: Option<&str>,
    spot: Spot,
    target_norm: [f64; 2],
    source_norm: [f64; 2],
) -> Result<Value> {
    let photo = live_photo(s, tile.photo_id, HEAL)?;
    let current = photo_version_token(photo);
    if current != tile.version_token {
        return Err(bad(HEAL, format!("photo {} version conflict: tile {}, actual {current}", tile.photo_id.0, tile.version_token)));
    }
    if let Some(expected) = expected
        && expected != current
    {
        return Err(bad(HEAL, format!("photo {} version conflict: expected {expected}, actual {current}", tile.photo_id.0)));
    }
    let mut settings = (*photo.develop).clone();
    settings.spots.push(spot);
    let op = s.develop_op(tile.photo_id, settings, "Cross-Tile Heal").ok_or_else(|| bad(HEAL, format!("photo {} was not found", tile.photo_id.0)))?;
    s.commit("Cross-Tile Heal", op)?;
    let photo = live_photo(s, tile.photo_id, HEAL)?;
    Ok(json!({
        "photoId": tile.photo_id.0,
        "targetNorm": target_norm,
        "sourceNorm": source_norm,
        "spotCount": photo.develop.spots.len(),
        "versionToken": photo_version_token(photo),
    }))
}

fn four_nums(value: &Value, key: &str, cmd: &str) -> Result<[f64; 4]> {
    let a = value.as_array().filter(|a| a.len() == 4).ok_or_else(|| bad(cmd, format!("`{key}` must be [x, y, w, h]")))?;
    let mut out = [0.0; 4];
    for (i, item) in a.iter().enumerate() {
        out[i] = item.as_f64().filter(|n| n.is_finite()).ok_or_else(|| bad(cmd, format!("`{key}` must be four finite numbers")))?;
    }
    Ok(out)
}

fn point_param(p: &Value, key: &str, cmd: &str) -> Result<[f64; 2]> {
    let a = p.get(key).and_then(Value::as_array).filter(|a| a.len() == 2).ok_or_else(|| bad(cmd, format!("`{key}` must be [x, y]")))?;
    let x = a[0].as_f64().filter(|n| n.is_finite()).ok_or_else(|| bad(cmd, format!("`{key}` must be [x, y]")))?;
    let y = a[1].as_f64().filter(|n| n.is_finite()).ok_or_else(|| bad(cmd, format!("`{key}` must be [x, y]")))?;
    Ok([x, y])
}

fn require_str(p: &Value, key: &str, cmd: &str) -> Result<String> {
    opt_str(p, key, cmd)?.filter(|s| !s.is_empty()).map(str::to_string).ok_or_else(|| bad(cmd, format!("missing `{key}`")))
}

fn clamp_usize(p: &Value, key: &str, default: usize, min: usize, max: usize, cmd: &str) -> Result<usize> {
    match p.get(key).filter(|v| !v.is_null()) {
        None => Ok(default),
        Some(_) => Ok(super::index_req(p, key, cmd)?.clamp(min, max)),
    }
}

#[cfg(test)]
mod tests {
    use lightcraft_catalog::PhotoId;
    use serde_json::json;

    use super::*;
    use crate::Session;

    fn demo() -> Session {
        Session::with_demo()
    }

    fn two_ids(s: &Session) -> (u64, u64) {
        let mut ids: Vec<u64> = s.catalog.photos().filter(|p| !p.deleted).map(|p| p.id.0).collect();
        ids.sort_unstable();
        (ids[0], ids[1])
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn two_tiles_heal_maps_normalized_points_and_undoes() {
        let mut s = demo();
        let (id, _) = two_ids(&s);
        s.execute("library.select", &json!({"ids": [id]})).unwrap();
        let before_sel = s.selection.clone();
        let before_spots = s.catalog.photo(PhotoId(id)).unwrap().develop.spots.len();
        let undo_before = s.undo.len();
        let left = s.execute(TILE, &json!({"photoId": id, "rectNorm": [0.10, 0.10, 0.12, 0.12], "maxSize": 256, "format": "png"})).unwrap();
        let right = s.execute(TILE, &json!({"photoId": id, "rectNorm": [0.70, 0.70, 0.12, 0.12], "maxSize": 256, "format": "png"})).unwrap();
        assert_eq!(left["photoId"], id);
        assert!(left["tileId"].as_str().unwrap().starts_with("tile-"));
        let decoded = lightcraft_codecs::decode(
            &{
                let text = left["dataBase64"].as_str().unwrap();
                // decode via codecs after a tiny base64 walk
                const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
                let (mut out, mut acc, mut bits) = (Vec::new(), 0u32, 0u32);
                for c in text.bytes().take_while(|c| *c != b'=') {
                    acc = (acc << 6) | A.iter().position(|a| *a == c).unwrap() as u32;
                    bits += 6;
                    if bits >= 8 {
                        bits -= 8;
                        out.push((acc >> bits) as u8);
                        acc &= (1 << bits) - 1;
                    }
                }
                out
            },
            lightcraft_codecs::DecodeOptions::default(),
        )
        .unwrap();
        assert!(decoded.source_width > 0 && decoded.source_height > 0);

        let healed = s
            .execute(
                HEAL,
                &json!({
                    "targetTileId": left["tileId"],
                    "target": [0.5, 0.5],
                    "sourceTileId": right["tileId"],
                    "source": [0.25, 0.75],
                    "mode": "heal"
                }),
            )
            .unwrap();
        let tx = 0.10 + 0.5 * 0.12;
        let ty = 0.10 + 0.5 * 0.12;
        let sx = 0.70 + 0.25 * 0.12;
        let sy = 0.70 + 0.75 * 0.12;
        assert!(close(healed["targetNorm"][0].as_f64().unwrap(), tx));
        assert!(close(healed["targetNorm"][1].as_f64().unwrap(), ty));
        assert!(close(healed["sourceNorm"][0].as_f64().unwrap(), sx));
        assert!(close(healed["sourceNorm"][1].as_f64().unwrap(), sy));
        assert_eq!(healed["spotCount"], before_spots + 1);
        let spot = &s.catalog.photo(PhotoId(id)).unwrap().develop.spots[before_spots];
        assert_eq!(spot.auto_source, Some(false));
        assert!(close(spot.points[0].x, tx));
        assert!(close(spot.source_offset.unwrap().x, sx - tx));
        assert_eq!(s.undo.len(), undo_before + 1);
        assert_eq!(s.selection, before_sel);
        s.execute("edit.undo", &json!({})).unwrap();
        assert_eq!(s.catalog.photo(PhotoId(id)).unwrap().develop.spots.len(), before_spots);
    }

    #[test]
    fn draft_tiles_heal_inside_the_draft_only() {
        let mut s = demo();
        let (id, _) = two_ids(&s);
        let before_spots = s.catalog.photo(PhotoId(id)).unwrap().develop.spots.len();
        let undo_before = s.undo.len();
        let draft = s.execute("agent.draftOpen", &json!({"photoId": id})).unwrap();
        let a = s.execute(TILE, &json!({"draftId": draft["draftId"], "rectNorm": [0.05, 0.05, 0.10, 0.10], "maxSize": 128})).unwrap();
        let b = s.execute(TILE, &json!({"draftId": draft["draftId"], "rectPx": [200, 200, 80, 80], "maxSize": 128})).unwrap();
        assert_eq!(a["draftId"], draft["draftId"]);
        let healed = s
            .execute(
                HEAL,
                &json!({
                    "targetTileId": a["tileId"],
                    "target": [0.4, 0.6],
                    "sourceTileId": b["tileId"],
                    "source": [0.5, 0.5],
                    "coordSpace": "norm",
                    "mode": "clone"
                }),
            )
            .unwrap();
        assert_eq!(healed["draftId"], draft["draftId"]);
        assert_eq!(s.catalog.photo(PhotoId(id)).unwrap().develop.spots.len(), before_spots);
        assert_eq!(s.undo.len(), undo_before);
        let stored = s.agent.drafts.get(draft["draftId"].as_str().unwrap()).unwrap();
        assert_eq!(stored.settings.spots.len(), before_spots + 1);
        assert_eq!(stored.settings.spots.last().unwrap().mode, SpotMode::Clone);
    }

    #[test]
    fn mismatched_or_stale_tiles_are_rejected() {
        let mut s = demo();
        let (a, b) = two_ids(&s);
        let tile_a = s.execute(TILE, &json!({"photoId": a, "rectNorm": [0.1, 0.1, 0.1, 0.1], "maxSize": 128})).unwrap();
        let tile_b = s.execute(TILE, &json!({"photoId": b, "rectNorm": [0.1, 0.1, 0.1, 0.1], "maxSize": 128})).unwrap();
        let err = s
            .execute(HEAL, &json!({"targetTileId": tile_a["tileId"], "target": [0.5, 0.5], "sourceTileId": tile_b["tileId"], "source": [0.5, 0.5]}))
            .unwrap_err()
            .to_string();
        assert!(err.contains("same photo"), "{err}");

        let tile_a2 = s.execute(TILE, &json!({"photoId": a, "rectNorm": [0.3, 0.3, 0.1, 0.1], "maxSize": 128})).unwrap();
        s.execute("library.select", &json!({"ids": [a]})).unwrap();
        s.execute("develop.set", &json!({"control": "light.exposure", "value": 0.8})).unwrap();
        let spots_before = s.catalog.photo(PhotoId(a)).unwrap().develop.spots.len();
        let undo_before = s.undo.len();
        let stale = s
            .execute(HEAL, &json!({"targetTileId": tile_a["tileId"], "target": [0.5, 0.5], "sourceTileId": tile_a2["tileId"], "source": [0.4, 0.4]}))
            .unwrap_err()
            .to_string();
        assert!(stale.contains("version"), "{stale}");
        assert_eq!(s.catalog.photo(PhotoId(a)).unwrap().develop.spots.len(), spots_before);
        assert_eq!(s.undo.len(), undo_before);
    }

    #[test]
    fn cropped_photo_tiles_map_to_transformed_normalized_coordinates() {
        let mut s = demo();
        let (id, _) = two_ids(&s);
        s.execute("library.select", &json!({"ids": [id]})).unwrap();
        s.execute("crop.set", &json!({"rect": [0.5, 0.0, 1.0, 1.0]})).unwrap();
        let target = s.execute(TILE, &json!({"photoId": id, "rectNorm": [0.0, 0.0, 1.0, 1.0], "maxSize": 256, "format": "png"})).unwrap();
        let source = s.execute(TILE, &json!({"photoId": id, "rectNorm": [0.0, 0.0, 1.0, 1.0], "maxSize": 256, "format": "png"})).unwrap();
        let size = target["outputSize"].as_array().unwrap();
        let (w, h) = (size[0].as_f64().unwrap(), size[1].as_f64().unwrap());
        let healed = s
            .execute(
                HEAL,
                &json!({
                    "targetTileId": target["tileId"],
                    "target": [w / 2.0, h / 2.0],
                    "sourceTileId": source["tileId"],
                    "source": [w * 0.75, h / 2.0],
                    "coordSpace": "px"
                }),
            )
            .unwrap();
        assert!(close(healed["targetNorm"][0].as_f64().unwrap(), 0.75), "right-half crop centre is 0.75, not 0.5: {healed}");
        assert!(close(healed["targetNorm"][1].as_f64().unwrap(), 0.5), "{healed}");
        assert!(close(healed["sourceNorm"][0].as_f64().unwrap(), 0.875), "{healed}");
        let spot = s.catalog.photo(PhotoId(id)).unwrap().develop.spots.last().unwrap();
        assert!(close(spot.points[0].x, 0.75) && close(spot.points[0].y, 0.5), "spot stored in transformed coordinates: {:?}", spot.points[0]);
    }

    #[test]
    fn draft_tiles_are_invalidated_by_changes_and_honor_expected_version() {
        let mut s = demo();
        let (id, _) = two_ids(&s);
        let base = s.execute("agent.version", &json!({"id": id})).unwrap()["versions"][0]["versionToken"].as_str().unwrap().to_string();
        let draft = s.execute("agent.draftOpen", &json!({"photoId": id})).unwrap();
        let draft_id = draft["draftId"].as_str().unwrap().to_string();
        let a = s.execute(TILE, &json!({"draftId": draft_id, "rectNorm": [0.05, 0.05, 0.10, 0.10], "maxSize": 128})).unwrap();
        let b = s.execute(TILE, &json!({"draftId": draft_id, "rectNorm": [0.30, 0.30, 0.10, 0.10], "maxSize": 128})).unwrap();
        let heal = |expected: Value| {
            json!({
                "targetTileId": a["tileId"],
                "target": [0.5, 0.5],
                "sourceTileId": b["tileId"],
                "source": [0.5, 0.5],
                "expectedVersion": expected
            })
        };
        assert!(s.execute(HEAL, &heal(json!(7))).is_err(), "a wrong-typed expectedVersion is refused");
        let err = s.execute(HEAL, &heal(json!("stale"))).unwrap_err().to_string();
        assert!(err.contains("version conflict"), "{err}");
        assert!(s.agent.drafts.get(&draft_id).unwrap().settings.spots.is_empty());

        let healed = s.execute(HEAL, &heal(json!(base))).unwrap();
        assert_eq!(healed["spotCount"], 1);
        let err = s
            .execute(HEAL, &json!({"targetTileId": a["tileId"], "target": [0.5, 0.5], "sourceTileId": b["tileId"], "source": [0.5, 0.5]}))
            .unwrap_err()
            .to_string();
        assert!(err.contains("draft changed"), "the heal bumped the draft revision and made old tiles stale: {err}");

        s.execute("agent.draftUpdate", &json!({"draftId": draft_id, "values": {"light.exposure": 0.5}})).unwrap();
        let err = s
            .execute(HEAL, &json!({"targetTileId": a["tileId"], "target": [0.5, 0.5], "sourceTileId": b["tileId"], "source": [0.5, 0.5]}))
            .unwrap_err()
            .to_string();
        assert!(err.contains("draft changed"), "draftUpdate invalidates tiles rendered before it: {err}");

        let c = s.execute(TILE, &json!({"draftId": draft_id, "rectNorm": [0.05, 0.05, 0.10, 0.10], "maxSize": 128})).unwrap();
        let d = s.execute(TILE, &json!({"draftId": draft_id, "rectNorm": [0.30, 0.30, 0.10, 0.10], "maxSize": 128})).unwrap();
        let again =
            s.execute(HEAL, &json!({"targetTileId": c["tileId"], "target": [0.5, 0.5], "sourceTileId": d["tileId"], "source": [0.5, 0.5]})).unwrap();
        assert_eq!(again["spotCount"], 2);
    }
}
