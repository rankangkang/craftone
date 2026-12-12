//! Materialize the chosen detections in one undo step after validating the entire request.
use super::{Mask, MaskComponent, MaskOp, MaskShape, Result, Session, Value, bad, json, masks_edit, str_param};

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
    let mut groups: Vec<Vec<MaskComponent>> = vec![];
    for person in chosen {
        let seg = list.candidates[person as usize - 1].seg.clone();
        let component =
            MaskComponent { name: None, op: MaskOp::Add, invert: false, shape: MaskShape::People { person, parts: vec![], seg: Some(seg) } };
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
