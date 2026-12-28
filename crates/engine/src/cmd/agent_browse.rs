//! Independent agent browse sessions and numbered contact-sheet previews.
//!
//! These commands freeze a photo list and paginate it without changing the user's view, filter
//! or selection.

use lightcraft_catalog::{AlbumId, ColorLabel, Filter, Flag, Photo, PhotoId, RatingOp, Sort, SortKey};
use lightcraft_raster::Rgba8;
use serde_json::{Value, json};

use super::{CommandSpec, always, bad, cmd};
use crate::agent_state::{BrowseSession, bool_param, opt_str, photo_version_token};
use crate::{Result, Session};

const OPEN: &str = "agent.browseOpen";
const PAGE: &str = "agent.browsePage";
const CLOSE: &str = "agent.browseClose";
const SHEET: &str = "agent.contactSheet";

const PAGE_MIN: usize = 1;
const PAGE_MAX: usize = 64;
const PAGE_DEFAULT: usize = 16;
const SHEET_MAX: usize = 36;
const COL_MIN: usize = 1;
const COL_MAX: usize = 8;
const COL_DEFAULT: usize = 4;
const CELL_MIN: usize = 64;
const CELL_MAX: usize = 512;
const CELL_DEFAULT: usize = 256;
const CANVAS: [u8; 4] = [0x1e, 0x1e, 0x1e, 255];
const BADGE_BG: [u8; 4] = [0x12, 0x12, 0x12, 255];
const BADGE_FG: [u8; 4] = [255, 255, 255, 255];

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            read "agent.browseOpen",
            "Open Agent Browse Session",
            [],
            None,
            "{ids?: [u64], album?: u64, search?: String, minRating?: u8, flag?: String, label?: String, sort?: String, descending?: bool, pageSize?: usize} → {sessionId, total, pageSize, pageCount, cursor} — freezes matching photo ids; the user's view, filter and selection stay as they are",
            always,
            browse_open
        ),
        cmd!(
            read "agent.browsePage",
            "Page Agent Browse Session",
            [],
            None,
            "{sessionId: String, page?: usize, offset?: usize, limit?: usize, advance?: bool} → {sessionId, total, offset, limit, nextOffset, hasMore, items: [{index, photoId, fileName, rating, flag, label, versionToken, width, height}]} — `index` is 1-based within the page",
            always,
            browse_page
        ),
        cmd!(
            read "agent.browseClose",
            "Close Agent Browse Session",
            [],
            None,
            "{sessionId: String} → {closed: true}",
            always,
            browse_close
        ),
        cmd!(
            read "agent.contactSheet",
            "Agent Contact Sheet",
            [],
            None,
            "{sessionId?: String, page?: usize, ids?: [u64], columns?: usize, cellSize?: usize, format?: jpeg|png, quality?: u8} → {mimeType, dataBase64, width, height, columns, rows, cells: [{index, photoId, fileName, rectPx, rectNorm, rating, flag, versionToken}]} — numbered grid preview, at most 36 photos",
            always,
            contact_sheet
        ),
    ]
}

fn browse_open(s: &mut Session, p: &Value) -> Result<Value> {
    let page_size = clamp_usize(p, "pageSize", PAGE_DEFAULT, PAGE_MIN, PAGE_MAX, OPEN)?;
    let ids = freeze_ids(s, p)?;
    let total = ids.len();
    let page_count = page_count(total, page_size);
    let session_id = s.agent.alloc_browse_id();
    s.agent.browse.insert(session_id.clone(), BrowseSession { id: session_id.clone(), ids, page_size, cursor: 0 });
    Ok(json!({"sessionId": session_id, "total": total, "pageSize": page_size, "pageCount": page_count, "cursor": 0}))
}

