//! Independent mask-effect views: searchable Effect menu, Save body and Manage body.
use super::import_forms::setup;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use lightcraft_workspace_api::{
    PhotoRef,
    mask_effects::{
        self as model, EffectApplyTarget, EffectEntry, EffectGroup, EffectMenuAction, EffectMenuModel, EffectSummaryPart, ManageEffectsAction,
        ManageEffectsModel, SaveEffectModel, SaveFieldItem,
    },
};
use lightcraft_workspace_ui::{
    labels::Labels,
    mask_effects::{self as view, SaveBodyOutput},
    masking::Emitted,
    registry::{self, WidgetHit},
    text_field,
};

const PHOTO: PhotoRef = PhotoRef { library: 7, id: 17 };
const MASK: u32 = 4;
const CHECK_FIELDS: &[&str] = &[
    "temp",
    "tint",
    "exposure",
    "contrast",
    "highlights",
    "shadows",
    "whites",
    "blacks",
    "texture",
    "clarity",
    "dehaze",
    "hue",
    "saturation",
    "sharpness",
    "sharpen_radius",
    "sharpen_masking",
    "noise",
    "nr_luminance",
    "nr_color",
    "moire",
    "defringe",
    "lens_blur",
    "color_sat",
    "zone_blacks",
    "zone_shadows",
    "zone_midtones",
    "zone_highlights",
    "zone_whites",
    "curves",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pass {
    Real,
    Sizing,
    Measure,
}

fn run_pass(ui: &mut egui::Ui, pass: Pass, draw: impl FnOnce(&mut egui::Ui)) {
    match pass {
        Pass::Real => draw(ui),
        Pass::Sizing => {
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
            draw(&mut child);
        }
        Pass::Measure => {
            let ctx = ui.ctx().clone();
            craft::ui::runtime::measure::run(&ctx, || draw(ui));
        }
    }
}

fn entry(name: &str, group: &str, favorite: bool, parts: &[(&'static str, &str)], extra: &[&str]) -> EffectEntry {
    let summary_parts: Vec<EffectSummaryPart> = parts.iter().map(|(label, value)| EffectSummaryPart { label, value: (*value).to_owned() }).collect();
    EffectEntry {
        name: name.to_owned(),
        display_name: model::display_name(name),
        group: group.to_owned(),
        favorite,
        summary: model::format_summary(&summary_parts, |label| label.to_owned()),
        summary_parts,
        extra_unmapped: extra.iter().map(|key| (*key).to_owned()).collect(),
    }
}

fn menu_model() -> EffectMenuModel {
    let dodge = entry("01 Dodge", "", false, &[("Exposure", "+0.50")], &[]);
    let sky = entry("12 Sky", "Detail", true, &[("Highlights", "-60")], &[]);
    let detail = entry("2 Detail", "Detail", false, &[("Clarity", "+40")], &[]);
    let skin = entry("21 Skin", "Retouch", true, &[("Clarity", "-40")], &["Grain"]);
    EffectMenuModel {
        library: PHOTO.library,
        photo: PHOTO,
        mask: MASK,
        active_mask_name: "Subject".into(),
        matching_effect: None,
        last_applied: Some("21 Skin".into()),
        groups: vec![
            EffectGroup { name: String::new(), entries: vec![dodge] },
            EffectGroup { name: "Detail".into(), entries: vec![sky.clone(), detail] },
            EffectGroup { name: "Retouch".into(), entries: vec![skin.clone()] },
        ],
        favorites: vec![sky, skin],
        move_groups: vec!["Detail".into(), "Retouch".into(), String::new()],
        mask_count: 2,
        selection_count: 2,
        multi_photo_selected: true,
        has_effects: true,
        can_import: true,
        can_export: true,
    }
}

fn save_model() -> SaveEffectModel {
    SaveEffectModel {
        library: PHOTO.library,
        photo: Some(PHOTO),
        mask: Some(MASK),
        active_mask_name: Some("Subject".into()),
        groups: vec![String::new(), "Existing Group".into()],
        checklist: CHECK_FIELDS
            .iter()
            .map(|field| SaveFieldItem {
                field: (*field).to_owned(),
                label: model::field_label(field),
                changed: matches!(*field, "exposure" | "shadows" | "color_sat"),
            })
            .collect(),
    }
}

fn manage_model() -> ManageEffectsModel {
    let dodge = entry("01 Dodge", "", false, &[("Exposure", "+0.50")], &[]);
    let sky = entry("12 Sky", "Detail", true, &[("Highlights", "-60")], &[]);
    let detail = entry("2 Detail", "Detail", false, &[("Clarity", "+40")], &["Grain"]);
    let skin = entry("21 Skin", "Retouch", true, &[("Clarity", "-40")], &[]);
    let groups = vec![
        EffectGroup { name: String::new(), entries: vec![dodge] },
        EffectGroup { name: "Detail".into(), entries: vec![sky, detail] },
        EffectGroup { name: "Retouch".into(), entries: vec![skin] },
    ];
    ManageEffectsModel {
        library: PHOTO.library,
        photo: Some(PHOTO),
        active_mask: Some(MASK),
        active_mask_name: Some("Subject".into()),
        group_names: groups.iter().map(|group| group.name.clone()).collect(),
        total: groups.iter().map(|group| group.entries.len()).sum(),
        groups,
        export_enabled: true,
    }
}

trait Snapshot {
    fn rects(&self) -> &[(String, Rect)];
    fn hits(&self) -> &[(String, WidgetHit)];
    fn rect(&self, id: &str) -> Rect {
        self.rects()
            .iter()
            .find(|(name, _)| name == id)
            .map(|(_, rect)| *rect)
            .unwrap_or_else(|| panic!("missing rect {id}; have {:?}", self.rects().iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>()))
    }
    fn has(&self, id: &str) -> bool {
        self.rects().iter().any(|(name, _)| name == id)
    }
    fn hit(&self, id: &str) -> WidgetHit {
        self.hits()
            .iter()
            .find(|(name, _)| name == id)
            .map(|(_, hit)| *hit)
            .unwrap_or_else(|| panic!("missing hit {id}; have {:?}", self.hits().iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>()))
    }
}

fn button<S>(h: &mut Harness<'_, S>, at: Pos2, pressed: bool) {
    h.event(Event::PointerMoved(at));
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

fn click_at<S>(h: &mut Harness<'_, S>, at: Pos2) {
    button(h, at, true);
    button(h, at, false);
    h.run_steps(1);
}

fn click_id<S: Snapshot>(h: &mut Harness<'_, S>, id: &str) {
    let at = h.state().rect(id).center();
    click_at(h, at);
}

fn click_id_modifiers<S: Snapshot>(h: &mut Harness<'_, S>, id: &str, modifiers: Modifiers) {
    let at = h.state().rect(id).center();
    h.event(Event::ModifiersChanged(modifiers));
    h.event(Event::PointerMoved(at));
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers });
        h.run_steps(2);
    }
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.run_steps(1);
}

fn secondary_click_id<S: Snapshot>(h: &mut Harness<'_, S>, id: &str) {
    let at = h.state().rect(id).center();
    h.event(Event::PointerMoved(at));
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: at, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(2);
    }
    h.run_steps(1);
}

