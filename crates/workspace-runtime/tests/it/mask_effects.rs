//! Mask effect snapshots and registered-command adaptation on a real synthetic session.
use std::sync::Arc;

use lightcraft_engine::{
    Session,
    cmd::mask_effects::{FIELDS, MaskEffect},
};
use lightcraft_workspace_api::{
    PhotoRef,
    mask_effects::{
        EffectApplyTarget, EffectBrush, EffectMenuAction, ManageEffectsAction, ManageEffectsModel, SaveEffectError, SaveEffectModel,
        SaveEffectRequest,
    },
};
use lightcraft_workspace_runtime::mask_effects::{self as runtime, Cache, Capabilities};
use serde_json::{Value, json};

fn photo_ref(s: &Session) -> PhotoRef {
    PhotoRef { library: s.library_generation(), id: s.active().unwrap().0 }
}

fn add_mask(s: &mut Session, kind: &str, name: &str) -> u32 {
    s.execute("mask.add", &json!({"kind": kind, "name": name})).unwrap();
    s.active_mask.unwrap()
}

fn clear_adjust(s: &mut Session) {
    let zero: serde_json::Map<String, Value> = FIELDS.iter().map(|field| (field.to_string(), json!(0.0))).collect();
    s.execute("mask.adjust", &json!({"values": zero})).unwrap();
}

fn save_effect(s: &mut Session, name: &str, group: &str, values: Value) {
    s.execute("mask.adjust", &json!({"values": values})).unwrap();
    s.execute("mask.saveEffect", &json!({"name": name, "group": group})).unwrap();
    clear_adjust(s);
}

fn effect<'a>(s: &'a Session, name: &str) -> &'a MaskEffect {
    s.mask_effects.iter().find(|effect| effect.name == name).unwrap()
}

fn mask_adjust(s: &Session, mask: u32) -> lightcraft_engine::develop::LocalAdjustments {
    let settings = s.develop_of(s.active().unwrap()).unwrap();
    settings.masks.iter().find(|candidate| candidate.id == mask).unwrap().adjust.clone()
}

#[test]
fn menu_snapshot_orders_favorites_filters_and_invalidates_with_session_changes() {
    let mut s = Session::with_demo();
    s.execute("library.select", &json!({"ids": [1]})).unwrap();
    let mask = add_mask(&mut s, "radial", "Subject");
    save_effect(&mut s, "10 Detail Soft", "Detail", json!({"highlights": -60.0}));
    save_effect(&mut s, "2 Detail Strong", "Detail", json!({"clarity": 40.0}));
    save_effect(&mut s, "01 Base", "", json!({"exposure": 0.5}));
    save_effect(&mut s, "10 Retouch Skin", "Retouch", json!({"texture": -20.0}));
    s.execute("mask.favoriteEffect", &json!({"name": "10 Retouch Skin", "favorite": true})).unwrap();
    s.execute("mask.favoriteEffect", &json!({"name": "2 Detail Strong", "favorite": true})).unwrap();
    let photo = photo_ref(&s);
    let caps = Capabilities { can_import: true, can_export: true };
    let cache = Cache::default();

    let menu = cache.read_menu(&s, photo, mask, caps).unwrap();
    let group_names: Vec<&str> = menu.groups.iter().map(|group| group.name.as_str()).collect();
    assert_eq!(group_names, ["", "Detail", "Retouch"]);
    let detail: Vec<&str> = menu.groups[1].entries.iter().map(|entry| entry.name.as_str()).collect();
    assert_eq!(detail, ["2 Detail Strong", "10 Detail Soft"], "digit runs sort naturally inside a group");
    let favorites: Vec<&str> = menu.favorites.iter().map(|entry| entry.name.as_str()).collect();
    assert_eq!(favorites, ["2 Detail Strong", "10 Retouch Skin"], "favorites sort naturally");
    assert!(Arc::ptr_eq(&menu, &cache.read_menu(&s, photo, mask, caps).unwrap()), "an unchanged menu reuses its snapshot");

    let all_rows = menu.menu_rows("");
    assert_eq!(all_rows[0].section, "★ Favorites");
    assert_eq!(all_rows[0].widget, "maskEffectFav:2 Detail Strong");
    assert_eq!(all_rows[1].widget, "maskEffectFav:10 Retouch Skin");
    assert!(all_rows.iter().any(|row| row.widget == "maskEffect:10 Detail Soft"));
    let filtered_rows = menu.menu_rows("DETAIL");
    let filtered: Vec<&str> = filtered_rows.iter().map(|row| row.entry.name.as_str()).collect();
    assert_eq!(filtered, ["2 Detail Strong", "10 Detail Soft"]);
    assert!(menu.menu_rows("skin").iter().all(|row| row.entry.group == "Retouch"));

    // Direct preference edits (as restoration and tests do) invalidate by value.
    s.mask_effects[0].favorite = true;
    let changed = cache.read_menu(&s, photo, mask, caps).unwrap();
    assert!(!Arc::ptr_eq(&menu, &changed), "a direct preset change rebuilds the snapshot");
    assert!(changed.favorites.iter().any(|entry| entry.name == "10 Detail Soft"));

    // Applying an effect changes both the matching preset and the tool memory.
    s.execute("mask.applyEffect", &json!({"name": "01 Base", "id": mask})).unwrap();
    let applied = cache.read_menu(&s, photo, mask, caps).unwrap();
    assert_eq!(applied.matching_effect.as_deref(), Some("01 Base"));
    assert_eq!(applied.last_applied.as_deref(), Some("01 Base"));

    // A stale owner is not a menu target.
    let second = s.visible_shared().1[1];
    s.execute("library.select", &json!({"ids": [second]})).unwrap();
    assert!(cache.read_menu(&s, photo, mask, caps).is_none());
    assert!(runtime::menu_commands(&s, &applied, &EffectMenuAction::OpenManage).is_err());
}

