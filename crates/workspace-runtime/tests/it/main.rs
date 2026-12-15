//! Real engine jobs with no egui, native window, files or platform display.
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
