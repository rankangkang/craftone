//! Real engine jobs with procedural inputs and temporary libraries only.
mod denoise;
mod detail;
mod dialogs;
mod files;
mod panels;
mod presets_keyword;
mod runtime;
mod shell;
mod sidebar;
mod surfaces;
use lightcraft_engine::Session;
use lightcraft_workspace_api::{DisplayMode, DisplayPixels, PhotoRef, PrecisionRequest, Thumbnail};
use lightcraft_workspace_runtime::preview::{precision, thumbnail};
use serde_json::json;

fn target(s: &Session) -> PrecisionRequest {
    let photo = PhotoRef { library: s.library_generation(), id: s.active().unwrap().0 };
    PrecisionRequest { photo, mode: DisplayMode::P3, size: [300, 200], origin: [15, 20], extent: [80, 60] }
}

fn pack(w: usize, h: usize, pixels: DisplayPixels<'_>) -> Result<usize, String> {
    let DisplayPixels::DisplayP3(data) = pixels else { return Err("expected 16-bit samples".into()) };
    assert_eq!(data.len(), w * h * 3);
    Ok(w * h)
}

#[test]
fn a_late_precision_frame_cannot_populate_another_library_or_replace_a_new_edit() {
    let mut s = Session::with_demo();
    let request = target(&s);
    let job = precision(&mut s, request).unwrap();
    let old = job.key();
    let ready = job.render(pack).unwrap();
    let mut other = Session::with_demo();
    let same_id = target(&other);
    assert_eq!(request.photo.id, same_id.photo.id);
    assert!(precision(&mut other, request).is_err());
    assert!(thumbnail(&mut other, Thumbnail { photo: request.photo, long_edge: 256 }, true).is_none());
    let prior = other.media.source_usage();
    let current = precision(&mut other, same_id).unwrap().key();
    assert_ne!(old, current);
    assert!(ready.accept(&mut other, current).is_none());
    assert_eq!(other.media.source_usage(), prior);
    let ready = precision(&mut s, request).unwrap().render(pack).unwrap();
    s.execute("develop.set", &json!({"control":"light.exposure","value":1.25})).unwrap();
    let next = precision(&mut s, request).unwrap();
    assert_ne!(old, next.key());
    assert!(ready.accept(&mut s, next.key()).is_none());
    let key = next.key();
    assert_eq!(next.render(pack).unwrap().accept(&mut s, key), Some(request.extent.iter().product()));
}

#[test]
fn only_the_current_valid_region_can_be_presented() {
    let mut s = Session::with_demo();
    let request = target(&s);
    for invalid in [
        PrecisionRequest { origin: [usize::MAX, 0], ..request },
        PrecisionRequest { extent: [0, 10], ..request },
        PrecisionRequest { mode: DisplayMode::Standard, ..request },
        PrecisionRequest { mode: DisplayMode::Hdr, ..request },
    ] {
        assert!(precision(&mut s, invalid).is_err());
    }
    let ready = precision(&mut s, request).unwrap().render(pack).unwrap();
    let moved = precision(&mut s, PrecisionRequest { origin: [25, 20], ..request }).unwrap();
    assert!(ready.accept(&mut s, moved.key()).is_none());
    let key = moved.key();
    let finished = moved.render(pack).unwrap();
    s.media.rendered.clear();
    assert!(finished.accept(&mut s, key).is_none());
}

#[test]
fn status_follows_a_batch_edit_and_task_lifetime_without_creating_undo_steps() {
    use lightcraft_engine::activity::Cancel;
    use lightcraft_workspace_runtime::status;
    let mut s = Session::with_demo();
    s.execute("library.select", &json!({"ids":[1,2]})).unwrap();
    s.execute("develop.autoSync", &json!({"on":true})).unwrap();
    let commits = s.commits();
    let guard = s.activity.start("auto", "Auto Settings", Cancel::Yes);
    let (batch, tasks) = status(&mut s);
    assert!(batch.has_tasks && batch.syncing && batch.dimensions.is_some());
    assert_eq!(tasks.first().unwrap().id, guard.id());
    drop(guard);
    s.execute("library.select", &json!({"ids":[1]})).unwrap();
    let (single, tasks) = status(&mut s);
    assert!(!single.has_tasks && !single.syncing && tasks.is_empty());
    assert_eq!(single.visible, batch.visible);
    assert_eq!(s.commits(), commits);
}