fn replace_text<S: Snapshot>(h: &mut Harness<'_, S>, field: &str, text: &str) {
    click_id(h, field);
    h.run_steps(3);
    h.key_press_modifiers(Modifiers { ctrl: true, command: true, ..Modifiers::NONE }, Key::A);
    h.run_steps(2);
    h.event(Event::Text(text.to_owned()));
    h.run_steps(2);
}

struct MenuState {
    model: EffectMenuModel,
    pass: Pass,
    actions: Vec<EffectMenuAction>,
    rects: Vec<(String, Rect)>,
    hits: Vec<(String, WidgetHit)>,
}

impl Snapshot for MenuState {
    fn rects(&self) -> &[(String, Rect)] {
        &self.rects
    }
    fn hits(&self) -> &[(String, WidgetHit)] {
        &self.hits
    }
}

fn menu_harness(pass: Pass) -> Harness<'static, MenuState> {
    Harness::builder().with_context_setup(setup).with_size(vec2(680., 760.)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut MenuState| {
            let _ = registry::take_registries(ui.ctx());
            let pass = state.pass;
            let mut emitted = Emitted::default();
            run_pass(ui, pass, |ui| {
                emitted = view::effect_row(ui, &state.model, &Labels::default());
            });
            state.actions.extend(emitted.actions);
            let (rects, hits) = registry::take_registries(ui.ctx());
            state.rects = rects;
            state.hits = hits;
        },
        MenuState { model: menu_model(), pass, actions: Vec::new(), rects: Vec::new(), hits: Vec::new() },
    )
}

