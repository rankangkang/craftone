//! Convert Negative display state, snapshot cache, selector availability and command mapping.
use lightcraft_engine::{Session, develop::controls};
use lightcraft_workspace_api::{
    PhotoRef,
    edit::EditPhase,
    negative::{Action, Balance, Change, Edit, Picker},
};
use lightcraft_workspace_runtime::negative;
use serde_json::json;

fn active_photo(s: &Session) -> (PhotoRef, lightcraft_engine::catalog::PhotoId) {
    let id = s.active().expect("an active photo");
    (PhotoRef { library: s.library_generation(), id: id.0 }, id)
}

fn enable_advanced(s: &mut Session, id: lightcraft_engine::catalog::PhotoId) {
    s.execute("develop.negative", &json!({"on": true, "advanced": true})).unwrap_or_else(|e| panic!("enable negative for {id:?}: {e}"));
}

#[test]
fn negative_cache_reads_the_state_and_invalidates_on_edits_selection_and_library() {
    let mut s = Session::with_demo();
    let (photo, id) = active_photo(&s);
    let mut cache = negative::Cache::default();
    let first = cache.read(&s, photo).expect("the active photo's negative model");
    assert_eq!(first.photo, photo);
    assert!(first.active);
    assert!(!first.enabled && !first.advanced && !first.hidden && !first.shown);
    assert_eq!(first.simple.len(), 6);
    assert_eq!(first.advanced_rows.len(), 7);
    assert!(!first.presets.is_empty());
    assert_eq!(first.base_fallback, "From Preset");
    assert_eq!(first.gray_fallback, "None");
    assert_eq!(first.tone_default, "Lab Standard");
    assert_eq!(first.look_default, "Neutral");
    assert!(std::sync::Arc::ptr_eq(&first, &cache.read(&s, photo).expect("cache hit")));

    assert!(!negative::selectors_available(&s));
    enable_advanced(&mut s, id);
    let enabled = cache.read(&s, photo).expect("enabled model");
    assert!(!std::sync::Arc::ptr_eq(&first, &enabled), "a develop edit invalidates the snapshot");
    assert!(enabled.enabled && enabled.advanced && enabled.shown && !enabled.hidden);
    assert!(negative::selectors_available(&s));
    assert_eq!(enabled.simple.len(), 6);
    assert_eq!(enabled.advanced_rows.len(), 7);

    // Hiding the section keeps the conversion on but hides its panel rows and pickers.
    s.execute("develop.sectionEnabled", &json!({"section": "negative", "enabled": false})).unwrap();
    let hidden = cache.read(&s, photo).expect("hidden model");
    assert!(hidden.enabled && hidden.hidden && !hidden.shown);
    assert!(!negative::selectors_available(&s));
    s.execute("develop.sectionEnabled", &json!({"section": "negative", "enabled": true})).unwrap();
    let shown = cache.read(&s, photo).expect("shown model");
    assert!(shown.enabled && shown.shown);
    assert!(negative::selectors_available(&s));

    // Another selected photo count invalidates the model, and another library cannot reuse it.
    let ids: Vec<u64> = s.visible_cloned().iter().take(2).map(|p| p.0).collect();
    s.execute("library.select", &json!({"ids": ids, "active": ids[0]})).unwrap();
    let two = cache.read(&s, photo).expect("two selected");
    assert_eq!(two.selection_count, 2);
    assert!(!std::sync::Arc::ptr_eq(&shown, &two));
    assert!(negative::read(&s, PhotoRef { library: photo.library + 1, id: photo.id }).is_none());
    assert!(negative::read(&s, PhotoRef { library: photo.library, id: 99_999 }).is_none());
    assert!(negative::Cache::default().read(&s, PhotoRef { library: photo.library + 1, id: photo.id }).is_none());
}