#[test]
fn native_surfaces_receive_the_same_samples_as_direct_full_and_region_renders() {
    use lightcraft_engine::pipeline::{DeepSamples, OutputDepth, OutputSpace, PixelWindow, Quality};

    let mut s = Session::with_demo();
    let id = s.active().unwrap();
    s.execute("develop.set", &json!({"control":"light.exposure","value":1.5})).unwrap();
    for (mode, depth) in [(DisplayMode::P3, OutputDepth::U16), (DisplayMode::Hdr, OutputDepth::F32Hdr)] {
        if mode == DisplayMode::Hdr {
            s.execute("develop.hdr", &json!({"enabled":true,"maxEv":3.0})).unwrap();
        }
        let region = PrecisionRequest { mode, ..target(&s) };
        let full = PrecisionRequest { origin: [0; 2], extent: region.size, ..region };
        for request in [full, region] {
            // Use the engine's native requests as the reference, without the adapter or its packing step.
            let [w, h] = request.size;
            let mut direct = if request == full {
                s.render_job(id, w, h, false, true)
            } else {
                let [x, y] = request.origin;
                let [width, height] = request.extent;
                s.region_job(id, w, h, PixelWindow { x, y, w: width, h: height }, true)
            }
            .unwrap();
            direct.request.space = OutputSpace::DisplayP3;
            direct.request.quality = Quality::Full;
            direct.request.depth = depth;
            let reference = direct.run().rendered.unwrap().deep.unwrap();
            let job = precision(&mut s, request).unwrap();
            let key = job.key();
            let frame = job
                .render(|width, height, pixels| {
                    assert_eq!([width, height], [reference.width, reference.height]);
                    Ok(match (pixels, &reference.samples) {
                        (DisplayPixels::DisplayP3(got), DeepSamples::U16(want)) => got == want.as_slice(),
                        (DisplayPixels::ExtendedLinearP3(got), DeepSamples::F32(want)) => got == want.as_slice(),
                        _ => false,
                    })
                })
                .unwrap();
            assert_eq!(frame.accept(&mut s, key), Some(true), "{request:?}");
        }
    }
}

#[test]
fn pages_and_selection_follow_the_registered_order_and_refuse_old_views() {
    use lightcraft_workspace_api::{Request, SelectionMode::*};
    use lightcraft_workspace_runtime::photos::{Index, command};
    let mut s = Session::with_demo();
    let mut index = Index::default();
    let view = index.view(&mut s, 0, false);
    let rows = view.page(&mut s, &mut index, 0, 2..6);
    let keys: Vec<_> = rows.iter().map(|(_, p)| p.key).collect();
    let expected: Vec<_> = view.ids[2..6].iter().map(|p| p.0).collect();
    assert_eq!(keys.iter().map(|k| k.id).collect::<Vec<_>>(), expected);
    let copies = s.visible_copies();
    for _ in 0..3 {
        let repeated = index.view(&mut s, 0, false);
        assert!(std::sync::Arc::ptr_eq(&view.ids, &repeated.ids));
        assert_eq!(repeated.page(&mut s, &mut index, 0, view.model.len - 1..usize::MAX).len(), 1);
    }
    assert_eq!(s.visible_copies(), copies);
    for (epoch, request) in
        [Request::Select(keys[0], Replace), Request::Select(keys[3], Range), Request::Select(keys[1], Toggle), Request::All, Request::None]
            .into_iter()
            .enumerate()
    {
        let model = index.view(&mut s, epoch as u64, false).model;
        let (id, p) = command(&mut s, model, request).unwrap();
        s.execute(id, &p).unwrap();
        let selected = index.selected(&mut s, epoch as u64 + 1);
        match request {
            Request::Select(_, Replace) => assert_eq!(&*selected, &view.ids[2..3]),
            Request::Select(_, Range) => assert_eq!(&*selected, &view.ids[2..6]),
            Request::Select(_, Toggle) => assert_eq!(&*selected, &[view.ids[2], view.ids[4], view.ids[5]]),
            Request::All => assert_eq!(selected, view.ids),
            Request::None => assert!(selected.is_empty() && s.active().is_none()),
            _ => unreachable!(),
        }
    }
    let stale = Request::Select(keys[0], Replace);
    s.execute("library.filter", &json!({"text":"no-such-demo-frame"})).unwrap();
    assert!(view.page(&mut s, &mut index, 6, 0..1).is_empty());
    assert!(command(&mut s, view.model, stale).is_err());
    let mut other = Session::with_demo();
    let current = index.view(&mut other, 0, false);
    assert!(command(&mut other, current.model, stale).is_err());
    assert!(view.page(&mut other, &mut index, 0, 0..1).is_empty());
}

