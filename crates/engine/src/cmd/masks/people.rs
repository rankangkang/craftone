//! Materialize the chosen detections in one undo step after validating the entire request.
use super::{Mask, MaskComponent, MaskOp, MaskShape, Point, Result, Session, Value, ai_err, bad, json, masks_edit, seg_param, segment, str_param};

pub(super) fn list(s: &Session) -> Result<Value> {
    let Some(list) = s.people_candidates() else { return Ok(json!({"pending":false,"candidates":[]})) };
    let items: Vec<_> = list.candidates.iter().enumerate().map(|(i, c)| json!({"person":i+1,"bounds":c.bounds})).collect();
    Ok(json!({"batch":list.batch,"pending":list.pending,"source":list.source,"candidates":items}))
}

pub(super) fn create(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "mask.createPeople";
    let batch = str_param(p, "batch").ok_or_else(|| bad(C, "missing batch"))?;
    let list = s.people_candidates().filter(|l| l.batch == batch && !l.pending).ok_or_else(|| bad(C, "Find people again on this photo"))?;
    let requested = p
        .get("people")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty() && a.len() <= list.candidates.len())
        .ok_or_else(|| bad(C, "choose one or more detected people"))?;
    let separate = match p.get("separate") {
        Some(v) => v.as_bool().ok_or_else(|| bad(C, "separate must be a boolean"))?,
        None => true,
    };
    let mut chosen = std::collections::BTreeSet::new();
    for v in requested {
        let person = super::parse_mask_id(v, C)?;
        if person == 0 || person as usize > list.candidates.len() || !chosen.insert(person) {
            return Err(bad(C, "invalid or duplicate person number"));
        }
    }
    let part = part(p)?;
    let selections: Vec<_> = chosen.into_iter().map(|person| (person, list.candidates[person as usize - 1].seg.clone())).collect();
    let region = if let Some(key) = part {
        let text = concept(key)?;
        let id = s.active().ok_or_else(|| bad(C, "No active photo"))?;
        if let Some(seg) = stored_or_embedded(s, p, part)? {
            Some(seg)
        } else if s.segmenter.background {
            let params = json!({"batch":batch,"people":requested,"part":key,"separate":separate});
            segment(s, |s| s.segment_text_later(id, text, params))?;
            return Ok(json!({"pending":true}));
        } else {
            Some(segment(s, |s| s.segment_text(id, text))?.ok_or_else(|| ai_err("No matching person part found."))?)
        }
    } else {
        None
    };
    let mut groups: Vec<Vec<MaskComponent>> = vec![];
    for (person, seg) in selections {
        let seg = if let Some(region) = &region { intersect(&seg, region)? } else { seg };
        let parts = part.into_iter().map(str::to_string).collect();
        let component = MaskComponent { name: None, op: MaskOp::Add, invert: false, shape: MaskShape::People { person, parts, seg: Some(seg) } };
        if !separate && let Some(group) = groups.last_mut() {
            group.push(component);
        } else {
            groups.push(vec![component]);
        }
    }
    let mut ids = Vec::new();
    let adjust = crate::cmd::mask_effects::new_mask_adjust(s, "people");
    let mut reply = masks_edit(s, C, "Create People Masks", |masks, active| {
        let mut used: std::collections::HashSet<_> = masks.iter().map(|m| m.id).collect();
        let mut id = used.iter().max().copied().unwrap_or(0);
        for components in groups {
            loop {
                id = id.checked_add(1).unwrap_or(1);
                if used.insert(id) {
                    break;
                }
            }
            ids.push(id);
            masks.push(Mask { id, name: format!("Mask {id}"), components, adjust: adjust.clone(), ..Default::default() });
            *active = Some(id);
        }
        Ok(())
    })?;
    s.dismiss_people();
    reply["ids"] = json!(ids);
    Ok(reply)
}

/// Stable command key, English label, and concept prompt. Model inference stays
/// separate from UI translation, so changing the locale cannot change a selection.
pub const PERSON_PARTS: &[(&str, &str, &str)] = &[
    ("skin", "Skin", "human skin"),
    ("face", "Face", "human face"),
    ("faceSkin", "Face skin", "facial skin"),
    ("bodySkin", "Body skin", "exposed body skin"),
    ("hair", "Hair", "hair"),
    ("clothes", "Clothing", "clothing"),
    ("eyes", "Eyes", "human eyes"),
    ("eyebrows", "Eyebrows", "eyebrows"),
    ("nose", "Nose", "human nose"),
    ("lips", "Lips", "lips"),
    ("teeth", "Teeth", "teeth"),
    ("glasses", "Glasses", "eyeglasses"),
];

pub(super) fn concept(part: &str) -> Result<&'static str> {
    PERSON_PARTS.iter().find(|(key, _, _)| *key == part).map(|(_, _, text)| *text).ok_or_else(|| bad("mask.createPeople", "unknown person part"))
}

pub(super) fn part(p: &Value) -> Result<Option<&str>> {
    let Some(value) = p.get("part").filter(|v| !v.is_null()) else { return Ok(None) };
    let key = value.as_str().ok_or_else(|| bad("mask.createPeople", "part must be a string"))?;
    concept(key)?;
    Ok(Some(key))
}

pub(super) fn stored_or_embedded(s: &mut Session, p: &Value, part: Option<&str>) -> Result<Option<lightcraft_develop::SegMask>> {
    use lightcraft_pipeline::masks::MatteKind;
    if p.get("seg").is_some() {
        let stored = seg_param(p).filter(|g| g.rect.is_none() && g.logits().is_some_and(|v| v.iter().any(|&l| l > 0.)));
        return stored.map(Some).ok_or_else(|| ai_err("Invalid or empty people selection"));
    }
    let kind = match part {
        None => MatteKind::Person,
        Some("skin") => MatteKind::Skin,
        Some("hair") => MatteKind::Hair,
        Some("teeth") => MatteKind::Teeth,
        Some("glasses") => MatteKind::Glasses,
        _ => return Ok(None),
    };
    let id = s.active().ok_or_else(|| ai_err("No active photo"))?;
    let info = s.people_source(id)?;
    let orientation = s.develop_of(id).unwrap_or_default().orientation;
    Ok(info.mattes.as_deref().and_then(|m| m.selection(kind, orientation)))
}

// Work on the finer grid. The weaker of the two logits caps membership at
// each pixel. Never apply a whole-person mask if a part is missing.
fn intersect(person: &lightcraft_develop::SegMask, part: &lightcraft_develop::SegMask) -> Result<lightcraft_develop::SegMask> {
    use lightcraft_pipeline::masks::SegGrid;
    let side = person.side.max(part.side) as usize;
    let a = SegGrid::new(person).ok_or_else(|| ai_err("Invalid person mask"))?;
    let b = SegGrid::new(part).ok_or_else(|| ai_err("Invalid part mask"))?;
    let mut values = Vec::with_capacity(side * side);
    for i in 0..side * side {
        let p = Point::new(((i % side) as f64 + 0.5) / side as f64, ((i / side) as f64 + 0.5) / side as f64);
        values.push(a.logit(p).min(b.logit(p)));
    }
    if !values.iter().any(|&l| l > 0.0625) {
        return Err(ai_err("The part was not detected on every selected person. No masks created."));
    }
    Ok(lightcraft_develop::SegMask::from_logits(side, &values))
}
