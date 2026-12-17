//! Organizing commands: stacks (group, ungroup, set top, expand/collapse, auto-stack by capture
//! time) and virtual copies.

use lightcraft_catalog::{HistoryStep, Op, PhotoId, Stack, StackId};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

use super::{CommandSpec, always, bad, bool_or, cmd, f64_or, has_selection, str_param};
use crate::{Result, Selection, Session};

/// Stacks containing any of `targets`, in first-seen order.
fn stacks_of(s: &Session, targets: &[PhotoId]) -> Vec<StackId> {
    let mut v = Vec::new();
    for t in targets {
        if let Some(st) = s.catalog.stack_of(*t)
            && !v.contains(&st.id)
        {
            v.push(st.id);
        }
    }
    v
}

fn in_stack(s: &Session) -> std::result::Result<(), String> {
    has_selection(s)?;
    if stacks_of(s, &s.selected()).is_empty() { Err("no stacked photo selected".into()) } else { Ok(()) }
}

fn has_stacks(s: &Session) -> std::result::Result<(), String> {
    if s.catalog.stacks().next().is_none() { Err("no stacks".into()) } else { Ok(()) }
}

fn commit_ops(s: &mut Session, label: &str, ops: Vec<Op>) -> Result<usize> {
    let n = ops.len();
    if n > 0 {
        s.commit(label, Op::Batch { ops })?;
    }
    Ok(n)
}

/// After collapsing, keep the active photo visible (move it to its stack's top).
fn fix_active(s: &mut Session) {
    let vis = s.visible_cloned();
    if let Some(a) = s.selection.active
        && !vis.contains(&a)
        && let Some(st) = s.catalog.stack_of(a)
    {
        let top = vis.iter().copied().find(|p| st.photos.contains(p)).unwrap_or(st.top());
        s.selection = Selection::single(top);
    }
}

fn set_collapsed(s: &mut Session, stacks: Vec<StackId>, collapsed: bool, label: &str) -> Result<Value> {
    let ops = s.catalog.set_collapsed_ops(&stacks, collapsed);
    let n = commit_ops(s, label, ops)?;
    if collapsed {
        fix_active(s);
    }
    Ok(json!({"changed": n}))
}

/// "Copy 3" → 3.
fn copy_number(name: Option<&str>) -> u32 {
    name.and_then(|n| n.strip_prefix("Copy ")).and_then(|n| n.trim().parse().ok()).unwrap_or(0)
}

/// Resolve every requested name before creating copies, so an exhausted counter cannot leave a
/// partially completed batch. Explicit names do not depend on the numeric sequence.
fn virtual_copy_names(s: &Session, targets: &[PhotoId], name: Option<&str>) -> Result<Vec<Option<String>>> {
    if let Some(name) = name {
        return Ok(targets.iter().map(|id| s.catalog.photo(*id).map(|_| name.to_string())).collect());
    }

    let mut last_by_master = HashMap::new();
    for id in targets {
        if let Some(photo) = s.catalog.photo(*id) {
            last_by_master.entry(photo.copy_of.unwrap_or(*id)).or_insert(0_u32);
        }
    }
    for photo in s.catalog.photos() {
        if let Some(master) = photo.copy_of
            && let Some(last) = last_by_master.get_mut(&master)
        {
            *last = (*last).max(copy_number(photo.copy_name.as_deref()));
        }
    }

    targets
        .iter()
        .map(|id| {
            let Some(photo) = s.catalog.photo(*id) else { return Ok(None) };
            let master = photo.copy_of.unwrap_or(*id);
            let last = last_by_master.get_mut(&master).ok_or_else(|| bad("photo.virtualCopy", "could not resolve the virtual-copy master"))?;
            let number = last.checked_add(1).ok_or_else(|| {
                bad("photo.virtualCopy", format!("default virtual-copy numbering is exhausted for master {}; provide an explicit name", master.0))
            })?;
            *last = number;
            Ok(Some(format!("Copy {number}")))
        })
        .collect()
}

/// Resolve a named source before creating anything. Indices refer to the same order
/// as history.list, even when a panel displays newest first.
fn copy_source(s: &Session, targets: &[PhotoId], p: &Value) -> Result<Option<std::sync::Arc<lightcraft_develop::DevelopSettings>>> {
    let c = "photo.virtualCopy";
    let history = match (p.get("historyIndex"), p.get("versionIndex")) {
        (None, None) => return Ok(None),
        (Some(_), None) => true,
        (None, Some(_)) => false,
        _ => return Err(bad(c, "Choose either a history step or a version")),
    };
    let [id] = targets else { return Err(bad(c, "Choose one source photo")) };
    let photo = s.catalog.photo(*id).ok_or_else(|| bad(c, "Unknown source photo"))?;
    let key = if history { "historyIndex" } else { "versionIndex" };
    let index = super::index_req(p, key, c)?;
    let value = if history { photo.history.get(index).map(|h| h.settings.clone()) } else { photo.versions.get(index).map(|v| v.settings.clone()) };
    value.map(Some).ok_or_else(|| bad(c, format!("No saved settings at {key} {index}")))
}