fn browse_page(s: &mut Session, p: &Value) -> Result<Value> {
    let session_id = require_str(p, "sessionId", PAGE)?;
    let (total, page_size, cursor, ids, stored_id) = {
        let session = s.agent.browse.get(&session_id).ok_or_else(|| bad(PAGE, format!("unknown browse session `{session_id}`")))?;
        (session.ids.len(), session.page_size, session.cursor, session.ids.clone(), session.id.clone())
    };
    if stored_id != session_id {
        return Err(bad(PAGE, format!("unknown browse session `{session_id}`")));
    }
    let offset = page_offset(p, page_size, cursor, PAGE)?;
    let limit = match p.get("limit").filter(|v| !v.is_null()) {
        None => page_size,
        Some(_) => clamp_usize(p, "limit", page_size, PAGE_MIN, PAGE_MAX, PAGE)?,
    };
    let slice: Vec<PhotoId> = ids.iter().copied().skip(offset).take(limit).collect();
    let items = page_items(s, &slice);
    let next = offset.saturating_add(slice.len());
    if bool_param(p, "advance", PAGE)?.unwrap_or(false)
        && let Some(session) = s.agent.browse.get_mut(&session_id)
    {
        session.cursor = next.min(total);
    }
    Ok(json!({
        "sessionId": session_id,
        "total": total,
        "offset": offset,
        "limit": limit,
        "nextOffset": next,
        "hasMore": next < total,
        "items": items,
    }))
}

fn browse_close(s: &mut Session, p: &Value) -> Result<Value> {
    let session_id = require_str(p, "sessionId", CLOSE)?;
    if s.agent.browse.remove(&session_id).is_none() {
        return Err(bad(CLOSE, format!("unknown browse session `{session_id}`")));
    }
    Ok(json!({"sessionId": session_id, "closed": true}))
}

fn contact_sheet(s: &mut Session, p: &Value) -> Result<Value> {
    let columns = clamp_usize(p, "columns", COL_DEFAULT, COL_MIN, COL_MAX, SHEET)?;
    let cell = clamp_usize(p, "cellSize", CELL_DEFAULT, CELL_MIN, CELL_MAX, SHEET)?;
    let format = parse_format(p, "jpeg", SHEET)?;
    let quality = quality_or(p, 82, SHEET)?;
    let ids = sheet_ids(s, p)?;
    if ids.is_empty() {
        return Err(bad(SHEET, "no photos to place on the contact sheet"));
    }
    if ids.len() > SHEET_MAX {
        return Err(bad(SHEET, format!("a contact sheet holds at most {SHEET_MAX} photos")));
    }
    let rows = ids.len().div_ceil(columns);
    let width = columns.saturating_mul(cell);
    let height = rows.saturating_mul(cell);
    let mut canvas = Rgba8::filled(width, height, CANVAS);
    let mut cells = Vec::new();
    for (i, id) in ids.iter().copied().enumerate() {
        let col = i % columns;
        let row = i / columns;
        let x = col * cell;
        let y = row * cell;
        let photo = live_photo(s, id, SHEET)?.clone();
        let thumb = render_fit(s, id, cell, SHEET)?;
        blit_centered(&mut canvas, &thumb, x, y, cell);
        draw_badge(&mut canvas, x, y, cell, i + 1);
        cells.push(cell_json(i + 1, &photo, x, y, cell, width, height));
    }
    let (mime, bytes) = encode_image(&canvas, format, quality, SHEET)?;
    Ok(json!({
        "mimeType": mime,
        "dataBase64": craft_mime::transfer::base64(&bytes),
        "width": width,
        "height": height,
        "columns": columns,
        "rows": rows,
        "cells": cells,
    }))
}

fn freeze_ids(s: &Session, p: &Value) -> Result<Vec<PhotoId>> {
    if let Some(ids) = super::photo_ids(p, OPEN)? {
        return freeze_named(s, p, ids);
    }
    let filter = browse_filter(p)?;
    let sort = browse_sort(p)?;
    Ok(s.catalog.query(&filter, &sort))
}

fn freeze_named(s: &Session, p: &Value, ids: Vec<PhotoId>) -> Result<Vec<PhotoId>> {
    let filter = browse_filter(p)?;
    let mut kept = Vec::new();
    for id in ids {
        let photo = live_photo(s, id, OPEN)?;
        if filter.matches(photo, &s.catalog) {
            kept.push(id);
        }
    }
    if sort_requested(p) {
        let sort = browse_sort(p)?;
        kept.sort_by(|a, b| match (s.catalog.photo(*a), s.catalog.photo(*b)) {
            (Some(pa), Some(pb)) => sort.order(pa, pb),
            _ => a.cmp(b),
        });
    }
    Ok(kept)
}