#[test]
fn typed_marks_edit_only_the_active_candidate_and_undo_individually() {
    use lightcraft_workspace_api::{Flag, Label, Mark, Request};
    use lightcraft_workspace_runtime::photos::{Index, command};
    let mut s = Session::with_demo();
    let mut index = Index::default();
    let ids = s.visible_shared().1;
    s.execute("library.select", &json!({"ids":[ids[0],ids[1]],"active":ids[1]})).unwrap();
    let reference = index.row(&s, 1, ids[0]).unwrap().marks;
    let before = index.row(&s, 1, ids[1]).unwrap().marks;
    let changes = [
        Mark::Rating(if before.rating == 5 { 1 } else { 5 }),
        Mark::Flag(if before.flag == Flag::Pick { Flag::Reject } else { Flag::Pick }),
        Mark::Label(Some(if before.label == Some(Label::Blue) { Label::Red } else { Label::Blue })),
    ];
    for value in changes {
        let order = index.view(&mut s, 1, true).model;
        let request = Request::Mark { active: order.active.unwrap(), batch: false, value };
        let (cmd, p) = command(&mut s, order, request).unwrap();
        s.execute(cmd, &p).unwrap();
        assert_ne!(index.row(&s, 1, ids[1]).unwrap().marks, before);
        assert_eq!(index.row(&s, 1, ids[0]).unwrap().marks, reference);
        s.execute("edit.undo", &json!({})).unwrap();
        assert_eq!(index.row(&s, 1, ids[1]).unwrap().marks, before);
    }
}

#[test]
fn info_reuses_one_target_snapshot_and_invalidates_mixed_values_without_retargeting_a_draft() {
    use lightcraft_workspace_runtime::metadata::Cache;
    let mut s = Session::with_demo();
    s.execute("library.selectAll", &json!({})).unwrap();
    s.execute("photo.setMeta", &json!({"title":"Shared"})).unwrap();
    let mut cache = Cache::default();
    let original = cache.read(&s, 1, true).unwrap();
    assert!(!original.mixed.contains(&"title"));
    assert!(std::sync::Arc::ptr_eq(&original, &cache.read(&s, 1, true).unwrap()));
    let id = original.targets[1];
    s.execute("photo.setMeta", &json!({"ids":[id],"title":"Different"})).unwrap();
    assert!(cache.read(&s, 1, true).unwrap().mixed.contains(&"title"));
    let one = cache.read(&s, 1, false).unwrap();
    assert_eq!(one.targets.as_ref(), &[s.active().unwrap()]);
    s.execute("library.select", &json!({"ids":[id]})).unwrap();
    assert_eq!(cache.read(&s, 2, false).unwrap().targets.as_ref(), &[id]);
    assert_eq!(original.targets.len(), s.visible().len());
    assert_eq!(original.values.title, "Shared");
}

#[test]
fn menu_enablement_follows_stack_edits_and_same_size_selection_changes() {
    let mut s = Session::with_demo();
    let ids = s.visible_shared().1;
    let menu = lightcraft_workspace_runtime::menu::Cache::default();
    let spec = lightcraft_engine::find_command("stack.ungroup").unwrap();
    let first = &ids[..17];
    s.execute("library.select", &json!({"ids":first,"active":ids[2]})).unwrap();
    let enabled = |s: &Session, epoch| {
        let cached = menu.enabled(s, epoch, spec);
        assert_eq!(cached, spec.info(s).enabled);
        cached
    };
    assert!(!enabled(&s, 1));
    s.execute("stack.group", &json!({"ids":&ids[..2],"top":ids[0]})).unwrap();
    s.execute("library.select", &json!({"ids":first,"active":ids[2]})).unwrap();
    assert!(enabled(&s, 1));
    s.execute("library.select", &json!({"ids":&ids[2..19],"active":ids[2]})).unwrap();
    assert!(!enabled(&s, 2));
}

