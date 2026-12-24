//! Headless integration coverage for the Info, Keywords, Negative and Bursts right panels.
use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::Arc};

use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, Sense, TextureId, Ui, Vec2, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use lightcraft_workspace_api::{
    Label, PhotoRef,
    bursts::{Action as BurstsAction, All, Drag, Flag, Hint, PhotoInfo, Selection, Shown, Target},
    edit::{EditPhase, SliderSpec},
    info::{
        self as info_api, ALL_LABELS, Action as InfoAction, Analysis, Availability, CopyNote, CopyrightStatus, Field, FieldEdit, Info, LabelChoice,
    },
    keywords::{
        Action as KeywordAction, Change as KeywordChange, Chip, Draft, Entered, Group, KeywordSets, Layout, Model as KeywordModel, Offers, Owner,
        RECENT, View,
    },
    negative::{Action as NegativeAction, Balance, Change as NegativeChange, Model as NegativeModel, Picker},
};
use lightcraft_workspace_ui::{
    bursts as bursts_view, info as info_view, keywords as keywords_view,
    labels::Labels,
    negative as negative_view,
    registry::{self, WidgetHit},
    slider as slider_view, text_field,
    text_field::Options,
};

use super::import_forms::setup;

type BurstsModel = bursts_view::Model;

const PHOTO: PhotoRef = PhotoRef { library: 9, id: 42 };
const OTHER_PHOTO: PhotoRef = PhotoRef { library: 9, id: 43 };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pass {
    Real,
    Sizing,
    Measure,
}

struct Capture {
    pass: Pass,
    rects: Vec<(String, Rect)>,
    hits: Vec<(String, WidgetHit)>,
}

impl Capture {
    fn new() -> Self {
        Self { pass: Pass::Real, rects: Vec::new(), hits: Vec::new() }
    }

    fn has(&self, id: &str) -> bool {
        self.rects.iter().any(|(name, _)| name == id)
    }

    fn rect(&self, id: &str) -> Rect {
        self.rects
            .iter()
            .find(|(name, _)| name == id)
            .map(|(_, rect)| *rect)
            .unwrap_or_else(|| panic!("missing rect {id}; have {:?}", self.rects.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>()))
    }

    fn hit(&self, id: &str) -> WidgetHit {
        self.hits
            .iter()
            .find(|(name, _)| name == id)
            .map(|(_, hit)| *hit)
            .unwrap_or_else(|| panic!("missing hit {id}; have {:?}", self.hits.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>()))
    }
}

trait Snapshot: 'static {
    fn capture(&self) -> &Capture;
    fn capture_mut(&mut self) -> &mut Capture;
}

fn harness<S, F>(size: Vec2, state: Rc<RefCell<S>>, mut draw: F) -> Harness<'static>
where
    S: Snapshot,
    F: FnMut(&mut Ui, &mut S) + 'static,
{
    Harness::builder().with_context_setup(setup).allow_missing_glyphs().with_size(size).with_step_dt(1.0 / 60.0).build_ui(move |ui| {
        let _ = registry::take_registries(ui.ctx());
        let pass = state.borrow().capture().pass;
        let ctx = ui.ctx().clone();
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
            let mut state = state.borrow_mut();
            match pass {
                Pass::Real => draw(ui, &mut state),
                Pass::Sizing => {
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
                    draw(&mut child, &mut state);
                }
                Pass::Measure => craft::ui::runtime::measure::run(&ctx, || draw(ui, &mut state)),
            }
        });
        let (rects, hits) = registry::take_registries(ui.ctx());
        let mut state = state.borrow_mut();
        state.capture_mut().rects = rects;
        state.capture_mut().hits = hits;
    })
}