fn browse_filter(p: &Value) -> Result<Filter> {
    let mut filter = Filter::default();
    if let Some(search) = opt_str(p, "search", OPEN)? {
        filter.text = search.to_string();
    }
    if let Some(album) = p.get("album").filter(|v| !v.is_null()) {
        let id = album.as_u64().ok_or_else(|| bad(OPEN, "`album` must be an album id"))?;
        filter.album = Some(AlbumId(id));
    }
    if let Some(rating) = p.get("minRating").filter(|v| !v.is_null()) {
        let n = rating.as_u64().ok_or_else(|| bad(OPEN, "`minRating` must be a whole number 0..5"))?;
        if n > 5 {
            return Err(bad(OPEN, "`minRating` must be a whole number 0..5"));
        }
        filter.rating = n as u8;
        filter.rating_op = RatingOp::AtLeast;
    }
    if let Some(flag) = opt_str(p, "flag", OPEN)? {
        filter.flag = Some(Flag::parse(flag).ok_or_else(|| bad(OPEN, "`flag` must be pick|reject|none"))?);
    }
    if let Some(label) = opt_str(p, "label", OPEN)? {
        if label.eq_ignore_ascii_case("none") {
            filter.unlabeled = true;
        } else {
            filter.label = Some(ColorLabel::parse(label).ok_or_else(|| bad(OPEN, "`label` must be red|yellow|green|blue|purple|none"))?);
        }
    }
    Ok(filter)
}

fn browse_sort(p: &Value) -> Result<Sort> {
    let mut sort = Sort::default();
    if let Some(name) = opt_str(p, "sort", OPEN)? {
        sort.key = parse_sort_key(name).ok_or_else(|| bad(OPEN, format!("unknown sort `{name}`")))?;
    }
    if let Some(desc) = p.get("descending").filter(|v| !v.is_null()) {
        let descending = desc.as_bool().ok_or_else(|| bad(OPEN, "`descending` must be true or false"))?;
        sort.ascending = !descending;
    }
    Ok(sort)
}

fn sort_requested(p: &Value) -> bool {
    p.get("sort").is_some_and(|v| !v.is_null()) || p.get("descending").is_some_and(|v| !v.is_null())
}

fn parse_sort_key(name: &str) -> Option<SortKey> {
    Some(match name {
        "captureDate" | "captured" => SortKey::CaptureDate,
        "importDate" | "imported" => SortKey::ImportDate,
        "editDate" | "edited" => SortKey::EditDate,
        "fileName" | "name" => SortKey::FileName,
        "rating" => SortKey::Rating,
        "flag" => SortKey::Flag,
        "colorLabel" | "label" => SortKey::ColorLabel,
        "extension" => SortKey::Extension,
        "fileModified" => SortKey::FileModified,
        "aspectRatio" => SortKey::AspectRatio,
        "fileSize" => SortKey::FileSize,
        "random" => SortKey::Random,
        _ => return None,
    })
}

fn page_offset(p: &Value, page_size: usize, cursor: usize, cmd: &str) -> Result<usize> {
    if p.get("offset").is_some_and(|v| !v.is_null()) {
        return index_or(p, "offset", cmd);
    }
    if p.get("page").is_some_and(|v| !v.is_null()) {
        let page = index_or(p, "page", cmd)?;
        return Ok(page.saturating_mul(page_size));
    }
    Ok(cursor)
}

fn page_items(s: &Session, ids: &[PhotoId]) -> Vec<Value> {
    ids.iter()
        .enumerate()
        .filter_map(|(i, id)| {
            let photo = s.catalog.photo(*id).filter(|p| !p.deleted)?;
            Some(json!({
                "index": i + 1,
                "photoId": photo.id.0,
                "fileName": photo.file_name,
                "rating": photo.rating,
                "flag": photo.flag,
                "label": photo.label,
                "versionToken": photo_version_token(photo),
                "width": photo.width,
                "height": photo.height,
            }))
        })
        .collect()
}

fn sheet_ids(s: &Session, p: &Value) -> Result<Vec<PhotoId>> {
    if let Some(ids) = super::photo_ids(p, SHEET)? {
        return Ok(ids.into_iter().filter(|id| is_live(s, *id)).collect());
    }
    let session_id = opt_str(p, "sessionId", SHEET)?.ok_or_else(|| bad(SHEET, "pass `sessionId` or `ids`"))?;
    let session = s.agent.browse.get(session_id).ok_or_else(|| bad(SHEET, format!("unknown browse session `{session_id}`")))?;
    let page = match p.get("page").filter(|v| !v.is_null()) {
        None => session.cursor / session.page_size.max(1),
        Some(_) => index_or(p, "page", SHEET)?,
    };
    let offset = page.saturating_mul(session.page_size);
    Ok(session.ids.iter().copied().skip(offset).take(session.page_size.min(SHEET_MAX)).filter(|id| is_live(s, *id)).collect())
}