#[test]
fn an_interrupted_slider_cannot_land_in_a_new_interaction_with_the_same_label() {
    use lightcraft_workspace_api::edit::{Adjustment, Gesture, Object};
    use lightcraft_workspace_runtime::edit;
    let mut s = Session::with_demo();
    let t = edit::target(&s, Object::Global).unwrap();
    s.execute("develop.beginInteraction", &json!({"label":"Exposure"})).unwrap();
    let g = Gesture { target: t, control: "light.exposure".into(), serial: s.interaction_serial().unwrap() };
    let adjust = Adjustment::Global("light.exposure");
    let (cmd, p) = edit::change(&s, &g, adjust, 0, 0.6).unwrap();
    s.execute(cmd, &p).unwrap();
    s.execute("develop.beginInteraction", &json!({"label":"Exposure"})).unwrap();
    assert!(!edit::owns(&s, &g));
    assert!(edit::change(&s, &g, adjust, 0, 2.).is_err());
    s.execute("develop.cancelInteraction", &json!({})).unwrap();
    assert_eq!(s.develop_of(s.active().unwrap()).unwrap().light.exposure, 0.6);
}

#[test]
fn a_visible_version_index_must_match_its_photo_and_revision() {
    use lightcraft_workspace_api::saved::Action;
    use lightcraft_workspace_runtime::saved::{Cache, command};
    let mut s = Session::with_demo();
    let id = s.active().unwrap();
    let mut cache = Cache::default();
    s.execute("version.create", &json!({"name":"First"})).unwrap();
    let before = cache.read(&s, id).unwrap();
    assert!(std::sync::Arc::ptr_eq(&before, &cache.read(&s, id).unwrap()));
    let i = before.versions.iter().position(|v| v.name == "First").unwrap();
    let (cmd, p) = command(&s, before.stamp, Action::Delete(i)).unwrap();
    s.execute(cmd, &p).unwrap();
    s.execute("version.create", &json!({"name":"Replacement"})).unwrap();
    let after = cache.read(&s, id).unwrap();
    assert_eq!(after.versions[i].name, "Replacement");
    assert!(command(&s, before.stamp, Action::RestoreVersion(i)).is_err());
    assert!(command(&s, after.stamp, Action::RestoreVersion(i)).is_ok());
    s.execute("library.next", &json!({})).unwrap();
    assert!(command(&s, after.stamp, Action::Delete(i)).is_err());
}

#[test]
fn local_sync_preview_and_one_step_undo_use_the_same_targets() {
    use lightcraft_workspace_api::edit::{Settings, Transfer};
    use lightcraft_workspace_runtime::edit;
    let mut s = Session::with_demo();
    let ids = s.visible_shared().1;
    let (source, dest) = (ids[0], ids[1]);
    s.execute("library.select", &json!({"ids":[dest]})).unwrap();
    s.execute("mask.add", &json!({"kind":"radial"})).unwrap();
    s.execute("spot.add", &json!({"points":[[0.4,0.5]],"source":[0.1,0.1]})).unwrap();
    let original = s.develop_of(dest).unwrap();
    s.execute("library.select", &json!({"ids":[source,dest],"active":source})).unwrap();
    let groups = vec!["masks".to_owned(), "spots".to_owned()];
    let request = Settings { action: Transfer::Sync, groups: &groups, replace: true, preview: true };
    let (cmd, p) = edit::settings(request);
    let before = s.undo.len();
    let result = s.execute(cmd, &p).unwrap();
    let report = edit::local_preview(&result["local"]);
    let row = report.photos.iter().find(|x| x.photo == dest.0).unwrap();
    assert!(row.masks.removed > 0 && row.spots.removed > 0);
    assert_eq!(original, s.develop_of(dest).unwrap());
    assert_eq!(before, s.undo.len());
    let (cmd, p) = edit::settings(Settings { preview: false, ..request });
    s.execute(cmd, &p).unwrap();
    assert_ne!(original, s.develop_of(dest).unwrap());
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(original, s.develop_of(dest).unwrap());
}

mod monitors;
mod print_map;

mod map_view;

mod basic;

mod retouch;

mod aidefringe;
mod bursts;
mod curve;
mod edit;
mod grading;
mod info;
mod keywords;
mod lens_blur;
mod mask_effects;
mod masking;
mod mixer;
mod negative;
mod optics;
mod settings;