#[test]
fn save_payload_validates_pairs_color_and_serializes_all_or_subset_and_clamped_brush() {
    let mut s = Session::with_demo();
    s.execute("library.select", &json!({"ids": [1]})).unwrap();
    let mask = add_mask(&mut s, "radial", "Subject");
    save_effect(&mut s, "Warm", "Portraits", json!({"exposure": 0.5}));
    s.execute("mask.adjust", &json!({"values": {"exposure": 0.5, "shadows": 30.0, "color_hue": 210.0, "color_sat": 15.0}})).unwrap();
    let model = runtime::read_save(&s);
    assert_eq!(model.groups, ["Portraits".to_owned()]);
    assert!(model.checklist.iter().any(|item| item.field == "color_sat" && item.changed));
    assert!(model.checklist.iter().all(|item| item.field != "color_hue"), "Color is one checklist row");
    assert_eq!(model.changed_fields(), ["exposure", "shadows", "color_sat"]);

    let missing_name = SaveEffectRequest { name: "  ".into(), group: String::new(), fields: vec!["exposure".into()], amount: false, brush: None };
    assert_eq!(runtime::save_payload(&model, &missing_name), Err(SaveEffectError::MissingName));
    let no_fields = SaveEffectRequest { name: "Lift".into(), fields: Vec::new(), ..missing_name };
    assert_eq!(runtime::save_payload(&model, &no_fields), Err(SaveEffectError::NoFields));

    let subset = SaveEffectRequest {
        name: "  Lift  ".into(),
        group: "  Portraits  ".into(),
        fields: vec!["exposure".into(), "color_sat".into()],
        amount: true,
        brush: Some(EffectBrush { size: 0.9, feather: -5.0, flow: 0.0, density: 150.0, auto_mask: true }),
    };
    let payload = runtime::save_payload(&model, &subset).unwrap();
    assert_eq!(payload["name"], "Lift");
    assert_eq!(payload["group"], "Portraits");
    assert_eq!(payload["amount"], true);
    assert_eq!(payload["fields"], json!(["exposure", "color_sat", "color_hue"]));
    assert_eq!(payload["brush"], json!({"size": 0.5, "feather": 0.0, "flow": 1.0, "density": 100.0, "auto_mask": true}));

    let all = SaveEffectRequest { name: "Everything".into(), group: String::new(), fields: model.all_fields(), amount: false, brush: None };
    let payload = runtime::save_payload(&model, &all).unwrap();
    assert_eq!(payload["fields"], "all");
    assert!(payload.get("brush").is_none());

    let (command, params) = runtime::save_command(&s, &model, &subset).unwrap();
    assert_eq!(command, "mask.saveEffect");
    s.execute(command, &params).unwrap();
    assert_eq!(effect(&s, "Lift").fields, ["exposure", "color_hue", "color_sat"], "the engine normalises preset field order");
    let brush = effect(&s, "Lift").brush.as_ref().unwrap();
    assert_eq!((brush.size, brush.feather, brush.flow, brush.density, brush.auto_mask), (0.5, 0.0, 1.0, 100.0, true));

    // Replacing the active mask and switching libraries both make the captured dialog stale.
    add_mask(&mut s, "linear", "Replacement");
    assert_eq!(runtime::save_command(&s, &model, &subset), Err(SaveEffectError::Stale));
    let foreign = SaveEffectModel { library: model.library + 1, ..model };
    assert_eq!(runtime::save_command(&s, &foreign, &subset), Err(SaveEffectError::Stale));
    assert_eq!(mask_adjust(&s, mask).exposure, 0.5, "the original mask remains intact");
}

