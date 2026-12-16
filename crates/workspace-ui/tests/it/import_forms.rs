//! Full independent forms receive only draft data and return intents.
use egui::{FontDefinitions, FontFamily, Key, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use lightcraft_workspace_api::{
    files::{ImportAction, ImportDraft, TemplateHelp},
    printing::{TemplateIntent, Templates},
};
use lightcraft_workspace_ui::{import, labels::Labels, registry, template_browser as browser, theme};
pub(super) fn setup(ctx: &egui::Context) {
    craft::ui::fonts::UiFonts::new(&craft::ui::fonts::I18nScripts).install(ctx);
    let mut fonts = FontDefinitions::default();
    // Use the same licensed Craft-fonts face as the host for Unicode draft input.
    let root = std::env::var_os("CRAFT_FONTS_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/craft-fonts"));
    let cjk = std::fs::read(root.join("fonts/noto-sans-cjk-sc/NotoSansCJKsc-Regular.otf"))
        .expect("CRAFT_FONTS_DIR must provide the configured Craft-fonts CJK face");
    fonts.font_data.insert("craft-test-cjk".into(), std::sync::Arc::new(egui::FontData::from_owned(cjk)));
    for family in fonts.families.values_mut() {
        family.push("craft-test-cjk".into());
    }
    let family = fonts.families[&FontFamily::Proportional].clone();
    fonts.families.insert(FontFamily::Name(theme::FONT_SEMIBOLD.into()), family);
    ctx.set_fonts(fonts);
    theme::apply_kind(ctx, theme::ThemeKind::default(), 0.0);
    lightcraft_workspace_ui::install(ctx, craft::host::target::ShellInfo::default(), false).unwrap();
}
#[test]
fn import_form_preserves_the_draft_and_emits_a_single_save_after_keyboard_activation() {
    #[derive(Default)]
    struct State {
        draft: ImportDraft,
        actions: Vec<ImportAction>,
    }
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(980., 1100.)).build_ui_state(
        |ui, s: &mut State| {
            let labels = Labels::default();
            let help = TemplateHelp { tokens: vec![], directives: &[], notes: &[] };
            let info = import::Info {
                source: None,
                can_copy: true,
                pick_folder: false,
                field_edges: None,
                skip_browsed: false,
                has_deleted: false,
                albums: &[],
                presets: &[],
                metadata: &[],
                recipe: &[],
                folder_error: None,
                unknown_folder: &[],
                unknown_rename: &[],
                destination_example: None,
                backup_example: None,
                help: &help,
            };
            let _ = registry::take_registries(ui.ctx());
            let ctx = ui.ctx().clone();
            let focus = ctx.memory(|m| m.focused());
            craft::ui::runtime::measure::run(&ctx, || {
                let mut child = ui.new_child(egui::UiBuilder::new().sizing_pass().max_rect(ui.max_rect()));
                let mut draft = s.draft.clone();
                assert!(import::show(&mut child, &mut draft, &info, &labels).is_empty());
            });
            assert_eq!(focus, ctx.memory(|m| m.focused()));
            assert!(registry::take_registries(&ctx).0.is_empty());
            s.actions.extend(import::show(ui, &mut s.draft, &info, &labels));
            let (rects, _) = registry::take_registries(ui.ctx());
            assert!(rects.iter().any(|(id, _)| id == "button:importAdd"));
        },
        State {
            draft: ImportDraft {
                keywords: "山, sunset".into(),
                recipe_name: "Travel".into(),
                recipe: std::collections::BTreeMap::from([("light.exposure".into(), 0.4)]),
                ..Default::default()
            },
            ..Default::default()
        },
    );
    h.get_by_label("Adjust…").click();
    h.run_steps(2);
    h.get_by_label("Save as Preset").focus();
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().actions, vec![ImportAction::SaveRecipe]);
    assert_eq!(h.state().draft.keywords, "山, sunset");
    assert_eq!(h.state().draft.recipe.get("light.exposure"), Some(&0.4));
    h.get_by_label("Copy").click();
    h.run_steps(2);
    assert!(h.state().draft.copy && !h.state().draft.move_files);
    h.get_by_label("Move").click();
    h.run_steps(2);
    assert!(h.state().draft.copy && h.state().draft.move_files);
    h.get_by_label("Add in place").click();
    h.run_steps(2);
    assert!(!h.state().draft.copy && !h.state().draft.move_files);
    assert_eq!(h.state().actions, vec![ImportAction::SaveRecipe]);
}
#[test]
fn template_browser_retains_folder_policy_and_waits_for_a_successful_folder_result() {
    #[derive(Default)]
    struct State {
        browser: browser::State,
        actions: Vec<TemplateIntent>,
    }
    let mut h = Harness::builder().with_context_setup(setup).with_size(vec2(900., 760.)).build_ui_state(
        |ui, s: &mut State| {
            let view = Templates { library: 77, folders: vec![None, Some("Trips".into())], rows: vec![vec![], vec![]] };
            let info = browser::Info { can_import: false, can_export: false, floating: &[], field_edges: None };
            s.actions.extend(browser::show(ui, &theme::Tokens::get(ui.ctx()), &mut s.browser, &view, &info, &Labels::default()));
            let _ = registry::take_registries(ui.ctx());
        },
        State { browser: browser::State { template_name: "Print".into(), ..Default::default() }, ..Default::default() },
    );
    h.get_by_label("Save").click();
    h.run_steps(2);
    assert_eq!(h.state().actions, vec![TemplateIntent::Save { name: "Print".into(), folder: None }]);
    h.state_mut().browser.save_folder = browser::SaveFolder::User;
    h.get_by_label("Save").click();
    h.run_steps(2);
    assert_eq!(h.state().actions.last(), Some(&TemplateIntent::Save { name: "Print".into(), folder: Some(None) }));
    h.get_by_label("New Folder…").click();
    h.run_steps(2);
    h.get_by_label("Folder name").focus();
    h.run_steps(2);
    assert!(h.get_by_label("Folder name").is_focused());
    h.event(egui::Event::Text("旅行".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().actions.iter().filter(|a| matches!(a, TemplateIntent::CreateFolder(_))).count(), 1);
    assert_eq!(h.state().browser.folder_edit.as_ref().unwrap().name, "旅行");
    browser::folder_saved(&mut h.state_mut().browser, None, Some("旅行"));
    assert!(h.state().browser.folder_edit.is_none());
    assert_eq!(h.state().browser.save_folder, browser::SaveFolder::Named("旅行".into()));
}

#[test]
fn translated_messages_do_not_reinterpret_user_filenames_as_format_arguments() {
    let labels = Labels::new([("Delete “{name}”?", "删除“{name}”？".into()), ("Warning {} {} {s}", "{1} {s} {0}".into())]);
    assert_eq!(labels.format("Delete “{name}”?", &[("name", "{{Summer}} {s}".into())]), "删除“{{Summer}} {s}”？");
    assert_eq!(labels.format("Warning {} {} {s}", &[("", "{s}".into()), ("", "未知".into()), ("s", "标签".into())]), "未知 标签 {s}");
    assert_eq!(labels.format("{{date:…}} directives: {}", &[("", "%Y".into())]), "{date:…} directives: %Y");
}
