use super::{CommandSpec, always, bad, cmd, has_selection, photo_id};
use crate::{Result, Session};
use lightcraft_catalog::{Op, Photo, PhotoId, pairs::OriginalKind};
use serde_json::{Value, json};

fn originals<'a>(s: &'a Session, p: &Value, c: &str) -> Result<(&'a Photo, &'a Photo)> {
    let ids = s.targets(p)?;
    let [first, second] = ids.as_slice() else { return Err(bad(c, "Select exactly two originals")) };
    let get = |&id: &PhotoId| s.catalog.photo(id).map(AsRef::as_ref).ok_or_else(|| bad(c, "Unknown photo"));
    let (a, b) = (get(first)?, get(second)?);
    match (a.original_kind(), b.original_kind()) {
        (Some(OriginalKind::Raw), Some(OriginalKind::Jpeg)) => Ok((a, b)),
        (Some(OriginalKind::Jpeg), Some(OriginalKind::Raw)) => Ok((b, a)),
        _ => Err(bad(c, "Choose a RAW and a JPEG from the library")),
    }
}

fn inspect(s: &mut Session, p: &Value) -> Result<Value> {
    let c = "photo.pairInfo";
    let id = photo_id(p, c)?.or(s.active()).ok_or_else(|| bad(c, "Choose an original"))?;
    let current = s.catalog.photo(id).ok_or_else(|| bad(c, "Unknown photo"))?;
    let describe = |photo: &Photo| {
        json!({"id":photo.id,"name":photo.file_name,"format":photo.format,"captured":photo.captured,"camera":photo.meta.camera,
        "deleted":photo.deleted,"width":photo.width,"height":photo.height,"eligible":photo.original_kind().is_some() && !photo.deleted})
    };
    let other = s.catalog.paired_original(id).and_then(|id| s.catalog.photo(id));
    Ok(json!({"original":describe(current),"partner":other.map(|x|describe(x)),"conflict":other.is_some_and(|x|current.capture_conflicts(x))}))
}

fn link(s: &mut Session, p: &Value) -> Result<Value> {
    let c = "photo.pairOriginals";
    let (raw, jpeg) = originals(s, p, c)?;
    if raw.deleted || jpeg.deleted {
        return Err(bad(c, "Restore both photos before pairing"));
    }
    if [raw.id, jpeg.id].iter().any(|&id| s.catalog.paired_original(id).is_some()) {
        return Err(bad(c, "Unpair the existing originals first"));
    }
    let conflict = raw.capture_conflicts(jpeg);
    let (raw, jpeg) = (raw.id, jpeg.id);
    let preview = match p.get("preview") {
        None => false,
        Some(Value::Bool(b)) => *b,
        _ => return Err(bad(c, "Expected a boolean preview option")),
    };
    if !preview {
        if conflict && p.get("confirmMismatch").and_then(Value::as_bool) != Some(true) {
            return Err(bad(c, "Capture details differ. Review both originals and set confirmMismatch to pair them."));
        }
        s.commit("Pair originals", Op::PairOriginals { raw, jpeg, linked: true })?;
    }
    Ok(json!({"raw":raw,"jpeg":jpeg,"conflict":conflict,"changed":!preview}))
}

fn unlink(s: &mut Session, p: &Value) -> Result<Value> {
    let (raw, jpeg) = originals(s, p, "photo.unpairOriginals")?;
    let (raw, jpeg) = (raw.id, jpeg.id);
    s.commit("Unpair originals", Op::PairOriginals { raw, jpeg, linked: false })?;
    Ok(json!({"raw":raw,"jpeg":jpeg,"changed":true}))
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(query "photo.pairInfo","Check Paired Original",["Photo","RAW and JPEG"],None,"{id?} → {original,partner?,conflict} — inspect the active photo or the given original",always,inspect),
        CommandSpec {
            explicit_targets: true,
            ..cmd!(
                "photo.pairOriginals",
                "Pair Selected Originals",
                ["Photo", "RAW and JPEG"],
                None,
                "{ids?:[id,id],preview?,confirmMismatch?} → {raw,jpeg,conflict,changed} — keep edits independent",
                has_selection,
                link
            )
        },
        CommandSpec {
            explicit_targets: true,
            ..cmd!(
                "photo.unpairOriginals",
                "Unpair Selected Originals",
                ["Photo", "RAW and JPEG"],
                None,
                "{ids?:[id,id]} — remove only this exact association",
                has_selection,
                unlink
            )
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use lightcraft_catalog::{MediaKind, Source};
    fn add(s: &mut Session, path: &str, kind: MediaKind, iso: u32, rating: u8) -> PhotoId {
        let id = s.catalog.alloc_photo_id();
        let mut p = Photo::new(id, Source::File { path: path.into() }, path, if kind == MediaKind::Raw { "DNG" } else { "JPEG" }, 9, 6, "2026-01-01");
        p.kind = kind;
        p.meta.iso = Some(iso);
        p.rating = rating;
        let mut settings = (*p.develop).clone();
        settings.light.exposure = f64::from(rating) / 2.;
        p.develop = std::sync::Arc::new(settings);
        s.catalog.apply(Op::AddPhoto { photo: Box::new(p) }).unwrap();
        id
    }
    #[test]
    fn manual_pairs_require_review_and_unpair_does_not_touch_either_edit() {
        let mut s = Session::new();
        let a = add(&mut s, "raw/photo.dng", MediaKind::Raw, 100, 1);
        let b = add(&mut s, "jpg/view.jpg", MediaKind::Image, 200, 3);
        let d = add(&mut s, "jpg/other.jpg", MediaKind::Image, 100, 2);
        let before = s.catalog.to_snapshot();
        let preview = s.execute("photo.pairOriginals", &json!({"ids":[b,a],"preview":true})).unwrap();
        assert_eq!(preview["conflict"], true);
        assert!(s.execute("photo.pairOriginals", &json!({"ids":[a,b]})).is_err());
        assert_eq!(s.catalog.to_snapshot(), before);
        s.execute("photo.pairOriginals", &json!({"ids":[b,a],"confirmMismatch":true})).unwrap();
        assert_eq!(s.execute("photo.pairInfo", &json!({"id":b})).unwrap()["partner"]["id"], json!(a));
        assert!(s.execute("photo.pairOriginals", &json!({"ids":[d,a]})).is_err());
        assert!(s.execute("photo.unpairOriginals", &json!({"ids":[a,d]})).is_err());
        s.execute("photo.unpairOriginals", &json!({"ids":[a,b]})).unwrap();
        assert_eq!(s.catalog.to_snapshot(), before);
        s.execute("edit.undo", &json!({})).unwrap();
        assert_eq!(s.catalog.paired_original(a), Some(b));
    }
    #[test]
    fn automatic_pair_preview_finds_a_peer_outside_selection_without_changing_it() {
        let mut s = Session::new();
        let a = add(&mut s, "raw/photo.dng", MediaKind::Raw, 100, 1);
        let b = add(&mut s, "raw/photo.jpg", MediaKind::Image, 100, 4);
        let r = s.execute("photo.autoPair", &json!({"id":a,"preview":true})).unwrap();
        assert_eq!(r["pairs"], json!([[a, b]]));
        assert_eq!(s.catalog.paired_original(a), None);
        s.execute("photo.autoPair", &json!({"id":a})).unwrap();
        assert_eq!(s.catalog.paired_original(a), Some(b));
        assert_eq!(s.execute("photo.autoPair", &json!({"id":a})).unwrap()["changed"], 0);
        s.execute("edit.undo", &json!({})).unwrap();
        assert_eq!(s.catalog.paired_original(b), None);
    }
}
