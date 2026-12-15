use super::{demo, json};
use crate::{ErrorKind, activity::Cancel, cmd::auto};

#[test]
fn an_auto_cancel_accepted_after_metering_still_prevents_the_whole_commit() {
    let mut s = demo();
    let before = s.catalog.to_snapshot();
    let count = s.journal.len();
    for cancel_early in [false, true] {
        let guard = s.activity.start("auto", "Auto Settings", Cancel::Yes);
        let work = auto::prepare(&mut s, &json!({"ids":[1,2]})).unwrap();
        if cancel_early {
            s.activity.cancel(guard.id()).unwrap();
        }
        let done = work.run(Some(guard.handle()));
        if !cancel_early {
            assert!(done.is_ok());
            s.activity.cancel(guard.id()).unwrap();
        }
        let error = done.and_then(|job| job.finish(&mut s)).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Cancelled);
        assert_eq!(s.catalog.to_snapshot(), before);
        assert_eq!(s.journal.len(), count);
    }
}

#[test]
fn auto_uses_the_reviewed_photos_and_refuses_a_new_interaction_or_undo() {
    let mut s = demo();
    let id = s.active().unwrap();
    let original = s.develop_of(id).unwrap();
    let work = auto::prepare(&mut s, &json!({})).unwrap();
    s.execute("library.next", &json!({})).unwrap();
    let other = s.active().unwrap();
    assert_ne!(id, other);
    let untouched = s.develop_of(other).unwrap();
    work.run(None).unwrap().finish(&mut s).unwrap();
    assert_ne!(s.develop_of(id).unwrap().light, original.light);
    assert_eq!(s.develop_of(other).unwrap(), untouched);

    // The "next" command has already been recorded by the time the worker returns.
    let mut replay = demo();
    for (command, params) in &s.journal {
        replay.execute(command, params).unwrap();
    }
    assert_eq!(replay.develop_of(id), s.develop_of(id));
    assert_eq!(replay.develop_of(other), s.develop_of(other));

    let work = auto::prepare(&mut s, &json!({"id":id})).unwrap();
    s.execute("edit.undo", &json!({})).unwrap();
    let commits = s.commits();
    assert!(work.run(None).unwrap().finish(&mut s).is_err());
    assert_eq!(s.develop_of(id).unwrap(), original);
    let done = auto::prepare(&mut s, &json!({})).unwrap().run(None).unwrap();
    s.begin_interaction("Exposure").unwrap();
    assert!(done.finish(&mut s).is_err());
    assert_eq!(s.commits(), commits);
    assert_eq!(s.develop_of(other).unwrap(), untouched);
}

#[test]
fn auto_color_policy_is_independent_of_target_syntax() {
    let mut s = demo();
    let id = s.active().unwrap();
    let before = s.develop_of(id).unwrap();
    let keep = json!({"ids":[id,id],"colorPolicy":"preserve"});
    let kept = s.execute(auto::COMMAND, &keep).unwrap();
    assert_eq!(kept["changed"], 1);
    let toned = s.develop_of(id).unwrap();
    assert_eq!(toned.color, before.color);
    assert_ne!(toned.light, before.light);
    let suggested = s.execute(auto::COMMAND, &json!({"colorPolicy":"suggest"})).unwrap();
    let with_color = s.develop_of(id).unwrap();
    assert_eq!(suggested["vibrance"], with_color.color.vibrance);
    assert_ne!(with_color.color, toned.color);
    assert_eq!(with_color.light, toned.light);
    let count = s.commits();
    for bad in [json!(false), json!("other"), json!(null)] {
        assert_eq!(s.execute(auto::COMMAND, &json!({"colorPolicy":bad})).unwrap_err().kind(), ErrorKind::BadParams);
    }
    assert_eq!(s.commits(), count);
}

#[test]
fn changing_source_under_the_same_photo_id_invalidates_the_whole_batch() {
    use lightcraft_catalog::{Op, PhotoId};
    let mut s = demo();
    let work = auto::prepare(&mut s, &json!({"ids":[1,2]})).unwrap();
    let id = PhotoId(2);
    let p = s.catalog.photo(id).unwrap();
    s.catalog
        .apply(Op::SetContent {
            id,
            width: p.width,
            height: p.height,
            file_size: p.file_size,
            content_hash: Some("replacement".into()),
            preview_only: None,
            preview_checked: String::new(),
        })
        .unwrap();
    let before = s.catalog.to_snapshot();
    assert!(work.run(None).unwrap().finish(&mut s).is_err());
    assert_eq!(s.catalog.to_snapshot(), before);
}