#[test]
fn effect_menu_searches_keys_previews_and_opens_row_and_group_menus() {
    let mut h = menu_harness(Pass::Real);
    h.run_steps(3);
    assert!(h.state().has("dropdown:maskEffect"));
    click_id(&mut h, "dropdown:maskEffect");
    h.run_steps(2);
    for id in [
        "maskEffectSearch",
        "maskEffectFav:12 Sky",
        "maskEffectFav:21 Skin",
        "maskEffect:01 Dodge",
        "maskEffect:12 Sky",
        "maskEffect:2 Detail",
        "maskEffect:21 Skin",
        "maskEffectMenu:reset",
        "maskEffectMenu:save",
        "maskEffectMenu:update",
        "maskEffectMenu:manage",
        "maskEffectMenu:import",
        "maskEffectMenu:export",
    ] {
        assert!(h.state().has(id), "missing menu control {id}");
    }
    assert!(text_field::focused(&h.ctx, "maskEffectSearch"), "opening focuses the search field");

    h.state_mut().actions.clear();
    h.key_press(Key::ArrowDown);
    h.run_steps(2);
    assert!(h.state().actions.iter().any(|action| action == &EffectMenuAction::HoverPreview { name: "12 Sky".into() }));
    h.key_press(Key::ArrowDown);
    h.run_steps(2);
    assert!(h.state().actions.iter().any(|action| action == &EffectMenuAction::HoverPreview { name: "21 Skin".into() }));
    h.key_press(Key::ArrowUp);
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(
        h.state().actions.iter().any(|action| action == &EffectMenuAction::Apply { name: "12 Sky".into(), target: EffectApplyTarget::Mask }),
        "{:?}",
        h.state().actions
    );
    assert!(!h.state().has("maskEffectSearch"), "Return closes the menu after applying");

    click_id(&mut h, "dropdown:maskEffect");
    h.run_steps(2);
    assert!(text_field::focused(&h.ctx, "maskEffectSearch"));
    h.event(Event::Text("skin".into()));
    h.run_steps(2);
    assert!(h.state().has("maskEffect:21 Skin"));
    assert!(!h.state().has("maskEffect:12 Sky"));
    assert!(!h.state().has("maskEffect:01 Dodge"));
    assert!(!h.state().has("maskEffectFav:21 Skin"), "a search does not draw the favourites duplicate section");
    h.state_mut().actions.clear();
    h.key_press(Key::ArrowDown);
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(h.state().actions.iter().any(|action| action == &EffectMenuAction::Apply { name: "21 Skin".into(), target: EffectApplyTarget::Mask }));

    click_id(&mut h, "dropdown:maskEffect");
    h.run_steps(2);
    h.state_mut().actions.clear();
    let row = h.state().rect("maskEffect:12 Sky");
    h.event(Event::PointerMoved(row.center()));
    h.run_steps(2);
    assert!(
        h.state().actions.iter().any(|action| action == &EffectMenuAction::HoverPreview { name: "12 Sky".into() }),
        "hovering a menu row previews it"
    );
    secondary_click_id(&mut h, "maskEffect:12 Sky");
    h.run_steps(2);
    for id in [
        "maskEffectRow:Apply to All Masks",
        "maskEffectRow:Apply to Selected Photos",
        "maskEffectRow:Update with Current Settings",
        "maskEffectRow:Rename…",
        "maskEffectRow:Duplicate",
        "maskEffectRow:Remove from Favorites",
        "maskEffectRow:Delete…",
    ] {
        assert!(h.state().has(id), "missing row menu action {id}");
    }
    h.state_mut().actions.clear();
    click_id(&mut h, "maskEffectRow:Duplicate");
    h.run_steps(2);
    assert!(h.state().actions.iter().any(|action| action == &EffectMenuAction::Duplicate { name: "12 Sky".into() }));

    secondary_click_id(&mut h, "maskEffect:12 Sky");
    h.run_steps(2);
    let move_to_group = h.get_by_label("Move to Group");
    move_to_group.hover();
    h.run_steps(3);
    for id in ["maskEffectRow:group:Detail", "maskEffectRow:group:", "maskEffectRow:New Group…"] {
        assert!(h.state().has(id), "missing group submenu action {id}");
    }
    h.state_mut().actions.clear();
    click_id(&mut h, "maskEffectRow:group:Detail");
    h.run_steps(2);
    assert!(
        h.state().actions.iter().any(|action| action == &EffectMenuAction::MoveToGroup { names: vec!["12 Sky".into()], group: "Detail".into() }),
        "{:?}",
        h.state().actions
    );
}