/// Whether `id` still names a photo that can be shown (neither gone nor in Recently Deleted).
fn is_live(s: &Session, id: PhotoId) -> bool {
    s.catalog.photo(id).is_some_and(|photo| !photo.deleted)
}

fn cell_json(index: usize, photo: &Photo, x: usize, y: usize, cell: usize, width: usize, height: usize) -> Value {
    let wf = width.max(1) as f64;
    let hf = height.max(1) as f64;
    json!({
        "index": index,
        "photoId": photo.id.0,
        "fileName": photo.file_name,
        "rectPx": [x, y, cell, cell],
        "rectNorm": [x as f64 / wf, y as f64 / hf, cell as f64 / wf, cell as f64 / hf],
        "rating": photo.rating,
        "flag": photo.flag,
        "versionToken": photo_version_token(photo),
    })
}

fn render_fit(s: &mut Session, id: PhotoId, size: usize, cmd: &str) -> Result<Rgba8> {
    lightcraft_pipeline::check_output_size(size, size).map_err(|e| bad(cmd, e))?;
    let job = s.render_job(id, size, size, false, true).ok_or_else(|| bad(cmd, format!("no such photo {}", id.0)))?;
    let result = job.run();
    s.cache_source_read_only(&result);
    result.rendered.map(|r| r.image).map_err(|e| bad(cmd, e))
}

fn blit_centered(canvas: &mut Rgba8, src: &Rgba8, cell_x: usize, cell_y: usize, cell: usize) {
    let dx = cell_x + cell.saturating_sub(src.width) / 2;
    let dy = cell_y + cell.saturating_sub(src.height) / 2;
    for y in 0..src.height {
        for x in 0..src.width {
            let px = dx + x;
            let py = dy + y;
            if px < canvas.width && py < canvas.height {
                canvas.set(px, py, src.get(x, y));
            }
        }
    }
}

fn draw_badge(canvas: &mut Rgba8, cell_x: usize, cell_y: usize, cell: usize, number: usize) {
    let scale = (cell / 64).max(1);
    let digits = number.to_string();
    let glyph_w = 5 * scale;
    let glyph_h = 7 * scale;
    let gap = scale;
    let pad = scale.max(2);
    let text_w = digits.len() * glyph_w + digits.len().saturating_sub(1) * gap;
    let box_w = (text_w + pad * 2).min(cell);
    let box_h = (glyph_h + pad * 2).min(cell);
    fill_rect(canvas, cell_x, cell_y, box_w, box_h, BADGE_BG);
    let mut x = cell_x + pad;
    let y = cell_y + pad;
    for ch in digits.chars() {
        if let Some(bits) = digit_bits(ch) {
            draw_glyph(canvas, x, y, scale, bits);
        }
        x += glyph_w + gap;
    }
}

fn draw_glyph(canvas: &mut Rgba8, x0: usize, y0: usize, scale: usize, bits: [u8; 7]) {
    for (row, mask) in bits.iter().copied().enumerate() {
        for col in 0..5 {
            if mask & (1 << (4 - col)) == 0 {
                continue;
            }
            fill_rect(canvas, x0 + col * scale, y0 + row * scale, scale, scale, BADGE_FG);
        }
    }
}

fn fill_rect(img: &mut Rgba8, x0: usize, y0: usize, w: usize, h: usize, color: [u8; 4]) {
    for y in y0..y0.saturating_add(h).min(img.height) {
        for x in x0..x0.saturating_add(w).min(img.width) {
            img.set(x, y, color);
        }
    }
}

/// 5×7 bitmap rows for digits `0`–`9`; each row uses the low 5 bits, MSB left.
fn digit_bits(ch: char) -> Option<[u8; 7]> {
    Some(match ch {
        '0' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111],
        '3' => [0b01110, 0b10001, 0b00001, 0b00110, 0b00001, 0b10001, 0b01110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b01110, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110],
        _ => return None,
    })
}