#[test]
fn menu_commands_encode_apply_update_reset_and_preset_actions() {
    let mut s = Session::with_demo();
    let ids = s.visible_shared().1;
    s.execute("library.select", &json!({"ids": [ids[0], ids[1]], "active": ids[0]})).unwrap();
    let mask = add_mask(&mut s, "radial", "Subject");
    save_effect(&mut s, "Lift", "Portraits", json!({"exposure": 0.5}));
    let second_mask = add_mask(&mut s, "linear", "Ground");
    s.execute("mask.select", &json!({"id": mask})).unwrap();
    let photo = photo_ref(&s);
    let caps = Capabilities { can_import: true, can_export: true };
    let menu = runtime::read_menu(&s, photo, mask, caps).unwrap();

    let apply = runtime::menu_commands(&s, &menu, &EffectMenuAction::Apply { name: "Lift".into(), target: EffectApplyTarget::Mask }).unwrap();
    assert_eq!(apply, [("mask.applyEffect", json!({"name": "Lift", "id": mask}))]);
    s.execute(apply[0].0, &apply[0].1).unwrap();
    assert_eq!(mask_adjust(&s, mask).exposure, 0.5);

    let all = runtime::menu_commands(&s, &menu, &EffectMenuAction::Apply { name: "Lift".into(), target: EffectApplyTarget::AllMasks }).unwrap();
    assert_eq!(all, [("mask.applyEffect", json!({"name": "Lift", "all": true}))]);
    s.execute(all[0].0, &all[0].1).unwrap();
    assert_eq!(mask_adjust(&s, second_mask).exposure, 0.5);

    let selected =
        runtime::menu_commands(&s, &menu, &EffectMenuAction::Apply { name: "Lift".into(), target: EffectApplyTarget::SelectedPhotos }).unwrap();
    assert_eq!(selected, [("mask.applyEffect", json!({"name": "Lift", "id": mask, "photos": "selected"}))]);

    s.execute("mask.adjust", &json!({"id": mask, "values": {"exposure": 0.8}})).unwrap();
    let update = runtime::menu_commands(&s, &menu, &EffectMenuAction::Update { name: "Lift".into() }).unwrap();
    assert_eq!(update, [("mask.updateEffect", json!({"name": "Lift", "id": mask}))]);
    s.execute(update[0].0, &update[0].1).unwrap();
    assert_eq!(effect(&s, "Lift").adjust.exposure, 0.8);

    let reset = runtime::menu_commands(&s, &menu, &EffectMenuAction::ResetSliders).unwrap();
    assert_eq!(reset.len(), 2, "a tool-memory reset emits adjust then toolEffect");
    assert_eq!(reset[0].0, "mask.adjust");
    assert_eq!(reset[0].1["id"], mask);
    assert!(reset[0].1["values"].as_object().unwrap().iter().all(|(key, value)| key == "curves" || value == &json!(0.0)));
    assert_eq!(reset[1], ("mask.toolEffect", json!({"tool": "radial"})));
    for (command, params) in &reset {
        s.execute(command, params).unwrap();
    }
    assert_eq!(mask_adjust(&s, mask).exposure, 0.0);
    assert!(!s.mask_tool_effects.contains_key("radial"));

    let duplicate = runtime::menu_commands(&s, &menu, &EffectMenuAction::Duplicate { name: "Lift".into() }).unwrap();
    assert_eq!(duplicate, [("mask.duplicateEffect", json!({"name": "Lift"}))]);
    assert_eq!(runtime::menu_commands(&s, &menu, &EffectMenuAction::RenamePrompt { name: "Lift".into() }).unwrap(), Vec::new());
    assert_eq!(runtime::menu_commands(&s, &menu, &EffectMenuAction::NewGroupPrompt { names: vec!["Lift".into()] }).unwrap(), Vec::new());
    assert_eq!(runtime::menu_commands(&s, &menu, &EffectMenuAction::ConfirmDelete { names: vec!["Lift".into()] }).unwrap(), Vec::new());

    let favorite = runtime::menu_commands(&s, &menu, &EffectMenuAction::SetFavorite { names: vec!["Lift".into()], favorite: true }).unwrap();
    assert_eq!(favorite, [("mask.favoriteEffect", json!({"names": ["Lift"], "favorite": true}))]);
    let group = runtime::menu_commands(&s, &menu, &EffectMenuAction::MoveToGroup { names: vec!["Lift".into()], group: " Detail ".into() }).unwrap();
    assert_eq!(group, [("mask.setEffectGroup", json!({"names": ["Lift"], "group": "Detail"}))]);
    s.execute(group[0].0, &group[0].1).unwrap();
    assert_eq!(effect(&s, "Lift").group, "Detail");

    let import = runtime::menu_commands(&s, &menu, &EffectMenuAction::Import).unwrap();
    assert_eq!(import, [("file.importPresets", json!({}))]);
    let export = runtime::menu_commands(&s, &menu, &EffectMenuAction::Export).unwrap();
    assert_eq!(export, [("file.exportMaskEffects", json!({}))]);
}