#[test]
fn effect_menu_measurement_passes_are_pure() {
    let mut h = menu_harness(Pass::Real);
    h.run_steps(3);
    click_id(&mut h, "dropdown:maskEffect");
    h.run_steps(2);
    h.state_mut().actions.clear();
    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert!(h.state().actions.is_empty(), "{pass:?} emitted an action");
        assert!(h.state().rects.is_empty(), "{pass:?} registered live geometry");
        assert!(h.state().hits.is_empty(), "{pass:?} registered live hits");
    }
}

struct SaveState {
    model: SaveEffectModel,
    pass: Pass,
    name: String,
    group: String,
    fields: Vec<String>,
    amount: bool,
    brush: bool,
    submitted: bool,
    popover_open: Option<bool>,
    popover_options: Vec<String>,
    popover_body_ran: bool,
    rects: Vec<(String, Rect)>,
    hits: Vec<(String, WidgetHit)>,
}

impl Snapshot for SaveState {
    fn rects(&self) -> &[(String, Rect)] {
        &self.rects
    }
    fn hits(&self) -> &[(String, WidgetHit)] {
        &self.hits
    }
}

fn save_harness(pass: Pass) -> Harness<'static, SaveState> {
    let model = save_model();
    let fields = model.all_fields();
    Harness::builder().with_context_setup(setup).with_size(vec2(VIEW_PANEL_WIDTH, 760.)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut SaveState| {
            let _ = registry::take_registries(ui.ctx());
            let pass = state.pass;
            let mut output: Option<SaveBodyOutput> = None;
            run_pass(ui, pass, |ui| {
                output = Some(view::save_body(
                    ui,
                    &state.model,
                    view::SaveDraft {
                        name: &mut state.name,
                        group: &mut state.group,
                        fields: &mut state.fields,
                        amount: &mut state.amount,
                        brush: &mut state.brush,
                    },
                    &Labels::default(),
                ));
            });
            if let Some(output) = output {
                state.submitted |= output.submitted;
                if let Some(probe) = output.popover {
                    state.popover_open = Some(probe.output.open);
                    state.popover_body_ran = probe.body_ran;
                    state.popover_options = probe.options.into_iter().map(|(label, _)| label).collect();
                }
            }
            let (rects, hits) = registry::take_registries(ui.ctx());
            state.rects = rects;
            state.hits = hits;
        },
        SaveState {
            model,
            pass,
            name: String::new(),
            group: String::new(),
            fields,
            amount: false,
            brush: false,
            submitted: false,
            popover_open: None,
            popover_options: Vec::new(),
            popover_body_ran: false,
            rects: Vec::new(),
            hits: Vec::new(),
        },
    )
}