/// Create one virtual copy of `src`: a new photo sharing its file, with the same settings and
/// metadata, added to the same albums and stacked right after it (the stack is expanded so the
/// copy is visible). `name` is resolved by the command before any copies are created.
/// Insert each source's copies after its first occurrence, newest first as for successive copies.
fn insert_virtual_copies(members: &[PhotoId], copies: &HashMap<PhotoId, Vec<PhotoId>>) -> Option<Vec<PhotoId>> {
    let first = members.iter().position(|id| copies.contains_key(id))?;
    let mut expanded = members[..first].to_vec();
    let mut inserted = HashSet::new();
    for &id in &members[first..] {
        expanded.push(id);
        if let Some(new) = copies.get(&id)
            && inserted.insert(id)
        {
            expanded.extend(new.iter().rev().copied());
        }
    }
    Some(expanded)
}

fn virtual_copies(
    s: &mut Session,
    targets: &[PhotoId],
    name: Option<&str>,
    from: Option<&std::sync::Arc<lightcraft_develop::DevelopSettings>>,
) -> Result<Vec<PhotoId>> {
    let names = virtual_copy_names(s, targets, name)?;
    let mut made = Vec::new();
    let mut copies = HashMap::<PhotoId, Vec<PhotoId>>::new();
    let mut sources = Vec::new();
    let mut ops = Vec::new();
    for (&src, name) in targets.iter().zip(names) {
        let Some(name) = name else { continue };
        let Some(orig) = s.catalog.photo(src).cloned() else { continue };
        let id = s.catalog.alloc_photo_id();
        let mut copy = (*orig).clone();
        copy.id = id;
        copy.copy_of = Some(orig.copy_of.unwrap_or(src));
        copy.copy_name = Some(name);
        copy.versions.clear();
        copy.history_cursor = None;
        copy.earlier_edits.clear();
        if let Some(settings) = from {
            copy.develop = settings.clone();
        }
        copy.history = vec![HistoryStep { label: "Virtual Copy".into(), settings: copy.develop.clone() }];
        copy.deleted = false;
        ops.push(Op::AddPhoto { photo: Box::new(copy) });
        copies
            .entry(src)
            .or_insert_with(|| {
                sources.push(src);
                Vec::new()
            })
            .push(id);
        made.push(id);
    }
    if made.is_empty() {
        return Ok(made);
    }
    for album in s.catalog.albums().filter(|a| !a.is_smart()) {
        if let Some(photos) = insert_virtual_copies(&album.photos, &copies) {
            ops.push(Op::SetAlbumPhotos { id: album.id, photos });
        }
    }
    let mut updated = HashSet::new();
    for src in sources {
        if let Some(stack) = s.catalog.stack_of(src) {
            if updated.insert(stack.id)
                && let Some(photos) = insert_virtual_copies(&stack.photos, &copies)
            {
                ops.push(Op::SetStack { id: stack.id, photos, collapsed: false });
            }
        } else {
            let id = s.catalog.alloc_stack_id();
            let photos = std::iter::once(src).chain(copies[&src].iter().rev().copied()).collect();
            ops.push(Op::AddStack { stack: Stack { id, photos, collapsed: false } });
        }
    }
    let result = s.commit("Create Virtual Copy", Op::Batch { ops });
    for (source, copies) in copies {
        for copy in copies.into_iter().filter(|id| s.catalog.photo(*id).is_some()) {
            s.reload_tickets.inherit_copy(copy, source);
        }
    }
    result?;
    Ok(made)
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            explicit_targets: true,
            ..cmd!(
                "photo.autoPair",
                "Find RAW and JPEG Pairs",
                ["Photo", "RAW and JPEG"],
                None,
                "{ids?, preview?} → {pairs:[[raw,jpeg]], changed} — find unambiguous same-folder matches for these photos across the library",
                has_selection,
                |s, p| {
                    let ids = s.targets(p)?;
                    let photos = ids
                        .iter()
                        .map(|&id| s.catalog.photo(id).map(AsRef::as_ref).ok_or_else(|| bad("photo.autoPair", "Unknown photo")))
                        .collect::<Result<Vec<_>>>()?;
                    let pairs = s.catalog.automatic_pairs(photos);
                    let preview = match p.get("preview") {
                        None => false,
                        Some(Value::Bool(b)) => *b,
                        _ => return Err(bad("photo.autoPair", "Expected a boolean preview option")),
                    };
                    let changed = if preview {
                        0
                    } else {
                        commit_ops(s, "Pair originals", pairs.iter().map(|&(raw, jpeg)| Op::PairOriginals { raw, jpeg, linked: true }).collect())?
                    };
                    Ok(json!({"pairs":pairs,"changed":changed}))
                }
            )
        },
        cmd!(
            "photo.renameCopy",
            "Rename Virtual Copy",
            [],
            None,
            "{id?,name} — rename one virtual copy without touching the file",
            always,
            |s, p| {
                let c = "photo.renameCopy";
                if p.get("ids").is_some() {
                    return Err(bad(c, "Use one photo id"));
                }
                let id = super::photo_id(p, c)?.or(s.active()).ok_or_else(|| bad(c, "Choose a virtual copy"))?;
                let photo = s.catalog.photo(id).filter(|p| p.copy_of.is_some() && !p.deleted).ok_or_else(|| bad(c, "Choose a virtual copy"))?;
                let name = str_param(p, "name")
                    .map(str::trim)
                    .filter(|v| !v.is_empty() && !v.chars().any(char::is_control))
                    .ok_or_else(|| bad(c, "Enter a copy name"))?;
                let changed = photo.copy_name.as_deref() != Some(name);
                if changed {
                    s.commit("Rename Virtual Copy", Op::SetCopyName { id, name: Some(name.into()) })?;
                }
                Ok(json!({"id":id,"copyName":name,"changed":changed}))
            }
        ),
        cmd!(
            "photo.virtualCopy",
            "Create Virtual Copy",
            ["Photo"],
            Some("Cmd+'"),
            "{ids?, name?, historyIndex? | versionIndex?} → {ids: [new photo ids]} — a new catalog entry sharing the original file, with independent settings; stacked with its original and named `name` or \"Copy N\"",
            has_selection,
            |s, p| {
                let targets = s.targets(p)?;
                let name = str_param(p, "name").filter(|n| !n.trim().is_empty()).map(str::to_string);
                let from = copy_source(s, &targets, p)?;
                let made = virtual_copies(s, &targets, name.as_deref(), from.as_ref())?;
                // Keep the source active when duplicating a saved state. Leaving an edited
                // photo creates an automatic version and would change the list being browsed.
                if from.is_none()
                    && let Some(last) = made.last()
                {
                    s.selection = Selection { ids: made.clone(), active: Some(*last) };
                }
                Ok(json!({"ids": made.iter().map(|i| i.0).collect::<Vec<_>>()}))
            }
        ),
        cmd!(query "stack.review","Inspect Stack Comparison",[],None,"{id?,direction?:current|next|previous} → eligible members in this view, including collapsed members",always,|s,p|{
            let c="stack.review";
            let from=super::photo_id(p,c)?.or(s.active()).ok_or_else(||bad(c,"No active photo"))?;
            let direction=match p.get("direction") {
                None=>0,
                Some(Value::String(v)) if v=="current"=>0,
                Some(Value::String(v)) if v=="next"=>1,
                Some(Value::String(v)) if v=="previous"=>-1,
                _=>return Err(bad(c,"Choose current, next or previous")),
            };
            Ok(json!(s.stack_review(from,direction).map_err(|e|bad(c,e))?))
        }),
        cmd!(
            "stack.group",
            "Group into Stack",
            ["Photo", "Stack"],
            Some("Cmd+G"),
            "{ids?, top?: photoId (default: the active photo), collapsed?: bool (default true)} — stacks the photos are already in are merged",
            has_selection,
            |s, p| {
                let targets = s.targets(p)?;
                let top = p
                    .get("top")
                    .and_then(Value::as_u64)
                    .map(PhotoId)
                    .or(s.selection.active.filter(|a| targets.contains(a)))
                    .or(targets.first().copied())
                    .ok_or_else(|| bad("stack.group", "no photos"))?;
                let op = s
                    .catalog
                    .group_ops(top, &targets, bool_or(p, "collapsed", true))
                    .ok_or_else(|| bad("stack.group", "select at least two photos"))?;
                s.commit("Group into Stack", op)?;
                let st = s.catalog.stack_of(top).map(|st| (st.id.0, st.photos.len())).unwrap_or_default();
                s.selection = Selection::single(top);
                Ok(json!({"stack": st.0, "count": st.1}))
            }
        ),
        cmd!("stack.ungroup", "Ungroup Stack", ["Photo", "Stack"], Some("Cmd+Shift+G"), "{ids?}", in_stack, |s, p| {
            let ops = s.catalog.ungroup_ops(&s.targets(p)?);
            Ok(json!({"ungrouped": commit_ops(s, "Ungroup Stack", ops)?}))
        }),
        cmd!("stack.remove", "Remove from Stack", ["Photo", "Stack"], None, "{ids?}", in_stack, |s, p| {
            let ops = s.catalog.remove_from_stacks_ops(&s.targets(p)?);
            Ok(json!({"changed": commit_ops(s, "Remove from Stack", ops)?}))
        }),
        cmd!("stack.setTop", "Set as Top of Stack", ["Photo", "Stack"], Some("Shift+S"), "{id?} (default: the active photo)", in_stack, |s, p| {
            let id = super::photo_id(p, "stack.setTop")?.or(s.active()).ok_or_else(|| bad("stack.setTop", "no photo"))?;
            let op = s.catalog.set_top_ops(id);
            Ok(json!({"changed": commit_ops(s, "Set Top of Stack", op.into_iter().collect())?}))
        }),
        cmd!("stack.moveUp", "Move Up in Stack", ["Photo", "Stack"], None, "{id?} — one place towards the top", in_stack, |s, p| {
            let id = super::photo_id(p, "stack.moveUp")?.or(s.active()).ok_or_else(|| bad("stack.moveUp", "no photo"))?;
            let op = s.catalog.move_in_stack_ops(id, -1);
            Ok(json!({"changed": commit_ops(s, "Move in Stack", op.into_iter().collect())?}))
        }),
        cmd!("stack.moveDown", "Move Down in Stack", ["Photo", "Stack"], None, "{id?} — one place away from the top", in_stack, |s, p| {
            let id = super::photo_id(p, "stack.moveDown")?.or(s.active()).ok_or_else(|| bad("stack.moveDown", "no photo"))?;
            let op = s.catalog.move_in_stack_ops(id, 1);
            Ok(json!({"changed": commit_ops(s, "Move in Stack", op.into_iter().collect())?}))
        }),
        cmd!(
            "stack.split",
            "Split Stack",
            ["Photo", "Stack"],
            None,
            "{id?} — this photo and the ones after it become their own stack",
            in_stack,
            |s, p| {
                let id = super::photo_id(p, "stack.split")?.or(s.active()).ok_or_else(|| bad("stack.split", "no photo"))?;
                let op = s.catalog.split_stack_ops(id).ok_or_else(|| bad("stack.split", "pick a photo below the top of a stack"))?;
                Ok(json!({"changed": commit_ops(s, "Split Stack", vec![op])?}))
            }
        ),
        // `ids` names the stacks' photos without selecting them (a click on a stack badge)
        CommandSpec {
            explicit_targets: true,
            ..cmd!(
                "stack.toggle",
                "Expand/Collapse Stack",
                ["Photo", "Stack"],
                Some("S"),
                "{ids?, collapsed?: bool} — the stacks of the named photos (else of the selection)",
                in_stack,
                |s, p| {
                    let stacks = stacks_of(s, &s.targets(p)?);
                    if stacks.is_empty() {
                        return Err(bad("stack.toggle", "none of the photos is in a stack"));
                    }
                    let first = stacks.first().and_then(|id| s.catalog.stack(*id)).map(|st| st.collapsed).unwrap_or(false);
                    let collapsed = bool_or(p, "collapsed", !first);
                    set_collapsed(s, stacks, collapsed, if collapsed { "Collapse Stack" } else { "Expand Stack" })
                }
            )
        },
        cmd!("stack.expandAll", "Expand All Stacks", ["View", "Stacks"], None, "{}", has_stacks, |s, _| {
            let all: Vec<StackId> = s.catalog.stacks().map(|st| st.id).collect();
            set_collapsed(s, all, false, "Expand All Stacks")
        }),
        cmd!("stack.collapseAll", "Collapse All Stacks", ["View", "Stacks"], None, "{}", has_stacks, |s, _| {
            let all: Vec<StackId> = s.catalog.stacks().map(|st| st.id).collect();
            set_collapsed(s, all, true, "Collapse All Stacks")
        }),
        cmd!(
            "stack.auto",
            "Auto-Stack by Capture Time",
            [],
            None,
            "{gap?: seconds between consecutive captures (default 60), ids? (default: the selection if several photos, else the current view), preview?: bool} → {stacks, photos}",
            always,
            |s, p| {
                let gap = f64_or(p, "gap", 60.0).max(0.0);
                let explicit = p.get("ids").is_some();
                let pool = if explicit || s.selection.ids.len() > 1 { s.targets(p)? } else { s.visible_cloned() };
                let groups = s.catalog.auto_stack_groups(&pool, gap);
                let photos: usize = groups.iter().map(Vec::len).sum();
                if bool_or(p, "preview", false) {
                    return Ok(json!({"stacks": groups.len(), "photos": photos}));
                }
                let mut ops = Vec::new();
                for g in &groups {
                    ops.extend(s.catalog.group_ops(g[0], g, true));
                }
                commit_ops(s, "Auto-Stack", ops)?;
                fix_active(s);
                Ok(json!({"stacks": groups.len(), "photos": photos}))
            }
        ),
    ]
}