#[test]
fn manage_commands_map_selection_rename_favorite_duplicate_apply_update_group_delete_and_export() {
    let mut s = Session::with_demo();
    s.execute("library.select", &json!({"ids": [1]})).unwrap();
    let mask = add_mask(&mut s, "radial", "Subject");
    save_effect(&mut s, "Lift", "Portraits", json!({"exposure": 0.5}));
    save_effect(&mut s, "Warm", "Portraits", json!({"temp": 20.0}));
    let manage = runtime::read_manage(&s, true);
    assert!(manage.has_active_mask());
    assert_eq!(manage.total, 2);
    assert!(manage.export_enabled);

    assert_eq!(
        runtime::manage_commands(&s, &manage, &ManageEffectsAction::Select { names: vec!["Lift".into()] }).unwrap(),
        Vec::new(),
        "selection is host-owned state"
    );
    let rename = runtime::manage_commands(&s, &manage, &ManageEffectsAction::Rename { name: "Lift".into(), to: "  Lift New  ".into() }).unwrap();
    assert_eq!(rename, [("mask.renameEffect", json!({"name": "Lift", "to": "Lift New"}))]);
    s.execute(rename[0].0, &rename[0].1).unwrap();
    assert!(s.mask_effects.iter().any(|effect| effect.name == "Lift New"));

    let favorite =
        runtime::manage_commands(&s, &manage, &ManageEffectsAction::SetFavorite { names: vec!["Lift New".into(), "Warm".into()], favorite: true })
            .unwrap();
    assert_eq!(favorite, [("mask.favoriteEffect", json!({"names": ["Lift New", "Warm"], "favorite": true}))]);
    s.execute(favorite[0].0, &favorite[0].1).unwrap();
    assert!(effect(&s, "Lift New").favorite && effect(&s, "Warm").favorite);

    let duplicate = runtime::manage_commands(&s, &manage, &ManageEffectsAction::Duplicate { name: "Lift New".into() }).unwrap();
    assert_eq!(duplicate, [("mask.duplicateEffect", json!({"name": "Lift New"}))]);
    let copy = s.execute(duplicate[0].0, &duplicate[0].1).unwrap();
    let copy_name = copy["name"].as_str().unwrap().to_owned();
    assert_eq!(copy_name, "Lift New copy");

    s.execute("mask.adjust", &json!({"id": mask, "values": {"exposure": 0.9}})).unwrap();
    let update = runtime::manage_commands(&s, &manage, &ManageEffectsAction::Update { name: "Lift New".into(), mask }).unwrap();
    assert_eq!(update, [("mask.updateEffect", json!({"name": "Lift New", "id": mask}))]);
    s.execute(update[0].0, &update[0].1).unwrap();
    assert_eq!(effect(&s, "Lift New").adjust.exposure, 0.9);

    s.execute("mask.adjust", &json!({"id": mask, "values": {"exposure": 0.0}})).unwrap();
    let apply = runtime::manage_commands(&s, &manage, &ManageEffectsAction::Apply { name: "Lift New".into(), mask }).unwrap();
    assert_eq!(apply, [("mask.applyEffect", json!({"name": "Lift New", "id": mask}))]);
    s.execute(apply[0].0, &apply[0].1).unwrap();
    assert_eq!(mask_adjust(&s, mask).exposure, 0.9);

    let group = runtime::manage_commands(&s, &manage, &ManageEffectsAction::MoveToGroup { names: vec!["Lift New".into()], group: " Detail ".into() })
        .unwrap();
    assert_eq!(group, [("mask.setEffectGroup", json!({"names": ["Lift New"], "group": "Detail"}))]);
    let new_group =
        runtime::manage_commands(&s, &manage, &ManageEffectsAction::NewGroup { names: vec!["Lift New".into()], group: " Detail ".into() }).unwrap();
    assert_eq!(new_group, group);
    assert_eq!(
        runtime::manage_commands(&s, &manage, &ManageEffectsAction::NewGroup { names: vec!["Lift New".into()], group: "  ".into() }).unwrap(),
        Vec::new()
    );

    let export = runtime::manage_commands(&s, &manage, &ManageEffectsAction::Export { names: vec!["Lift New".into()] }).unwrap();
    assert_eq!(export, [("file.exportMaskEffects", json!({"names": ["Lift New"]}))]);
    let delete = runtime::manage_commands(&s, &manage, &ManageEffectsAction::ConfirmDelete { names: vec![copy_name.clone()] }).unwrap();
    assert_eq!(delete, [("mask.deleteEffect", json!({"names": [copy_name]}))]);
    s.execute(delete[0].0, &delete[0].1).unwrap();
    assert!(s.mask_effects.iter().all(|effect| effect.name != "Lift New copy"));
}