const VIEW_PANEL_WIDTH: f32 = 470.0;

#[test]
fn save_body_autofocuses_name_return_submits_group_return_does_not_and_picker_checklist_work() {
    let mut h = save_harness(Pass::Real);
    h.run_steps(3);
    for id in [
        "field:effectName",
        "field:effectGroup",
        "button:effectGroupPick",
        "effectInclude:temp",
        "effectInclude:exposure",
        "effectInclude:curves",
        "effectInclude:all",
        "effectInclude:none",
        "effectInclude:changed",
        "check:effectAmount",
        "check:effectBrush",
    ] {
        assert!(h.state().has(id), "missing save control {id}");
    }
    let name_hit = h.state().hit("field:effectName");
    let focus = craft::ui::runtime::focus::focused_rec(&h.ctx).expect("the name field autofocuses");
    assert_eq!(focus.stop.id, name_hit.id, "autofocus belongs to the actual SDK text stop");

    replace_text(&mut h, "field:effectName", "Lift");
    assert_eq!(h.state().name, "Lift");
    h.state_mut().submitted = false;
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(h.state().submitted, "Return in the name field submits");

    h.state_mut().submitted = false;
    replace_text(&mut h, "field:effectGroup", "Portraits");
    h.state_mut().submitted = false;
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(!h.state().submitted, "Return in the group field ends the edit without confirming");
    assert_eq!(h.state().group, "Portraits");

    h.state_mut().popover_open = None;
    click_id(&mut h, "button:effectGroupPick");
    h.run_steps(2);
    assert_eq!(h.state().popover_open, Some(true), "the picker popover opens");
    assert!(h.state().popover_body_ran);
    assert!(h.state().has("popup:None"));
    assert!(h.state().has("popup:Existing Group"));
    assert_eq!(h.state().popover_options, ["None", "Existing Group"]);
    click_id(&mut h, "popup:Existing Group");
    h.run_steps(2);
    assert_eq!(h.state().group, "Existing Group");
    assert_eq!(h.state().popover_open, Some(false), "choosing a group closes the picker");
    assert!(!h.state().has("popup:Existing Group"));

    click_id(&mut h, "effectInclude:none");
    h.run_steps(2);
    assert!(h.state().fields.is_empty());
    click_id(&mut h, "effectInclude:exposure");
    h.run_steps(2);
    assert_eq!(h.state().fields, ["exposure"]);
    click_id(&mut h, "effectInclude:changed");
    h.run_steps(2);
    assert_eq!(h.state().fields, ["exposure", "shadows", "color_sat"]);
    click_id(&mut h, "effectInclude:all");
    h.run_steps(2);
    assert_eq!(h.state().fields.len(), CHECK_FIELDS.len());
    click_id(&mut h, "check:effectAmount");
    h.run_steps(2);
    assert!(h.state().amount);
    click_id(&mut h, "check:effectBrush");
    h.run_steps(2);
    assert!(h.state().brush);
}

#[test]
fn save_body_measurement_passes_are_pure_and_do_not_take_focus() {
    let mut h = save_harness(Pass::Sizing);
    h.run_steps(2);
    assert!(h.state().fields.len() == CHECK_FIELDS.len());
    assert!(!h.state().submitted);
    assert!(h.state().rects.is_empty(), "sizing emitted geometry");
    assert_eq!(h.ctx.memory(|memory| memory.focused()), None, "sizing took focus");
    assert_eq!(h.state().popover_open, None, "sizing built a live popover probe");
    h.state_mut().pass = Pass::Measure;
    h.run_steps(2);
    assert!(h.state().fields.len() == CHECK_FIELDS.len());
    assert!(!h.state().submitted);
    assert!(h.state().rects.is_empty(), "measuring emitted geometry");
    assert_eq!(h.ctx.memory(|memory| memory.focused()), None, "measuring took focus");
    assert_eq!(h.state().popover_open, None, "measuring built a live popover probe");
}

