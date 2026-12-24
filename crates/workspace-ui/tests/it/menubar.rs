//! The independent in-window menu bar: real pointer activation, stable automation ids and pure
//! measurement passes.

use egui::{Event, Modifiers, PointerButton, Pos2, Rect, vec2};
use egui_kittest::Harness;
use lightcraft_workspace_ui::menubar::{Menu, MenuBar, MenuNode, show_in_window};
use lightcraft_workspace_ui::registry;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Pass {
    #[default]
    Real,
    Sizing,
    Measure,
}

#[derive(Default)]
struct State {
    pass: Pass,
    actions: Vec<usize>,
    rects: Vec<(String, Rect)>,
}

fn bar() -> MenuBar<'static> {
    MenuBar {
        main_menu: "Main menu",
        menus: vec![Menu {
            id: "View",
            title: "View",
            items: vec![
                MenuNode::Item {
                    key: "view.detail".into(),
                    id: "view.detail",
                    label: "Detail",
                    shortcut: Some("Cmd+Shift+Z"),
                    enabled: true,
                    checked: None,
                    action: 0,
                },
                MenuNode::Separator,
                MenuNode::Submenu {
                    label: "More",
                    key: "More",
                    children: vec![MenuNode::Item {
                        key: "view.survey".into(),
                        id: "view.survey",
                        label: "Survey",
                        shortcut: None,
                        enabled: true,
                        checked: Some(false),
                        action: 1,
                    }],
                },
            ],
        }],
    }
}

fn menu_harness(pass: Pass) -> Harness<'static, State> {
    Harness::builder().with_context_setup(super::import_forms::setup).allow_missing_glyphs().with_size(vec2(760.0, 160.0)).build_ui_state(
        |ui, state: &mut State| {
            let bar = bar();
            let outcome = match state.pass {
                Pass::Real => show_in_window(ui, &bar, 700.0, false),
                Pass::Sizing => {
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect()).sizing_pass().invisible());
                    show_in_window(&mut child, &bar, 700.0, false)
                }
                Pass::Measure => {
                    let ctx = ui.ctx().clone();
                    craft::ui::runtime::measure::run(&ctx, || show_in_window(ui, &bar, 700.0, false))
                }
            };
            state.actions.extend(outcome.action);
            state.rects = registry::take_registry(ui.ctx());
        },
        State { pass, ..Default::default() },
    )
}

fn rect(state: &State, id: &str) -> Rect {
    state
        .rects
        .iter()
        .find_map(|(name, rect)| (name == id).then_some(*rect))
        .unwrap_or_else(|| panic!("missing {id}; have {:?}", state.rects.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>()))
}

fn pointer(h: &mut Harness<'_, State>, at: Pos2, pressed: bool) {
    h.event(Event::PointerMoved(at));
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

fn click(h: &mut Harness<'_, State>, id: &str) {
    let at = rect(h.state(), id).center();
    pointer(h, at, true);
    pointer(h, at, false);
}

#[test]
fn menus_run_the_selected_action_and_publish_submenu_rows() {
    let mut h = menu_harness(Pass::Real);
    h.run_steps(3);
    assert!(rect(h.state(), "menu:View").width() > 0.0);
    click(&mut h, "menu:View");
    assert!(h.state().rects.iter().any(|(name, _)| name == "menuitem:view.detail"));
    click(&mut h, "menuitem:view.detail");
    assert_eq!(h.state().actions, [0]);
    click(&mut h, "menu:View");
    click(&mut h, "menusub:More");
    assert!(h.state().rects.iter().any(|(name, _)| name == "menuitem:view.survey"));
    click(&mut h, "menuitem:view.survey");
    assert_eq!(h.state().actions, [0, 1]);
}

#[test]
fn measurement_passes_publish_no_rows_or_actions() {
    for pass in [Pass::Sizing, Pass::Measure] {
        let mut h = menu_harness(pass);
        h.run_steps(3);
        assert!(h.state().rects.is_empty(), "{pass:?}: {:?}", h.state().rects);
        assert!(h.state().actions.is_empty(), "{pass:?}: {:?}", h.state().actions);
    }
}