#[test]
fn hover_preview_and_stale_scope_rejection_keep_the_live_session_untouched() {
    let mut s = Session::with_demo();
    let ids = s.visible_shared().1;
    s.execute("library.select", &json!({"ids": [ids[0], ids[1]], "active": ids[0]})).unwrap();
    let mask = add_mask(&mut s, "radial", "Subject");
    save_effect(&mut s, "Cool", "", json!({"exposure": -0.5, "highlights": -20.0}));
    let photo = photo_ref(&s);
    let caps = Capabilities { can_import: true, can_export: true };
    let menu = runtime::read_menu(&s, photo, mask, caps).unwrap();
    let before = mask_adjust(&s, mask);

    let preview = runtime::hover_preview(&s, photo, mask, "Cool").unwrap();
    let preview_mask = preview.settings.masks.iter().find(|candidate| candidate.id == mask).unwrap();
    assert_eq!((preview_mask.adjust.exposure, preview_mask.adjust.highlights), (-0.5, -20.0));
    assert_eq!(preview.display_name, "Cool");
    assert_eq!(mask_adjust(&s, mask), before, "hovering previews only");
    assert!(runtime::hover_preview(&s, photo, mask, "Missing").is_none());
    assert_eq!(runtime::menu_commands(&s, &menu, &EffectMenuAction::HoverPreview { name: "Cool".into() }).unwrap(), Vec::new());

    add_mask(&mut s, "linear", "Replacement");
    assert!(runtime::hover_preview(&s, photo, mask, "Cool").is_none(), "a new active mask retires the preview target");
    assert!(
        runtime::menu_commands(&s, &menu, &EffectMenuAction::Apply { name: "Cool".into(), target: EffectApplyTarget::Mask }).is_err(),
        "mask-scoped menu actions reject a retired mask"
    );
    let manage = runtime::read_manage(&s, false);
    assert!(runtime::manage_commands(&s, &manage, &ManageEffectsAction::Apply { name: "Cool".into(), mask }).is_err());
    let foreign = ManageEffectsModel { library: manage.library + 1, ..manage };
    assert!(runtime::manage_commands(&s, &foreign, &ManageEffectsAction::Select { names: Vec::new() }).is_err());

    s.execute("library.select", &json!({"ids": [ids[1]]})).unwrap();
    assert!(runtime::menu_commands(&s, &menu, &EffectMenuAction::OpenManage).is_err(), "switching the active photo retires the old menu snapshot");
}