pub(super) fn encode_image(img: &Rgba8, format: ImageFormat, quality: u8, cmd: &str) -> Result<(&'static str, Vec<u8>)> {
    match format {
        ImageFormat::Png => {
            let bytes = lightcraft_codecs::encode_png(&lightcraft_codecs::EncodeImage::rgba8(img), &lightcraft_codecs::EncodeMeta::default())
                .map_err(|e| bad(cmd, format!("PNG: {e}")))?;
            Ok(("image/png", bytes))
        }
        ImageFormat::Jpeg => {
            let bytes = lightcraft_codecs::encode_jpeg(
                &lightcraft_codecs::EncodeImage::rgba8(img),
                quality,
                lightcraft_codecs::ChromaSubsampling::S420,
                &lightcraft_codecs::EncodeMeta::default(),
            )
            .map_err(|e| bad(cmd, format!("JPEG: {e}")))?;
            Ok(("image/jpeg", bytes))
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum ImageFormat {
    Jpeg,
    Png,
}

pub(super) fn parse_format(p: &Value, default: &str, cmd: &str) -> Result<ImageFormat> {
    match opt_str(p, "format", cmd)?.unwrap_or(default) {
        "jpeg" | "jpg" => Ok(ImageFormat::Jpeg),
        "png" => Ok(ImageFormat::Png),
        other => Err(bad(cmd, format!("`format` must be jpeg or png, not `{other}`"))),
    }
}

pub(super) fn quality_or(p: &Value, default: u8, cmd: &str) -> Result<u8> {
    match p.get("quality").filter(|v| !v.is_null()) {
        None => Ok(default),
        Some(v) => {
            let n = v.as_u64().or_else(|| v.as_f64().filter(|n| n.fract() == 0.0).map(|n| n as u64));
            match n {
                Some(n) if (1..=100).contains(&n) => Ok(n as u8),
                _ => Err(bad(cmd, "`quality` must be a whole number 1..100")),
            }
        }
    }
}

pub(super) fn live_photo<'a>(s: &'a Session, id: PhotoId, cmd: &str) -> Result<&'a Photo> {
    match s.catalog.photo(id) {
        Some(photo) if !photo.deleted => Ok(photo),
        Some(_) => Err(bad(cmd, format!("photo {} is in Recently Deleted", id.0))),
        None => Err(bad(cmd, format!("photo {} was not found", id.0))),
    }
}

fn require_str(p: &Value, key: &str, cmd: &str) -> Result<String> {
    opt_str(p, key, cmd)?.filter(|s| !s.is_empty()).map(str::to_string).ok_or_else(|| bad(cmd, format!("missing `{key}`")))
}

fn clamp_usize(p: &Value, key: &str, default: usize, min: usize, max: usize, cmd: &str) -> Result<usize> {
    match p.get(key).filter(|v| !v.is_null()) {
        None => Ok(default),
        Some(_) => {
            let n = index_or(p, key, cmd)?;
            Ok(n.clamp(min, max))
        }
    }
}

fn index_or(p: &Value, key: &str, cmd: &str) -> Result<usize> {
    super::index_req(p, key, cmd)
}

fn page_count(total: usize, page_size: usize) -> usize {
    if total == 0 { 0 } else { total.div_ceil(page_size.max(1)) }
}

#[cfg(test)]
mod tests {
    use lightcraft_catalog::{Filter, PhotoId};
    use serde_json::json;

    use super::*;
    use crate::Session;

    fn demo() -> Session {
        Session::with_demo()
    }

    fn ids(s: &Session, n: usize) -> Vec<u64> {
        let mut ids: Vec<u64> = s.catalog.photos().filter(|photo| !photo.deleted).map(|photo| photo.id.0).collect();
        ids.sort_unstable();
        ids.into_iter().take(n).collect()
    }

    fn decode_srgb(bytes: &[u8]) -> Rgba8 {
        lightcraft_codecs::decode(bytes, lightcraft_codecs::DecodeOptions::default()).expect("decode").to_srgb8()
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

    #[test]
    fn browse_session_freezes_ids_and_leaves_the_view_alone() {
        let mut s = demo();
        let all = ids(&s, 6);
        s.execute("library.select", &json!({"ids": [all[0], all[1]]})).unwrap();
        s.execute("library.filter", &json!({"rating": 0})).unwrap();
        let before_sel = s.selection.clone();
        let before_filter = s.filter.clone();
        let before_source = s.source;
        let opened = s.execute(OPEN, &json!({"ids": all, "pageSize": 2})).unwrap();
        assert_eq!(opened["sessionId"], "browse-1");
        assert_eq!(opened["total"], 6);
        assert_eq!(opened["pageSize"], 2);
        assert_eq!(opened["pageCount"], 3);
        assert_eq!(opened["cursor"], 0);
        assert_eq!(s.selection, before_sel);
        assert_eq!(s.filter, before_filter);
        assert_eq!(s.source, before_source);

        s.execute("library.filter", &json!({"rating": 5, "ratingOp": "exactly"})).unwrap();
        s.execute("library.select", &json!({"ids": [all[5]]})).unwrap();
        s.execute("photo.rate", &json!({"ids": [all[2]], "rating": 4})).unwrap();
        let after_filter = s.filter.clone();
        let after_sel = s.selection.clone();

        let page0 = s.execute(PAGE, &json!({"sessionId": "browse-1"})).unwrap();
        assert_eq!(page0["items"].as_array().unwrap().len(), 2);
        assert_eq!(page0["items"][0]["photoId"], all[0]);
        assert_eq!(page0["items"][0]["index"], 1);
        assert_eq!(page0["items"][1]["index"], 2);
        assert_eq!(page0["hasMore"], true);
        let page1 = s.execute(PAGE, &json!({"sessionId": "browse-1", "page": 1})).unwrap();
        assert_eq!(page1["items"][0]["photoId"], all[2]);
        assert_eq!(page1["offset"], 2);
        let advanced = s.execute(PAGE, &json!({"sessionId": "browse-1", "advance": true})).unwrap();
        assert_eq!(advanced["offset"], 0);
        let next = s.execute(PAGE, &json!({"sessionId": "browse-1"})).unwrap();
        assert_eq!(next["offset"], 2);
        assert_eq!(s.filter, after_filter);
        assert_eq!(s.selection, after_sel);
        assert_ne!(s.filter, Filter::default());

        s.execute(CLOSE, &json!({"sessionId": "browse-1"})).unwrap();
        assert!(s.execute(PAGE, &json!({"sessionId": "browse-1"})).is_err());
        assert_eq!(s.selection, after_sel);
    }

    #[test]
    fn browse_open_query_does_not_change_filter_or_selection() {
        let mut s = demo();
        let before_sel = s.selection.clone();
        let before_filter = s.filter.clone();
        let opened = s.execute(OPEN, &json!({"minRating": 0, "pageSize": 4, "sort": "fileName", "descending": false})).unwrap();
        assert!(opened["total"].as_u64().unwrap() >= 4);
        assert_eq!(s.selection, before_sel);
        assert_eq!(s.filter, before_filter);
        let page = s.execute(PAGE, &json!({"sessionId": opened["sessionId"], "limit": 4})).unwrap();
        assert_eq!(page["items"].as_array().unwrap().len(), 4);
        assert_eq!(s.selection, before_sel);
        assert_eq!(s.filter, before_filter);
    }

    #[test]
    fn contact_sheet_returns_numbered_cells_and_a_decodable_image() {
        let mut s = demo();
        let all = ids(&s, 4);
        s.execute("library.select", &json!({"ids": [all[0]]})).unwrap();
        let before_sel = s.selection.clone();
        let before_filter = s.filter.clone();
        let sheet = s.execute(SHEET, &json!({"ids": all, "columns": 2, "cellSize": 64, "format": "png"})).unwrap();
        assert_eq!(sheet["mimeType"], "image/png");
        assert_eq!(sheet["columns"], 2);
        assert_eq!(sheet["rows"], 2);
        assert_eq!(sheet["width"], 128);
        assert_eq!(sheet["height"], 128);
        let cells = sheet["cells"].as_array().unwrap();
        assert_eq!(cells.len(), 4);
        for (i, cell) in cells.iter().enumerate() {
            assert_eq!(cell["index"], i + 1);
            assert_eq!(cell["photoId"], all[i]);
            let rect = cell["rectPx"].as_array().unwrap();
            assert_eq!(rect[2], 64);
            assert_eq!(rect[3], 64);
        }
        // cells tile the canvas without overlapping
        assert_eq!(cells[0]["rectPx"], json!([0, 0, 64, 64]));
        assert_eq!(cells[1]["rectPx"], json!([64, 0, 64, 64]));
        assert_eq!(cells[2]["rectPx"], json!([0, 64, 64, 64]));
        let img = decode_srgb(&decode_b64(sheet["dataBase64"].as_str().unwrap()));
        assert_eq!((img.width, img.height), (128, 128));
        for cell in cells {
            let rect = cell["rectPx"].as_array().unwrap();
            let x = rect[0].as_u64().unwrap() as usize;
            let y = rect[1].as_u64().unwrap() as usize;
            let mut bright = 0usize;
            for py in y..y + 12 {
                for px in x..x + 16 {
                    let p = img.get(px, py);
                    if p[0] > 200 && p[1] > 200 && p[2] > 200 {
                        bright += 1;
                    }
                }
            }
            assert!(bright > 4, "badge {} should paint white pixels in the cell corner", cell["index"]);
        }
        assert_eq!(s.selection, before_sel);
        assert_eq!(s.filter, before_filter);

        let jpeg = s.execute(SHEET, &json!({"ids": [all[0]], "columns": 1, "cellSize": 64, "format": "jpeg"})).unwrap();
        assert_eq!(jpeg["mimeType"], "image/jpeg");
        let decoded = decode_srgb(&decode_b64(jpeg["dataBase64"].as_str().unwrap()));
        assert_eq!((decoded.width, decoded.height), (64, 64));
        let _ = PhotoId(all[0]);
    }

    #[test]
    fn contact_sheet_can_follow_a_browse_page() {
        let mut s = demo();
        let opened = s.execute(OPEN, &json!({"pageSize": 3, "sort": "fileName"})).unwrap();
        let sheet = s.execute(SHEET, &json!({"sessionId": opened["sessionId"], "page": 0, "columns": 3, "cellSize": 64, "format": "png"})).unwrap();
        assert_eq!(sheet["cells"].as_array().unwrap().len(), 3);
        let page = s.execute(PAGE, &json!({"sessionId": opened["sessionId"]})).unwrap();
        assert_eq!(sheet["cells"][0]["photoId"], page["items"][0]["photoId"]);
        assert_eq!(sheet["cells"][0]["index"], 1);
    }

    #[test]
    fn contact_sheet_skips_trashed_photos_instead_of_aborting() {
        let mut s = demo();
        let all = ids(&s, 4);
        let opened = s.execute(OPEN, &json!({"ids": all, "pageSize": 4})).unwrap();
        s.execute("photo.delete", &json!({"ids": [all[1]]})).unwrap();
        let sheet = s.execute(SHEET, &json!({"sessionId": opened["sessionId"], "page": 0, "columns": 3, "cellSize": 64, "format": "png"})).unwrap();
        let cells = sheet["cells"].as_array().unwrap();
        assert_eq!(cells.len(), 3, "the trashed photo is skipped, not fatal");
        assert_eq!(cells.iter().map(|c| c["photoId"].as_u64().unwrap()).collect::<Vec<_>>(), vec![all[0], all[2], all[3]]);
        let direct = s.execute(SHEET, &json!({"ids": [all[0], all[1], all[2]], "columns": 2, "cellSize": 64, "format": "png"})).unwrap();
        assert_eq!(direct["cells"].as_array().unwrap().len(), 2, "explicit ids skip a trashed photo too");
        let err = s.execute(SHEET, &json!({"ids": [all[1]], "columns": 1})).unwrap_err().to_string();
        assert!(err.contains("no photos"), "{err}");
    }

    #[test]
    fn wrong_typed_browse_parameters_are_refused() {
        let mut s = demo();
        let id = ids(&s, 1)[0];
        for params in [json!({"search": 5}), json!({"flag": true}), json!({"label": 2}), json!({"sort": 9}), json!({"pageSize": "4"})] {
            let err = s.execute(OPEN, &params).unwrap_err();
            assert!(matches!(err, crate::EngineError::BadParams { .. }), "{params}: {err}");
        }
        let opened = s.execute(OPEN, &json!({"ids": [id]})).unwrap();
        assert!(s.execute(PAGE, &json!({"sessionId": opened["sessionId"], "advance": "yes"})).is_err());
        assert!(s.execute(SHEET, &json!({"ids": [id], "format": 1})).is_err());
    }
}