struct ManageState {
    model: ManageEffectsModel,
    pass: Pass,
    search: String,
    selected: Vec<String>,
    rename: Option<(String, String)>,
    confirm_delete: bool,
    new_group: String,
    actions: Vec<ManageEffectsAction>,
    field_cancelled: bool,
    rects: Vec<(String, Rect)>,
    hits: Vec<(String, WidgetHit)>,
}

impl Snapshot for ManageState {
    fn rects(&self) -> &[(String, Rect)] {
        &self.rects
    }
    fn hits(&self) -> &[(String, WidgetHit)] {
        &self.hits
    }
}

fn manage_harness(pass: Pass) -> Harness<'static, ManageState> {
    Harness::builder().with_context_setup(setup).with_size(vec2(720., 760.)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, state: &mut ManageState| {
            let _ = registry::take_registries(ui.ctx());
            let pass = state.pass;
            let mut output = None;
            run_pass(ui, pass, |ui| {
                output = Some(view::manage_body(
                    ui,
                    &state.model,
                    view::ManageDraft {
                        search: &mut state.search,
                        selected: &mut state.selected,
                        rename: &mut state.rename,
                        confirm_delete: &mut state.confirm_delete,
                        new_group: &mut state.new_group,
                    },
                    &Labels::default(),
                ));
            });
            if let Some(output) = output {
                state.actions.extend(output.actions);
                state.field_cancelled |= output.field_cancelled;
            }
            let (rects, hits) = registry::take_registries(ui.ctx());
            state.rects = rects;
            state.hits = hits;
        },
        ManageState {
            model: manage_model(),
            pass,
            search: String::new(),
            selected: Vec::new(),
            rename: None,
            confirm_delete: false,
            new_group: String::new(),
            actions: Vec::new(),
            field_cancelled: false,
            rects: Vec::new(),
            hits: Vec::new(),
        },
    )
}