#[test]
fn negative_set_preset_selector_and_roll_commands_map_and_validate() {
    let mut s = Session::with_demo();
    let (photo, _) = active_photo(&s);
    let model = negative::read(&s, photo).expect("model");
    let preset = model.presets[0].to_owned();

    assert_eq!(
        negative::commands(&s, &Action::Set { photo, change: Change::Enabled(true) }).unwrap(),
        vec![("develop.negative", json!({"on": true}))]
    );
    assert_eq!(
        negative::commands(&s, &Action::Set { photo, change: Change::Advanced(true) }).unwrap(),
        vec![("develop.negative", json!({"advanced": true, "on": false}))]
    );
    assert_eq!(
        negative::commands(&s, &Action::Set { photo, change: Change::Preset(preset.clone()) }).unwrap(),
        vec![("develop.negative", json!({"preset": preset}))]
    );
    assert!(negative::commands(&s, &Action::Set { photo, change: Change::Preset("Not A Film".into()) }).is_err());
    assert_eq!(
        negative::commands(&s, &Action::Set { photo, change: Change::Balance(Balance::Scene) }).unwrap(),
        vec![("develop.negative", json!({"balance": "scene"}))]
    );
    assert_eq!(
        negative::commands(&s, &Action::Set { photo, change: Change::Tone(Some("lab_soft".into())) }).unwrap(),
        vec![("develop.negative", json!({"tone": "lab_soft"}))]
    );
    assert_eq!(negative::commands(&s, &Action::Set { photo, change: Change::Tone(None) }).unwrap(), vec![("develop.negative", json!({"tone": ""}))]);
    assert!(negative::commands(&s, &Action::Set { photo, change: Change::Tone(Some("nope".into())) }).is_err());
    assert_eq!(negative::commands(&s, &Action::Set { photo, change: Change::Look(None) }).unwrap(), vec![("develop.negative", json!({"look": ""}))]);
    assert!(negative::commands(&s, &Action::Set { photo, change: Change::Look(Some("nope".into())) }).is_err());
    assert_eq!(
        negative::commands(&s, &Action::Set { photo, change: Change::Wb("warm".into()) }).unwrap(),
        vec![("develop.negative", json!({"wb": "warm"}))]
    );
    assert!(negative::commands(&s, &Action::Set { photo, change: Change::Wb("nope".into()) }).is_err());
    assert_eq!(
        negative::commands(&s, &Action::Set { photo, change: Change::ClearBase }).unwrap(),
        vec![("develop.negative", json!({"clearBase": true}))]
    );
    assert_eq!(
        negative::commands(&s, &Action::Set { photo, change: Change::ClearGray }).unwrap(),
        vec![("develop.negative", json!({"clearGray": true}))]
    );
    assert_eq!(
        negative::commands(&s, &Action::Set { photo, change: Change::Measure }).unwrap(),
        vec![("develop.negative", json!({"measure": true}))]
    );
    assert!(negative::commands(&s, &Action::Set { photo, change: Change::MeasureRoll }).is_err(), "one photo is no roll");

    // Pickers need the active photo's conversion on, shown, and in Advanced.
    assert!(negative::commands(&s, &Action::ArmSelector { photo, picker: Picker::Base }).is_err());
    let id = s.active().unwrap();
    enable_advanced(&mut s, id);
    assert_eq!(negative::commands(&s, &Action::ArmSelector { photo, picker: Picker::Base }).unwrap(), vec![("tool.negBase", json!({}))]);
    assert_eq!(negative::commands(&s, &Action::ArmSelector { photo, picker: Picker::Gray }).unwrap(), vec![("tool.negGray", json!({}))]);
    let other = PhotoRef { library: photo.library, id: s.visible_cloned()[1].0 };
    assert!(negative::commands(&s, &Action::ArmSelector { photo: other, picker: Picker::Base }).is_err());
    assert_eq!(negative::commands(&s, &Action::Done).unwrap(), vec![("tool.done", json!({}))]);
    assert!(negative::commands(&s, &Action::ClearTool).unwrap().is_empty());

    let ids: Vec<u64> = s.visible_cloned().iter().take(2).map(|p| p.0).collect();
    s.execute("library.select", &json!({"ids": ids, "active": ids[0]})).unwrap();
    assert_eq!(negative::commands(&s, &Action::Set { photo, change: Change::MeasureRoll }).unwrap(), vec![("develop.negativeRoll", json!({}))]);
}