fn button(h: &mut Harness<'static>, at: Pos2, pressed: bool) {
    h.event(Event::PointerMoved(at));
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

fn click_at(h: &mut Harness<'static>, at: Pos2) {
    button(h, at, true);
    button(h, at, false);
    h.run_steps(1);
}

fn click_id<S: Snapshot>(h: &mut Harness<'static>, state: &Rc<RefCell<S>>, id: &str) {
    let at = state.borrow().capture().rect(id).center();
    click_at(h, at);
}

fn double_click_at(h: &mut Harness<'static>, at: Pos2) {
    for _ in 0..2 {
        h.event(Event::PointerMoved(at));
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
        h.run_steps(1);
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
        h.run_steps(1);
    }
    h.run_steps(2);
}

fn replace_text<S: Snapshot>(h: &mut Harness<'static>, state: &Rc<RefCell<S>>, id: &str, text: &str) {
    click_id(h, state, id);
    h.run_steps(2);
    h.key_press_modifiers(Modifiers { ctrl: true, command: true, ..Default::default() }, Key::A);
    h.run_steps(2);
    h.event(Event::Text(text.to_owned()));
    h.run_steps(2);
}

fn shaped_text(shape: &egui::Shape, out: &mut Vec<String>) {
    match shape {
        egui::Shape::Text(text) => out.push(text.galley.text().to_string()),
        egui::Shape::Vec(shapes) => {
            for shape in shapes {
                shaped_text(shape, out);
            }
        }
        _ => {}
    }
}

fn painted(h: &Harness<'static>) -> Vec<String> {
    let mut out = Vec::new();
    for clipped in &h.output().shapes {
        shaped_text(&clipped.shape, &mut out);
    }
    out
}

fn focused_control(h: &Harness<'static>) -> Option<egui::Id> {
    craft::ui::runtime::focus::focused_rec(&h.ctx).map(|record| record.stop.id)
}

fn control_focused<S: Snapshot>(h: &Harness<'static>, state: &Rc<RefCell<S>>, id: &str) -> bool {
    focused_control(h) == Some(state.borrow().capture().hit(id).id)
}

fn tab_to_control<S: Snapshot>(h: &mut Harness<'static>, state: &Rc<RefCell<S>>, id: &str) {
    h.event(Event::PointerGone);
    for _ in 0..80 {
        if control_focused(h, state, id) {
            return;
        }
        h.key_press(Key::Tab);
        h.run_steps(2);
    }
    panic!("natural Tab did not reach {id}; focused {:?}", focused_control(h));
}

fn shift_tab(h: &mut Harness<'static>) {
    h.key_press_modifiers(Modifiers { shift: true, ..Default::default() }, Key::Tab);
    h.run_steps(2);
}

// ---------------------------------------------------------------------------------------------
// Info

fn info_field(key: &'static str, label: &'static str, value: &str, lines: usize) -> Field {
    Field { key, label, value: value.to_owned(), lines }
}

fn info_model() -> Info {
    Info {
        photo: PHOTO,
        file_name: "frame.raw".into(),
        format: "RAW".into(),
        width: 6000,
        height: 4000,
        file_size: 2_500_000,
        source_path: Some("/photos/frame.raw".into()),
        captured: Some("2026-05-01T12:00:00".into()),
        camera: "Synthetic Camera".into(),
        lens: "Synthetic 35mm".into(),
        focal_mm: Some(35.0),
        shutter: "1/125".into(),
        aperture: Some(2.8),
        iso: Some(100),
        focus_words: Some(vec!["AF-C".into(), "Wide".into()]),
        copy: Some(CopyNote { name: "Mono".into(), of: Some("frame.raw".into()) }),
        can_rename_copy: true,
        preview_only: None,
        deleted: false,
        pair_eligible: false,
        pair: None,
        targets: Arc::from([42u64, 43]),
        several: true,
        batch: true,
        fields: vec![
            info_field("title", "Title", "Title A", 1),
            info_field("caption", "Caption", "Caption A", 2),
            info_field("altText", "Alt Text", "Alt", 2),
            info_field("extendedDescription", "Extended Description", "Extended", 3),
            info_field("creator", "Creator", "Creator", 1),
            info_field("copyright", "Copyright", "© Example", 1),
            info_field("usageTerms", "Rights Usage Terms", "Terms", 2),
            info_field("copyrightUrl", "Copyright Info URL", "https://example.test/license", 1),
            info_field("location", "Location", "San Francisco", 1),
            info_field("city", "City", "San Francisco", 1),
            info_field("state", "State / Province", "California", 1),
            info_field("country", "Country", "USA", 1),
        ],
        mixed: vec!["caption"],
        copyright: CopyrightStatus::Unknown,
        gps: Some([37.7749, -122.4194]),
        map_gps: Some([37.7749, -122.4194]),
        map_available: true,
        rating: 3,
        label: Some(Label::Red),
        label_name: Some("Red".into()),
        labels: ALL_LABELS.into_iter().map(|label| LabelChoice { label, key: info_api::label_key(label), custom: None }).collect(),
        analysis: Some(Analysis { sharpness: 72.0, clipped: 0.04, group: Some(1), best: true }),
        availability: Some(Availability::Smart),
    }
}

#[derive(Default)]
struct InfoHost {
    preview_calls: usize,
    gate_calls: usize,
    gate: Option<String>,
    mini_maps: Vec<([f64; 2], f32)>,
}

impl info_view::Host for InfoHost {
    fn preview_only(&mut self, ui: &mut Ui, _reason: &str) -> bool {
        self.preview_calls += 1;
        ui.button("Reload from Disk").clicked()
    }

    fn map_gate(&mut self, _info: &Info) -> Option<String> {
        self.gate_calls += 1;
        self.gate.clone()
    }

    fn mini_map(&mut self, ui: &mut Ui, _info: &Info, pos: [f64; 2], width: f32) {
        self.mini_maps.push((pos, width));
        ui.allocate_exact_size(vec2(width.clamp(1.0, 480.0), 160.0), Sense::hover());
    }
}

struct InfoState {
    model: Info,
    host: InfoHost,
    hide: bool,
    actions: Vec<InfoAction>,
    capture: Capture,
}

impl InfoState {
    fn new(model: Info) -> Self {
        Self { model, host: InfoHost::default(), hide: false, actions: Vec::new(), capture: Capture::new() }
    }
}

impl Snapshot for InfoState {
    fn capture(&self) -> &Capture {
        &self.capture
    }

    fn capture_mut(&mut self) -> &mut Capture {
        &mut self.capture
    }
}

fn info_draw(ui: &mut Ui, state: &mut InfoState) {
    if state.hide {
        return;
    }
    let output = info_view::panel_view(
        ui,
        &state.model,
        &mut state.host,
        info_view::Chrome {
            workspace: true,
            histogram: true,
            captured: "May 1, 2026 12:00 PM",
            focus: Some("AF-C · Wide"),
            analysis: Some("Focus 72 · 4% clipped · best of its burst"),
            reveal_label: "Show in Finder",
            reveal_enabled: true,
            marks: None,
        },
        &Labels::default(),
        Options::default(),
    );
    state.actions.extend(output.actions);
}

#[test]
fn info_fields_keep_captured_targets_and_actions() {
    let state = Rc::new(RefCell::new(InfoState::new(info_model())));
    let mut h = harness(vec2(520., 2200.), state.clone(), info_draw);
    h.run_steps(3);
    for id in [
        "info:camera",
        "info:focus",
        "field:title",
        "field:caption",
        "field:copyright",
        "field:copyrightStatus",
        "field:gps",
        "icon:infoRename",
        "icon:infoReveal",
        "icon:editCaptureTime",
        "star:info:1",
        "label:red",
        "button:infoFor-target",
        "button:infoFor-selected",
        "button:allMetadata",
    ] {
        assert!(state.borrow().capture.has(id), "missing {id}");
    }
    assert!(state.borrow().actions.is_empty());

    click_id(&mut h, &state, "button:infoFor-target");
    assert_eq!(std::mem::take(&mut state.borrow_mut().actions), [InfoAction::SetScope(false)]);

    replace_text(&mut h, &state, "field:title", "Draft title");
    assert!(state.borrow().actions.is_empty(), "typing is not a commit");
    state.borrow_mut().model.targets = Arc::from([99u64]);
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(
        std::mem::take(&mut state.borrow_mut().actions),
        [InfoAction::SetMeta { key: "title", ids: Arc::from([42u64, 43]), value: "Draft title".into() }]
    );
    state.borrow_mut().model.targets = Arc::from([42u64, 43]);

    replace_text(&mut h, &state, "field:caption", "Shared caption");
    h.key_press(Key::Tab);
    h.run_steps(3);
    assert_eq!(
        std::mem::take(&mut state.borrow_mut().actions),
        [InfoAction::SetMeta { key: "caption", ids: Arc::from([42u64, 43]), value: "Shared caption".into() }]
    );

    click_id(&mut h, &state, "field:copyrightStatus");
    h.run_steps(2);
    h.get_by_label("Public Domain").click();
    h.run_steps(3);
    assert_eq!(
        std::mem::take(&mut state.borrow_mut().actions),
        [InfoAction::SetCopyright { ids: Arc::from([42u64, 43]), status: CopyrightStatus::PublicDomain }]
    );

    click_id(&mut h, &state, "label:blue");
    assert_eq!(std::mem::take(&mut state.borrow_mut().actions), [InfoAction::SetLabel { label: Some(Label::Blue) }]);

    for (id, action) in [
        ("icon:infoRename", InfoAction::Rename),
        ("icon:infoReveal", InfoAction::Reveal(42)),
        ("icon:editCaptureTime", InfoAction::EditCaptureTime),
        ("button:allMetadata", InfoAction::AllMetadata),
    ] {
        click_id(&mut h, &state, id);
        assert_eq!(std::mem::take(&mut state.borrow_mut().actions), [action]);
    }

    h.get_by_label("Rename Virtual Copy…").click();
    h.run_steps(3);
    assert_eq!(std::mem::take(&mut state.borrow_mut().actions), [InfoAction::RenameCopy { id: 42 }]);

    // A draft lives only while its field keeps drawing. After a photo switch with a pass gap it
    // cannot return on the replacement photo with the old targets.
    replace_text(&mut h, &state, "field:title", "Stale draft");
    let field_id = egui::Id::unique(("info-field", PHOTO.library, "title"));
    assert_eq!(info_view::draft(&h.ctx, field_id).map(|draft| draft.text), Some("Stale draft".into()));
    state.borrow_mut().hide = true;
    h.run_steps(2);
    assert!(info_view::draft(&h.ctx, field_id).is_none(), "a draft stopped for two passes is stale");
    {
        let mut s = state.borrow_mut();
        s.hide = false;
        s.model.photo = OTHER_PHOTO;
        s.model.targets = Arc::from([43u64]);
        s.model.fields[0].value = "Title B".into();
        s.actions.clear();
    }
    h.run_steps(3);
    assert!(info_view::draft(&h.ctx, field_id).is_none(), "the replacement photo does not inherit the old draft");
    click_id(&mut h, &state, "field:title");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(state.borrow().actions.is_empty(), "pressing Return on an unchanged field saves nothing");
}

#[test]
fn info_gps_host_slot_and_measurement_passes_stay_pure() {
    let mut model = info_model();
    model.preview_only = Some("embedded preview".into());
    let state = Rc::new(RefCell::new(InfoState::new(model)));
    let mut h = harness(vec2(520., 2200.), state.clone(), info_draw);
    h.run_steps(3);
    assert!(!state.borrow().host.mini_maps.is_empty(), "the real pass hands the active GPS to the host mini-map");
    assert_eq!(state.borrow().host.mini_maps.last().map(|(pos, _)| *pos), Some([37.7749, -122.4194]));
    assert!(state.borrow().host.mini_maps.last().is_some_and(|(_, width)| *width > 0.0));
    assert!(state.borrow().host.preview_calls > 0);

    click_id(&mut h, &state, "button:showOnMap");
    let actions = std::mem::take(&mut state.borrow_mut().actions);
    assert!(matches!(actions.as_slice(), [InfoAction::OpenUrl(url)] if url.contains("37.774900") && url.contains("-122.419400")), "{actions:?}");
    click_id(&mut h, &state, "button:fillLocation");
    assert_eq!(std::mem::take(&mut state.borrow_mut().actions), [InfoAction::FillLocation]);

    let before = state.borrow().host.mini_maps.len();
    state.borrow_mut().host.gate = Some("Private place".into());
    h.run_steps(2);
    assert_eq!(state.borrow().host.mini_maps.len(), before, "a gated place does not ask for tiles");
    assert!(state.borrow().host.gate_calls > 0);
    assert!(state.borrow().capture.has("button:showPrivateMap"));
    click_id(&mut h, &state, "button:showPrivateMap");
    assert_eq!(std::mem::take(&mut state.borrow_mut().actions), [InfoAction::ShowPrivateMap]);
    state.borrow_mut().host.gate = None;
    h.run_steps(2);
    assert!(state.borrow().host.mini_maps.len() > before);

    // Return commits the field's draft to the photos and targets captured when the edit started.
    replace_text(&mut h, &state, "field:title", "Draft header");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(
        state.borrow_mut().actions.iter().any(|action| matches!(action, InfoAction::SetMeta { key: "title", value, .. } if value == "Draft header"))
    );
    state.borrow_mut().actions.clear();

    // A draft survives consecutive speculative passes, and those passes neither publish targets,
    // settle the draft, nor call the host's map/preview hooks or click through stale coordinates.
    replace_text(&mut h, &state, "field:title", "Draft survives");
    let field_id = egui::Id::unique(("info-field", PHOTO.library, "title"));
    let before_draft: FieldEdit = h.ctx.data(|d| d.get_temp(field_id)).expect("the field draft");
    for pass in [Pass::Sizing, Pass::Measure] {
        state.borrow_mut().capture.pass = pass;
        h.run_steps(1);
        assert!(state.borrow().capture.rects.is_empty() && state.borrow().capture.hits.is_empty(), "{pass:?} published targets");
        assert!(state.borrow().actions.is_empty(), "{pass:?} emitted an action");
        let after: FieldEdit = h.ctx.data(|d| d.get_temp(field_id)).expect("the draft remains");
        assert_eq!(
            (&after.text, &after.start, after.ids.as_ref(), after.mixed, after.typed),
            (&before_draft.text, &before_draft.start, before_draft.ids.as_ref(), before_draft.mixed, before_draft.typed),
            "{pass:?} changed the draft"
        );
    }
    state.borrow_mut().capture.pass = Pass::Real;
    h.run_steps(2);

    let title = state.borrow().capture.rect("field:title").center();
    let map = state.borrow().capture.rect("button:showOnMap").center();
    let all = state.borrow().capture.rect("button:allMetadata").center();
    let counters = (state.borrow().host.preview_calls, state.borrow().host.gate_calls, state.borrow().host.mini_maps.len());
    for pass in [Pass::Sizing, Pass::Measure] {
        state.borrow_mut().capture.pass = pass;
        h.run_steps(1);
        assert!(state.borrow().capture.rects.is_empty() && state.borrow().capture.hits.is_empty(), "{pass:?} published targets");
        assert!(state.borrow().actions.is_empty(), "{pass:?} emitted an action");
        let now = (state.borrow().host.preview_calls, state.borrow().host.gate_calls, state.borrow().host.mini_maps.len());
        assert_eq!(now, counters, "{pass:?} called a host rendering hook");
        for at in [title, map, all] {
            click_at(&mut h, at);
        }
        assert!(state.borrow().actions.is_empty(), "{pass:?} acted on stale coordinates");
        let now = (state.borrow().host.preview_calls, state.borrow().host.gate_calls, state.borrow().host.mini_maps.len());
        assert_eq!(now, counters, "{pass:?} called a host rendering hook under input");
    }
    state.borrow_mut().capture.pass = Pass::Real;
    h.run_steps(2);
}

// ---------------------------------------------------------------------------------------------
// Keywords

fn kw_chip(path: &str, have: usize, of: usize) -> Chip {
    Chip { path: path.into(), have, of }
}

fn keyword_model(view: View) -> KeywordModel {
    KeywordModel {
        owner: Owner { library: 9, active: Some(42), selected: Arc::from([42u64, 43]), changes: 4 },
        selection_key: 77,
        chips: Arc::new(vec![kw_chip("beach", 2, 2), kw_chip("Places|Lisbon", 2, 2), kw_chip("sea", 1, 2)]),
        groups: Arc::new(vec![Group { parent: "Places".into(), chips: vec![("Lisbon".into(), kw_chip("Places|Lisbon", 2, 2))] }]),
        names: Arc::new(Vec::new()),
        sets: KeywordSets {
            current: "Trip".into(),
            recent: false,
            names: vec![RECENT.into(), "Trip".into()],
            slots: vec!["beach".into(), "sea".into()],
        },
        suggestions: Arc::new(vec!["Weddings".into(), "Italy|Rome|Market".into()]),
        have: vec!["beach".into(), "Places|Lisbon".into()],
        selected_photos: 2,
        view,
        layout: Layout::Paths,
        show_all: false,
        painting: None,
        painter_text: "beach".into(),
        focus_keywords: None,
        workspace: false,
    }
}

struct KeywordHost {
    completions: usize,
    parse_error: Option<String>,
    parse_calls: Vec<String>,
    apply_calls: Vec<(Owner, Vec<u64>, Entered)>,
    add_calls: Vec<(Vec<u64>, Vec<String>)>,
    errors: Vec<String>,
    add_ok: bool,
    apply_ok: bool,
}

impl KeywordHost {
    fn ready() -> Self {
        Self {
            completions: 0,
            parse_error: None,
            parse_calls: Vec::new(),
            apply_calls: Vec::new(),
            add_calls: Vec::new(),
            errors: Vec::new(),
            add_ok: true,
            apply_ok: true,
        }
    }

    fn counts(&self) -> (usize, usize, usize, usize, usize) {
        (self.completions, self.parse_calls.len(), self.apply_calls.len(), self.add_calls.len(), self.errors.len())
    }
}

impl keywords_view::Host for KeywordHost {
    fn completions(&mut self, _current: &[String], typed: &str) -> Offers {
        self.completions += 1;
        if typed == "lis" {
            Offers { keywords: vec!["Places|Lisbon".into()], create: Some("lis".into()) }
        } else if typed.trim().is_empty() {
            Offers::default()
        } else {
            Offers { keywords: Vec::new(), create: Some(typed.trim().to_owned()) }
        }
    }

    fn typed_before(&mut self, text: &str) -> Vec<String> {
        text.rsplit_once(',')
            .map(|(before, _)| before.split(',').map(str::trim).filter(|k| !k.is_empty()).map(str::to_owned).collect())
            .unwrap_or_default()
    }

    fn typed_names(&mut self, text: &str) -> Vec<String> {
        text.split(',').map(str::trim).filter(|k| !k.is_empty()).map(str::to_owned).collect()
    }

    fn add_keywords(&mut self, _ctx: &egui::Context, _owner: &Owner, ids: &[u64], keywords: &[String]) -> bool {
        self.add_calls.push((ids.to_vec(), keywords.to_vec()));
        self.add_ok
    }

    fn parse_enter(&mut self, _start: &[Chip], text: &str) -> Result<Entered, String> {
        self.parse_calls.push(text.to_owned());
        if let Some(error) = &self.parse_error {
            return Err(error.clone());
        }
        Ok(Entered { add: vec![text.trim().to_owned()], remove: Vec::new() })
    }

    fn apply_enter(&mut self, _ctx: &egui::Context, owner: &Owner, ids: &[u64], entered: &Entered) -> bool {
        self.apply_calls.push((owner.clone(), ids.to_vec(), entered.clone()));
        self.apply_ok
    }

    fn error(&mut self, _ctx: &egui::Context, message: &str) {
        self.errors.push(message.to_owned());
    }
}

struct KeywordState {
    model: KeywordModel,
    host: KeywordHost,
    changes: Vec<KeywordChange>,
    actions: Vec<KeywordAction>,
    capture: Capture,
}

impl KeywordState {
    fn new(model: KeywordModel) -> Self {
        Self { model, host: KeywordHost::ready(), changes: Vec::new(), actions: Vec::new(), capture: Capture::new() }
    }
}

impl Snapshot for KeywordState {
    fn capture(&self) -> &Capture {
        &self.capture
    }

    fn capture_mut(&mut self) -> &mut Capture {
        &mut self.capture
    }
}

fn keyword_draw(ui: &mut Ui, state: &mut KeywordState) {
    let output = keywords_view::panel(ui, &state.model, &mut state.host, &Labels::default(), Options::default());
    state.changes.extend(output.changes);
    state.actions.extend(output.actions);
}

fn take_keyword_actions(state: &Rc<RefCell<KeywordState>>) -> Vec<KeywordAction> {
    let mut actions = std::mem::take(&mut state.borrow_mut().actions);
    actions.retain(|action| !matches!(action, KeywordAction::PainterText(_)));
    actions
}

#[test]
fn keywords_chips_suggestions_sets_and_views_emit_typed_changes() {
    let state = Rc::new(RefCell::new(KeywordState::new(keyword_model(View::Keywords))));
    let mut h = harness(vec2(460., 1000.), state.clone(), keyword_draw);
    h.run_steps(3);
    let owner = state.borrow().model.owner.clone();
    for id in [
        "keywordChip:beach",
        "keywordChip:Places|Lisbon",
        "keywordChipPartial:sea",
        "keywordChipRemove:sea",
        "kwSuggest:Weddings",
        "kwSuggest:Italy|Rome|Market",
        "keywordScope",
        "keywordSetCombo",
        "kwSet:1",
        "kwSet:2",
        "field:keyword",
        "field:keywordPainter",
    ] {
        assert!(state.borrow().capture.has(id), "missing {id}");
    }

    click_id(&mut h, &state, "keywordChipRemove:sea");
    assert_eq!(std::mem::take(&mut state.borrow_mut().changes), [KeywordChange::Remove { owner: owner.clone(), path: "sea".into(), have: 1 }]);
    click_id(&mut h, &state, "kwSuggest:Weddings");
    assert_eq!(std::mem::take(&mut state.borrow_mut().changes), [KeywordChange::Add { owner: owner.clone(), keyword: "Weddings".into() }]);
    click_id(&mut h, &state, "kwSet:2");
    assert_eq!(std::mem::take(&mut state.borrow_mut().changes), [KeywordChange::ToggleSet { owner: owner.clone(), index: 2 }]);

    click_id(&mut h, &state, "keywordView:containing");
    assert_eq!(take_keyword_actions(&state), [KeywordAction::View(View::Containing)]);
    {
        let mut s = state.borrow_mut();
        s.model.view = View::Containing;
        s.model.names = Arc::new(vec![kw_chip("beach", 2, 2), kw_chip("sea", 1, 2)]);
    }
    h.run_steps(2);
    assert!(state.borrow().capture.has("keywordContaining:beach"));
    assert!(state.borrow().capture.has("keywordContaining:sea"));
    {
        let mut s = state.borrow_mut();
        s.model.view = View::WillExport;
        s.model.names = Arc::new(Vec::new());
    }
    h.run_steps(2);
    assert!(!state.borrow().capture.rects.iter().any(|(id, _)| id.starts_with("keywordExport:")));
    assert!(painted(&h).iter().any(|text| text == "No keywords are exported"));
    state.borrow_mut().model.view = View::Keywords;
    h.run_steps(2);

    click_id(&mut h, &state, "keywordSetCombo");
    h.run_steps(2);
    assert!(state.borrow().capture.has("keywordSetMenu:edit"));
    h.get_by_label("Save Current Keywords as Set…");
    h.get_by_label("Delete “Trip”");
    click_id(&mut h, &state, "keywordSetMenu:edit");
    let mut slots = vec!["beach".to_string(), "sea".to_string()];
    slots.resize(9, String::new());
    assert_eq!(take_keyword_actions(&state), [KeywordAction::EditSet { replaces: Some("Trip".into()), name: "Trip".into(), slots }]);
    click_id(&mut h, &state, "keywordSetCombo");
    h.run_steps(2);
    h.get_by_label("Save Current Keywords as Set…").click();
    h.run_steps(3);
    assert_eq!(take_keyword_actions(&state), [KeywordAction::SaveSet]);
    click_id(&mut h, &state, "keywordSetCombo");
    h.run_steps(2);
    h.get_by_label("Delete “Trip”").click();
    h.run_steps(3);
    assert_eq!(std::mem::take(&mut state.borrow_mut().changes), [KeywordChange::DeleteSet { name: "Trip".into() }]);
    click_id(&mut h, &state, "keywordSetCombo");
    h.run_steps(2);
    h.get_by_label("Recent Keywords").click();
    h.run_steps(3);
    assert_eq!(std::mem::take(&mut state.borrow_mut().changes), [KeywordChange::UseSet { name: RECENT.into() }]);

    {
        let mut s = state.borrow_mut();
        s.model.layout = Layout::Grouped;
        s.model.suggestions = Arc::new(vec!["Italy|Rome|Market".into(), "France|Paris|Market".into()]);
    }
    h.run_steps(3);
    assert!(state.borrow().capture.has("keywordGroup:Places"));
    let labels = painted(&h);
    assert!(labels.iter().any(|text| text == "+ Italy › Rome › Market"), "{labels:?}");
    assert!(labels.iter().any(|text| text == "+ France › Paris › Market"), "{labels:?}");
}

#[test]
fn keywords_add_field_autocomplete_and_native_tab_cycle() {
    let state = Rc::new(RefCell::new(KeywordState::new(keyword_model(View::Keywords))));
    let mut h = harness(vec2(460., 1000.), state.clone(), keyword_draw);
    h.run_steps(3);

    click_id(&mut h, &state, "field:keyword");
    assert!(keywords_view::field_focused(&h.ctx));
    h.event(Event::Text("lis".into()));
    h.run_steps(3);
    assert!(state.borrow().capture.has("kwComplete:Places|Lisbon"));
    assert!(state.borrow().capture.has("kwCompleteCreate"));
    h.key_press(Key::ArrowDown);
    h.run_steps(2);
    assert!(state.borrow().capture.has("kwCompleteAt:Places|Lisbon"));
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(state.borrow().host.add_calls, [(vec![42, 43], vec!["Places|Lisbon".to_string()])]);

    // Typing before the last comma carries those complete names along with the pick/Return value.
    h.event(Event::Text("harbor, beach".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(state.borrow().host.add_calls.last(), Some(&(vec![42, 43], vec!["harbor".to_string(), "beach".to_string()])));

    // The native Tab cycle runs through the four view choices and the chips to the painter field,
    // and Shift+Tab returns through the same controls to the add field with its draft intact.
    replace_text(&mut h, &state, "field:keyword", "kept draft");
    assert!(state.borrow().actions.iter().all(|action| matches!(action, KeywordAction::PainterText(_))), "focus alone changes no view");
    for name in ["enter", "keywords", "containing", "willExport"] {
        let id = format!("keywordView:{name}");
        for _ in 0..12 {
            h.key_press(Key::Tab);
            h.run_steps(2);
            if control_focused(&h, &state, &id) {
                break;
            }
        }
        assert!(control_focused(&h, &state, &id), "Tab did not reach {id}");
    }
    for _ in 0..24 {
        if text_field::focused(&h.ctx, "field:keywordPainter") {
            break;
        }
        h.key_press(Key::Tab);
        h.run_steps(2);
    }
    assert!(text_field::focused(&h.ctx, "field:keywordPainter"));
    for name in ["willExport", "containing", "keywords", "enter"] {
        let id = format!("keywordView:{name}");
        for _ in 0..16 {
            shift_tab(&mut h);
            if control_focused(&h, &state, &id) {
                break;
            }
        }
        assert!(control_focused(&h, &state, &id), "Shift+Tab did not reach {id}");
    }
    shift_tab(&mut h);
    assert!(keywords_view::field_focused(&h.ctx), "Shift+Tab returns to the add field");
    assert_eq!(
        h.ctx.data(|data| data.get_temp::<String>(egui::Id::unique("kw-input"))),
        Some("kept draft".into()),
        "the add draft was not replaced by the painter's field"
    );

    // Space and Return both activate a focused view choice without changing the document.
    h.key_press(Key::Tab);
    h.run_steps(2);
    assert!(control_focused(&h, &state, "keywordView:enter"));
    h.key_press(Key::Space);
    h.run_steps(3);
    assert_eq!(take_keyword_actions(&state), [KeywordAction::View(View::Enter)]);
    state.borrow_mut().model.view = View::Enter;
    h.run_steps(2);
    tab_to_control(&mut h, &state, "keywordView:keywords");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(take_keyword_actions(&state), [KeywordAction::View(View::Keywords)]);
}

#[test]
fn keywords_enter_draft_refusal_stale_rejection_and_measurement_purity() {
    let state = Rc::new(RefCell::new(KeywordState::new(keyword_model(View::Enter))));
    let mut h = harness(vec2(460., 1000.), state.clone(), keyword_draw);
    h.run_steps(3);

    click_id(&mut h, &state, "field:enterKeywords");
    h.run_steps(2);
    assert!(text_field::focused(&h.ctx, "field:enterKeywords"));
    h.key_press_modifiers(Modifiers { ctrl: true, command: true, ..Default::default() }, Key::A);
    h.run_steps(2);
    h.event(Event::Text("beach, Harbor".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(state.borrow().host.parse_calls.last().map(String::as_str), Some("beach, Harbor"));
    assert_eq!(
        state.borrow().host.apply_calls.last(),
        Some(&(state.borrow().model.owner.clone(), vec![42, 43], Entered { add: vec!["beach, Harbor".into()], remove: Vec::new() }))
    );
    assert!(!keywords_view::has_enter_draft(&h.ctx));

    state.borrow_mut().host.parse_error = Some("Harbor*".into());
    let applied = state.borrow().host.apply_calls.len();
    replace_text(&mut h, &state, "field:enterKeywords", "beach, Harbor*");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(state.borrow().host.apply_calls.len(), applied, "a refused edit is not applied");
    assert!(state.borrow().host.errors.last().is_some_and(|error| error.contains("Harbor*")));
    assert!(keywords_view::has_enter_draft(&h.ctx), "the refused text stays for correction");
    assert!(!keywords_view::has_pending_enter_draft(&h.ctx), "a refused draft is not retried when the box folds");

    state.borrow_mut().host.parse_error = None;
    replace_text(&mut h, &state, "field:enterKeywords", "beach, Harbor");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(state.borrow().host.apply_calls.len(), applied + 1);
    assert!(!keywords_view::has_enter_draft(&h.ctx));

    replace_text(&mut h, &state, "field:enterKeywords", "beach, stale");
    assert!(keywords_view::has_enter_draft(&h.ctx));
    {
        let mut s = state.borrow_mut();
        s.model.owner.selected = Arc::from([42u64]);
    }
    let owner = state.borrow().model.owner.clone();
    keywords_view::forget_stale_enter_keywords(&h.ctx, &owner);
    assert!(!keywords_view::has_enter_draft(&h.ctx), "a changed photo selection forgets the old Enter draft");
    state.borrow_mut().model.owner.selected = Arc::from([42u64, 43]);
    h.run_steps(2);

    // Enter Keywords draft: measurement and sizing keep the text and call no host hook.
    click_id(&mut h, &state, "field:enterKeywords");
    h.run_steps(2);
    h.key_press_modifiers(Modifiers { ctrl: true, command: true, ..Default::default() }, Key::A);
    h.run_steps(2);
    h.event(Event::Text("beach, kept".into()));
    h.run_steps(2);
    let draft_id = egui::Id::unique("kw-enter");
    let before = h.ctx.data(|data| data.get_temp::<Draft>(draft_id)).expect("the Enter draft");
    for pass in [Pass::Sizing, Pass::Measure] {
        state.borrow_mut().capture.pass = pass;
        state.borrow_mut().actions.clear();
        state.borrow_mut().changes.clear();
        let counts = state.borrow().host.counts();
        h.run_steps(1);
        assert!(state.borrow().capture.rects.is_empty() && state.borrow().capture.hits.is_empty(), "{pass:?} published targets");
        assert!(
            state.borrow().changes.is_empty() && state.borrow().actions.is_empty(),
            "{pass:?} emitted changes={:?} actions={:?}",
            state.borrow().changes,
            state.borrow().actions
        );
        assert_eq!(state.borrow().host.counts(), counts, "{pass:?} called a host hook");
        let after = h.ctx.data(|data| data.get_temp::<Draft>(draft_id)).expect("the draft remains");
        assert_eq!((after.text.as_str(), after.refused, after.ids.as_ref()), (before.text.as_str(), before.refused, before.ids.as_ref()));
    }
    state.borrow_mut().capture.pass = Pass::Real;

    // Add keyword draft: speculative passes keep its text without re-running offers or the host.
    state.borrow_mut().model.view = View::Keywords;
    h.run_steps(2);
    click_id(&mut h, &state, "field:keyword");
    h.event(Event::Text("sea,".into()));
    h.run_steps(2);
    for pass in [Pass::Sizing, Pass::Measure] {
        state.borrow_mut().capture.pass = pass;
        state.borrow_mut().actions.clear();
        state.borrow_mut().changes.clear();
        let counts = state.borrow().host.counts();
        h.run_steps(1);
        assert!(state.borrow().capture.rects.is_empty() && state.borrow().capture.hits.is_empty(), "{pass:?} published targets");
        assert!(state.borrow().changes.is_empty() && state.borrow().actions.is_empty(), "{pass:?} emitted an action");
        assert_eq!(state.borrow().host.counts(), counts, "{pass:?} asked for offers or operated the host");
        assert_eq!(h.ctx.data(|data| data.get_temp::<String>(egui::Id::unique("kw-input"))), Some("sea,".into()), "{pass:?} lost the add draft");
    }
    state.borrow_mut().capture.pass = Pass::Real;
    h.run_steps(2);
    click_id(&mut h, &state, "field:keyword");
    h.run_steps(2);
    let added = state.borrow().host.add_calls.len();
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(state.borrow().host.add_calls.len(), added + 1);
}

// ---------------------------------------------------------------------------------------------
// Negative

fn neg_slider(spec: SliderSpec, value: f64) -> lightcraft_workspace_api::edit::Slider {
    spec.slider(value, true)
}

fn negative_model() -> NegativeModel {
    NegativeModel {
        photo: PHOTO,
        active: true,
        enabled: true,
        advanced: true,
        hidden: false,
        shown: true,
        preset: "lab_standard".into(),
        presets: vec!["lab_standard", "lab_soft"],
        base: Some([0.1, 0.2, 0.3]),
        base_rgb: Some([100, 120, 140]),
        base_fallback: "Measured",
        gray: None,
        gray_rgb: None,
        gray_fallback: "None",
        measure_neutral: true,
        tone: String::new(),
        tone_default: "Lab Standard",
        look: String::new(),
        look_default: "Neutral",
        wb: "as_is".into(),
        border_percent: 2.5,
        simple: vec![
            neg_slider(SliderSpec { id: "negative.exposure", label: "Exposure", min: -2.0, max: 2.0, default: 0.0, step: 0.05, decimals: 2 }, 0.5),
            neg_slider(
                SliderSpec { id: "negative.contrast", label: "Contrast", min: -100.0, max: 100.0, default: 0.0, step: 1.0, decimals: 0 },
                10.0,
            ),
        ],
        advanced_rows: vec![neg_slider(
            SliderSpec { id: "negative.highlights", label: "Highlights", min: -100.0, max: 100.0, default: 0.0, step: 1.0, decimals: 0 },
            -15.0,
        )],
        selection_count: 2,
    }
}

struct NegativeState {
    model: NegativeModel,
    host: negative_view::Host,
    context: slider_view::Context,
    actions: Vec<NegativeAction>,
    focus: Vec<egui::Id>,
    capture: Capture,
}

impl NegativeState {
    fn new(model: NegativeModel) -> Self {
        Self {
            model,
            host: negative_view::Host::default(),
            context: slider_view::Context { workspace: true, epoch: 1 },
            actions: Vec::new(),
            focus: Vec::new(),
            capture: Capture::new(),
        }
    }
}

impl Snapshot for NegativeState {
    fn capture(&self) -> &Capture {
        &self.capture
    }

    fn capture_mut(&mut self) -> &mut Capture {
        &mut self.capture
    }
}

fn negative_draw(ui: &mut Ui, state: &mut NegativeState) {
    let output = negative_view::panel_view(ui, &state.model, state.host, state.context, &Labels::default());
    state.actions.extend(output.actions);
    state.focus.extend(output.focus);
}

fn assert_negative_controls_present(state: &Rc<RefCell<NegativeState>>) {
    for id in [
        "check:negativeOn",
        "button:negativeMode-simple",
        "button:negativeMode-advanced",
        "dropdown:negative-preset",
        "icon:negBase",
        "icon:negGray",
        "button:negative-clearBase",
        "dropdown:negative-balance",
        "dropdown:negative-tone",
        "dropdown:negative-look",
        "dropdown:negative-wb",
        "slider:negative.exposure",
        "slider:negative.contrast",
        "slider:negative.highlights",
        "sliderLabel:negative.exposure",
        "button:negative-measure",
        "button:negative-done",
        "button:negative-roll",
    ] {
        assert!(state.borrow().capture.has(id), "missing {id}");
    }
    assert!(state.borrow().actions.is_empty());
}

fn negative_menu_and_picker_actions(h: &mut Harness<'static>, state: &Rc<RefCell<NegativeState>>) {
    click_id(h, state, "check:negativeOn");
    assert_eq!(std::mem::take(&mut state.borrow_mut().actions), [NegativeAction::Set { photo: PHOTO, change: NegativeChange::Enabled(false) }]);
    click_id(h, state, "button:negativeMode-simple");
    assert_eq!(std::mem::take(&mut state.borrow_mut().actions), [NegativeAction::Set { photo: PHOTO, change: NegativeChange::Advanced(false) }]);

    click_id(h, state, "dropdown:negative-preset");
    h.run_steps(2);
    click_id(h, state, "negative-preset:lab_soft");
    assert_eq!(
        std::mem::take(&mut state.borrow_mut().actions),
        [NegativeAction::Set { photo: PHOTO, change: NegativeChange::Preset("lab_soft".into()) }]
    );

    for (dropdown, option, change) in [
        ("dropdown:negative-balance", "negative-balance:scene", NegativeChange::Balance(Balance::Scene)),
        ("dropdown:negative-tone", "negative-tone:lab_soft", NegativeChange::Tone(Some("lab_soft".into()))),
        ("dropdown:negative-look", "negative-look:lab_warm", NegativeChange::Look(Some("lab_warm".into()))),
        ("dropdown:negative-wb", "negative-wb:warm", NegativeChange::Wb("warm".into())),
    ] {
        click_id(h, state, dropdown);
        h.run_steps(2);
        click_id(h, state, option);
        assert_eq!(std::mem::take(&mut state.borrow_mut().actions), [NegativeAction::Set { photo: PHOTO, change }]);
    }

    click_id(h, state, "icon:negBase");
    assert_eq!(std::mem::take(&mut state.borrow_mut().actions), [NegativeAction::ArmSelector { photo: PHOTO, picker: Picker::Base }]);
    state.borrow_mut().host.armed = Some(Picker::Base);
    h.run_steps(2);
    click_id(h, state, "icon:negBase");
    assert_eq!(std::mem::take(&mut state.borrow_mut().actions), [NegativeAction::ClearTool]);
    state.borrow_mut().host.armed = None;
    h.run_steps(2);
    click_id(h, state, "button:negative-clearBase");
    assert_eq!(std::mem::take(&mut state.borrow_mut().actions), [NegativeAction::Set { photo: PHOTO, change: NegativeChange::ClearBase }]);
    click_id(h, state, "icon:negGray");
    assert_eq!(std::mem::take(&mut state.borrow_mut().actions), [NegativeAction::ArmSelector { photo: PHOTO, picker: Picker::Gray }]);

    click_id(h, state, "button:negative-measure");
    assert_eq!(std::mem::take(&mut state.borrow_mut().actions), [NegativeAction::Set { photo: PHOTO, change: NegativeChange::Measure }]);
    click_id(h, state, "button:negative-done");
    assert_eq!(std::mem::take(&mut state.borrow_mut().actions), [NegativeAction::Done]);
    click_id(h, state, "button:negative-roll");
    assert_eq!(std::mem::take(&mut state.borrow_mut().actions), [NegativeAction::Set { photo: PHOTO, change: NegativeChange::MeasureRoll }]);
}

fn negative_slider_and_visibility(h: &mut Harness<'static>, state: &Rc<RefCell<NegativeState>>) {
    // Keyboard stepping and double-click reset use the shared slider row and emit typed edits.
    tab_to_control(h, state, "slider:negative.exposure");
    h.key_press(Key::ArrowUp);
    h.run_steps(3);
    let actions = std::mem::take(&mut state.borrow_mut().actions);
    assert!(matches!(actions.as_slice(), [NegativeAction::Edit(edit)] if edit.control == "negative.exposure" && edit.value > 0.5), "{actions:?}");
    let exposure_label = state.borrow().capture.rect("sliderLabel:negative.exposure").center();
    double_click_at(h, exposure_label);
    let actions = std::mem::take(&mut state.borrow_mut().actions);
    assert!(
        matches!(actions.as_slice(), [NegativeAction::Edit(edit)] if edit.control == "negative.exposure" && edit.phase == EditPhase::Set && edit.value == 0.0),
        "double-click did not reset the slider: {actions:?}"
    );

    // Simple hides Advanced rows; off shows only Done.
    state.borrow_mut().model.advanced = false;
    h.run_steps(2);
    assert!(!state.borrow().capture.has("icon:negBase"));
    assert!(!state.borrow().capture.has("dropdown:negative-tone"));
    assert!(state.borrow().capture.has("slider:negative.exposure"));
    state.borrow_mut().model.advanced = true;
    state.borrow_mut().model.enabled = false;
    state.borrow_mut().model.shown = false;
    h.run_steps(2);
    assert!(!state.borrow().capture.has("dropdown:negative-preset"));
    assert!(state.borrow().capture.has("button:negative-done"));
    state.borrow_mut().model.enabled = true;
    state.borrow_mut().model.shown = true;
    h.run_steps(2);
}

fn negative_speculative_purity(h: &mut Harness<'static>, state: &Rc<RefCell<NegativeState>>) {
    let stale = [
        state.borrow().capture.rect("check:negativeOn").center(),
        state.borrow().capture.rect("icon:negBase").center(),
        state.borrow().capture.rect("slider:negative.exposure").center(),
    ];
    state.borrow_mut().actions.clear();
    state.borrow_mut().focus.clear();
    let held = focused_control(h);
    for pass in [Pass::Sizing, Pass::Measure] {
        state.borrow_mut().capture.pass = pass;
        h.run_steps(2);
        assert!(state.borrow().capture.rects.is_empty() && state.borrow().capture.hits.is_empty(), "{pass:?} published targets");
        assert!(state.borrow().actions.is_empty() && state.borrow().focus.is_empty(), "{pass:?} emitted output");
        for at in stale {
            click_at(h, at);
        }
        h.key_press(Key::ArrowUp);
        h.run_steps(2);
        assert!(state.borrow().actions.is_empty() && state.borrow().focus.is_empty(), "{pass:?} acted under stale input");
        assert_eq!(focused_control(h), held, "{pass:?} changed keyboard focus");
    }
    state.borrow_mut().capture.pass = Pass::Real;
    h.run_steps(2);
}

#[test]
fn negative_controls_pickers_reset_and_measurement_are_typed_and_pure() {
    let state = Rc::new(RefCell::new(NegativeState::new(negative_model())));
    let mut h = harness(vec2(460., 1100.), state.clone(), negative_draw);
    h.run_steps(3);
    assert_negative_controls_present(&state);
    negative_menu_and_picker_actions(&mut h, &state);
    negative_slider_and_visibility(&mut h, &state);
    negative_speculative_purity(&mut h, &state);
}

// ---------------------------------------------------------------------------------------------
// Bursts

fn burst_model(drag: Option<Drag>) -> BurstsModel {
    let shown: Shown = Arc::new(vec![(1, vec![10, 11]), (2, vec![20])]);
    let all: All = Arc::new(HashMap::from([(1, vec![10, 11]), (2, vec![20])]));
    BurstsModel { shown, all, drag }
}

struct BurstsHost {
    photos: HashMap<u64, PhotoInfo>,
    thumbnails: HashMap<u64, (TextureId, Vec2)>,
    photo_calls: Vec<u64>,
    thumb_calls: Vec<(u64, usize)>,
    auto_scroll_calls: usize,
    hints: Vec<String>,
}

impl BurstsHost {
    fn new() -> Self {
        let photo = |id, name: &str, pick, flag, selection, focus| PhotoInfo { id, file_name: name.into(), pick, flag, selection, focus };
        Self {
            photos: HashMap::from([
                (10, photo(10, "a.raw", true, Flag::Pick, Selection::Active, 80)),
                (11, photo(11, "b.raw", false, Flag::None, Selection::Selected, 60)),
                (20, photo(20, "c.raw", true, Flag::Reject, Selection::None, 70)),
            ]),
            thumbnails: HashMap::from([(10, (TextureId::User(10), vec2(300.0, 200.0))), (20, (TextureId::User(20), vec2(200.0, 300.0)))]),
            photo_calls: Vec::new(),
            thumb_calls: Vec::new(),
            auto_scroll_calls: 0,
            hints: Vec::new(),
        }
    }
}

impl bursts_view::Host for BurstsHost {
    fn auto_scroll(&mut self, _ui: &Ui) {
        self.auto_scroll_calls += 1;
    }

    fn photo(&mut self, id: u64) -> Option<PhotoInfo> {
        self.photo_calls.push(id);
        self.photos.get(&id).cloned()
    }

    fn thumbnail(&mut self, id: u64, cell_px: usize) -> Option<(TextureId, Vec2)> {
        self.thumb_calls.push((id, cell_px));
        self.thumbnails.get(&id).copied()
    }

    fn drag_hint(&mut self, _ctx: &egui::Context, text: String) {
        self.hints.push(text);
    }
}

struct BurstsState {
    model: BurstsModel,
    host: BurstsHost,
    actions: Vec<BurstsAction>,
    capture: Capture,
}

impl BurstsState {
    fn new(model: BurstsModel) -> Self {
        Self { model, host: BurstsHost::new(), actions: Vec::new(), capture: Capture::new() }
    }
}

impl Snapshot for BurstsState {
    fn capture(&self) -> &Capture {
        &self.capture
    }

    fn capture_mut(&mut self) -> &mut Capture {
        &mut self.capture
    }
}

fn bursts_draw(ui: &mut Ui, state: &mut BurstsState) {
    let output = bursts_view::panel(ui, &state.model, &mut state.host, &Labels::default());
    state.actions.extend(output.actions);
}

#[test]
fn bursts_rows_thumbnail_slot_drag_actions_and_measurement_purity() {
    let state = Rc::new(RefCell::new(BurstsState::new(burst_model(None))));
    let mut h = harness(vec2(460., 700.), state.clone(), bursts_draw);
    h.run_steps(3);
    for id in ["burst:1", "burst:2", "burstPhoto:10", "burstPhoto:11", "burstPhoto:20", "burstPick:1", "burstPick:2", "burst:new", "burst:none"] {
        assert!(state.borrow().capture.has(id), "missing {id}");
    }
    assert!(state.borrow().host.thumb_calls.iter().any(|(id, px)| *id == 10 && *px >= 68));
    assert!(state.borrow().host.photo_calls.contains(&10));
    assert!(state.borrow().actions.is_empty());

    click_id(&mut h, &state, "burstPhoto:10");
    assert_eq!(std::mem::take(&mut state.borrow_mut().actions), [BurstsAction::Select(10)]);

    // Dragging a burst title takes every member, including members the view leaves out.
    let title = state.borrow().capture.rect("burst:1").center();
    button(&mut h, title, true);
    h.event(Event::PointerMoved(title + vec2(12.0, 0.0)));
    h.run_steps(2);
    assert_eq!(std::mem::take(&mut state.borrow_mut().actions), [BurstsAction::StartDrag(vec![10, 11])]);
    h.event(Event::PointerButton { pos: title + vec2(12.0, 0.0), button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    state.borrow_mut().actions.clear();

    // Dragging a photo to New burst shows the typed hint and on release emits one Drop target.
    let from = state.borrow().capture.rect("burstPhoto:10").center();
    let new = state.borrow().capture.rect("burst:new").center();
    button(&mut h, from, true);
    h.event(Event::PointerMoved(from + vec2(12.0, 0.0)));
    h.run_steps(2);
    state.borrow_mut().actions.clear();
    state.borrow_mut().model.drag = Some(Drag { ids: vec![10], scored: true, from_group: Some(1) });
    h.event(Event::PointerMoved(new));
    h.run_steps(2);
    assert!(state.borrow().host.hints.iter().any(|hint| hint == "New burst"), "{:?}", state.borrow().host.hints);
    h.event(Event::PointerButton { pos: new, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(3);
    assert_eq!(std::mem::take(&mut state.borrow_mut().actions), [BurstsAction::Drop { ids: vec![10], target: Target::New }]);
    state.borrow_mut().model.drag = None;
    h.run_steps(2);

    // Dropping a photo on the left half of the burst's first photo proposes making it the pick.
    let from = state.borrow().capture.rect("burstPhoto:11").center();
    let first = state.borrow().capture.rect("burstPhoto:10");
    let before = egui::pos2(first.left() + 6.0, first.center().y);
    button(&mut h, from, true);
    h.event(Event::PointerMoved(from + vec2(12.0, 0.0)));
    h.run_steps(2);
    state.borrow_mut().actions.clear();
    state.borrow_mut().model.drag = Some(Drag { ids: vec![11], scored: true, from_group: Some(1) });
    h.event(Event::PointerMoved(before));
    h.run_steps(2);
    assert!(state.borrow().host.hints.iter().any(|hint| hint == Hint::MakePick.text()), "{:?}", state.borrow().host.hints);
    h.event(Event::PointerButton { pos: before, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(3);
    assert_eq!(
        std::mem::take(&mut state.borrow_mut().actions),
        [BurstsAction::Drop { ids: vec![11], target: Target::Burst { group: 1, slot: 0, before: true } }]
    );
    state.borrow_mut().model.drag = None;
    h.run_steps(2);

    // Speculative passes publish nothing and never call auto-scroll, photo/thumbnail slots or hints.
    let stale_title = state.borrow().capture.rect("burst:1").center();
    let stale_photo = state.borrow().capture.rect("burstPhoto:10").center();
    let stale_new = state.borrow().capture.rect("burst:new").center();
    let counts = (
        state.borrow().host.photo_calls.len(),
        state.borrow().host.thumb_calls.len(),
        state.borrow().host.auto_scroll_calls,
        state.borrow().host.hints.len(),
    );
    state.borrow_mut().actions.clear();
    for pass in [Pass::Sizing, Pass::Measure] {
        state.borrow_mut().capture.pass = pass;
        h.run_steps(2);
        assert!(state.borrow().capture.rects.is_empty() && state.borrow().capture.hits.is_empty(), "{pass:?} published targets");
        assert!(state.borrow().actions.is_empty(), "{pass:?} emitted an action");
        let now = (
            state.borrow().host.photo_calls.len(),
            state.borrow().host.thumb_calls.len(),
            state.borrow().host.auto_scroll_calls,
            state.borrow().host.hints.len(),
        );
        assert_eq!(now, counts, "{pass:?} called a host rendering hook");
        for at in [stale_title, stale_photo, stale_new] {
            click_at(&mut h, at);
        }
        assert!(state.borrow().actions.is_empty(), "{pass:?} acted on stale coordinates");
    }
    state.borrow_mut().capture.pass = Pass::Real;
    h.run_steps(2);
}