#[test]
fn manage_body_search_multiselect_star_inline_rename_and_delete_confirmation() {
    let mut h = manage_harness(Pass::Real);
    h.run_steps(3);
    for id in [
        "field:effectSearch",
        "effectGroup:",
        "effectGroup:Detail",
        "effectGroup:Retouch",
        "effectStar:12 Sky",
        "effectRow:12 Sky",
        "effectRow:21 Skin",
        "button:effectApply",
        "button:effectUpdate",
        "button:effectRename",
        "button:effectDuplicate",
        "button:effectFavorite",
        "button:effectGroup",
        "button:effectExport",
        "button:effectDelete",
    ] {
        assert!(h.state().has(id), "missing manager control {id}");
    }

    click_id(&mut h, "field:effectSearch");
    h.run_steps(2);
    h.event(Event::Text("Sky".into()));
    h.run_steps(2);
    assert_eq!(h.state().search, "Sky");
    assert!(h.state().has("effectRow:12 Sky"));
    assert!(!h.state().has("effectRow:21 Skin"));
    h.state_mut().field_cancelled = false;
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(h.state().field_cancelled, "Escape in the search field reports cancellation to the host");
    assert_eq!(h.state().search, "", "Escape restores the search draft");

    click_id(&mut h, "effectRow:12 Sky");
    h.run_steps(2);
    assert_eq!(h.state().selected, ["12 Sky"]);
    click_id_modifiers(&mut h, "effectRow:2 Detail", Modifiers { shift: true, ..Modifiers::NONE });
    h.run_steps(2);
    assert_eq!(h.state().selected, ["12 Sky", "2 Detail"]);
    click_id_modifiers(&mut h, "effectRow:12 Sky", Modifiers { command: true, ..Modifiers::NONE });
    h.run_steps(2);
    assert_eq!(h.state().selected, ["2 Detail"]);
    click_id(&mut h, "effectGroup:Detail");
    h.run_steps(2);
    assert_eq!(h.state().selected, ["12 Sky", "2 Detail"]);

    h.state_mut().actions.clear();
    click_id(&mut h, "effectStar:12 Sky");
    h.run_steps(2);
    assert!(h.state().actions.iter().any(|action| action == &ManageEffectsAction::SetFavorite { names: vec!["12 Sky".into()], favorite: false }));

    click_id(&mut h, "effectRow:12 Sky");
    h.run_steps(2);
    click_id(&mut h, "button:effectRename");
    h.run_steps(2);
    assert!(h.state().has("field:effectRename"));
    replace_text(&mut h, "field:effectRename", "  Blue  ");
    h.state_mut().actions.clear();
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().rename, None);
    assert!(
        h.state().actions.iter().any(|action| action == &ManageEffectsAction::Rename { name: "12 Sky".into(), to: "Blue".into() }),
        "{:?}",
        h.state().actions
    );

    click_id(&mut h, "effectRow:21 Skin");
    h.run_steps(2);
    click_id(&mut h, "button:effectDelete");
    h.run_steps(2);
    assert!(h.state().confirm_delete);
    assert!(h.state().has("button:effectDeleteConfirm"));
    assert!(h.state().has("button:effectDeleteCancel"));
    click_id(&mut h, "button:effectDeleteCancel");
    h.run_steps(2);
    assert!(!h.state().confirm_delete);
    click_id(&mut h, "button:effectDelete");
    h.run_steps(2);
    h.state_mut().actions.clear();
    click_id(&mut h, "button:effectDeleteConfirm");
    h.run_steps(2);
    assert!(!h.state().confirm_delete);
    assert!(h.state().selected.is_empty());
    assert!(h.state().actions.iter().any(|action| action == &ManageEffectsAction::ConfirmDelete { names: vec!["21 Skin".into()] }));
}

#[test]
fn manage_body_group_popover_new_group_and_measurement_purity() {
    let mut h = manage_harness(Pass::Real);
    h.run_steps(3);
    click_id(&mut h, "effectRow:21 Skin");
    h.run_steps(2);
    click_id(&mut h, "button:effectGroup");
    h.run_steps(2);
    for id in ["popup:effectGroup:None", "popup:effectGroup:Detail", "popup:effectGroup:Retouch", "field:effectNewGroup"] {
        assert!(h.state().has(id), "missing move-group control {id}");
    }
    h.state_mut().actions.clear();
    click_id(&mut h, "popup:effectGroup:Retouch");
    h.run_steps(2);
    assert!(
        h.state().actions.iter().any(|action| action == &ManageEffectsAction::MoveToGroup { names: vec!["21 Skin".into()], group: "Retouch".into() })
    );
    assert!(!h.state().has("field:effectNewGroup"), "choosing a group closes the popover");

    click_id(&mut h, "button:effectGroup");
    h.run_steps(2);
    replace_text(&mut h, "field:effectNewGroup", "  New Group  ");
    h.state_mut().actions.clear();
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().new_group, "");
    assert!(
        h.state().actions.iter().any(|action| action == &ManageEffectsAction::NewGroup { names: vec!["21 Skin".into()], group: "New Group".into() })
    );
    assert!(!h.state().has("field:effectNewGroup"));

    let before = (h.state().selected.clone(), h.state().new_group.clone(), h.state().confirm_delete);
    h.state_mut().actions.clear();
    for pass in [Pass::Sizing, Pass::Measure] {
        h.state_mut().pass = pass;
        h.run_steps(2);
        assert!(h.state().actions.is_empty(), "{pass:?} emitted an action");
        assert!(h.state().rects.is_empty(), "{pass:?} registered live geometry");
        assert_eq!((h.state().selected.clone(), h.state().new_group.clone(), h.state().confirm_delete), before, "{pass:?} changed the draft");
    }
}