#[test]
fn negative_slider_edits_map_phases_and_require_the_live_interaction() {
    let mut s = Session::with_demo();
    let (photo, id) = active_photo(&s);
    enable_advanced(&mut s, id);
    let spec = controls::find("negative.exposure").expect("negative exposure control");

    let direct = Edit { photo, control: "negative.exposure", phase: EditPhase::Direct, value: 0.25, interaction: None };
    assert_eq!(
        negative::commands(&s, &Action::Edit(direct)).unwrap(),
        vec![("develop.set", json!({"control": "negative.exposure", "value": spec.clamp(0.25)}))]
    );
    let begin = Edit { photo, control: "negative.exposure", phase: EditPhase::Begin, value: 0.25, interaction: None };
    assert_eq!(negative::commands(&s, &Action::Edit(begin)).unwrap(), vec![("develop.beginInteraction", json!({"label": spec.label}))]);
    let set = Edit { photo, control: "negative.exposure", phase: EditPhase::Set, value: 0.25, interaction: None };
    assert_eq!(
        negative::commands(&s, &Action::Edit(set)).unwrap(),
        vec![
            ("develop.beginInteraction", json!({"label": spec.label})),
            ("develop.set", json!({"control": "negative.exposure", "value": spec.clamp(0.25)})),
            ("develop.endInteraction", json!({})),
        ]
    );
    assert!(
        negative::commands(&s, &Action::Edit(Edit { photo, control: "negative.nope", phase: EditPhase::Direct, value: 0.1, interaction: None }))
            .is_err()
    );
    assert!(
        negative::commands(
            &s,
            &Action::Edit(Edit { photo, control: "negative.exposure", phase: EditPhase::Direct, value: f64::NAN, interaction: None })
        )
        .is_err()
    );
    assert!(
        negative::commands(&s, &Action::Edit(Edit { photo, control: "negative.exposure", phase: EditPhase::Live, value: 0.1, interaction: Some(1) }))
            .is_err(),
        "no live interaction"
    );
    let other = PhotoRef { library: photo.library, id: s.visible_cloned()[1].0 };
    assert!(
        negative::commands(
            &s,
            &Action::Edit(Edit { photo: other, control: "negative.exposure", phase: EditPhase::Direct, value: 0.1, interaction: None })
        )
        .is_err()
    );

    // Start the real interaction, then Live/Commit/End use its serial.
    s.execute("develop.beginInteraction", &json!({"label": spec.label})).unwrap();
    let serial = s.interaction_serial().expect("the interaction serial");
    let live = Edit { photo, control: "negative.exposure", phase: EditPhase::Live, value: 0.5, interaction: Some(serial) };
    assert_eq!(
        negative::commands(&s, &Action::Edit(live)).unwrap(),
        vec![("develop.set", json!({"control": "negative.exposure", "value": spec.clamp(0.5)}))]
    );
    let commit = Edit { photo, control: "negative.exposure", phase: EditPhase::Commit, value: 0.5, interaction: Some(serial) };
    assert_eq!(
        negative::commands(&s, &Action::Edit(commit)).unwrap(),
        vec![("develop.set", json!({"control": "negative.exposure", "value": spec.clamp(0.5)})), ("develop.endInteraction", json!({})),]
    );
    let end = Edit { photo, control: "negative.exposure", phase: EditPhase::End, value: 0.5, interaction: Some(serial) };
    assert_eq!(negative::commands(&s, &Action::Edit(end)).unwrap(), vec![("develop.endInteraction", json!({}))]);
    let cancel = Edit { photo, control: "negative.exposure", phase: EditPhase::Cancel, value: 0.5, interaction: Some(serial) };
    assert_eq!(negative::commands(&s, &Action::Edit(cancel)).unwrap(), vec![("develop.cancelInteraction", json!({}))]);
    let stale = Edit { photo, control: "negative.exposure", phase: EditPhase::End, value: 0.5, interaction: Some(serial.wrapping_add(1)) };
    assert!(negative::commands(&s, &Action::Edit(stale)).is_err());
}
