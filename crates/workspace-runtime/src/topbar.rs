//! Top bar snapshots and registered-command adaptation.

use lightcraft_engine::Session;
use lightcraft_workspace_api::{
    Filters, Search,
    topbar::{Action, AppearanceMode, FilterModel, LayoutState, SearchModel, Snapshot, Unsaved},
};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

/// Host-owned values the top bar displays besides the session snapshot.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub search: String,
    pub focus_search: bool,
    pub carrying: bool,
    pub filter_bar: bool,
    pub integrated_titlebar: bool,
    pub fullscreen: bool,
    pub workspace_controls: bool,
    pub native_menu: bool,
    pub menu_width: f32,
    pub left_panel: bool,
    pub appearance: AppearanceMode,
    pub favorite_themes: Vec<String>,
    pub selected_theme: String,
    pub import_shortcut: Option<String>,
}

pub fn search_model(session: &Session, text: &str, focus: bool, carrying: bool) -> SearchModel {
    SearchModel { library: session.library_generation(), text: text.to_owned(), focus, carrying }
}

pub fn filter_model(session: &Session, bar: bool) -> FilterModel {
    let Filters { active, count } = crate::photos::filters(session);
    FilterModel { active, count, bar }
}

pub fn snapshot(session: &Session, state: State) -> Snapshot {
    let unsaved = session.unsaved().map(|(count, error)| Unsaved { count, error: error.to_owned() });
    Snapshot {
        search: search_model(session, &state.search, state.focus_search, state.carrying),
        filters: filter_model(session, state.filter_bar),
        layout: LayoutState {
            integrated_titlebar: state.integrated_titlebar,
            fullscreen: state.fullscreen,
            workspace_controls: state.workspace_controls,
            native_menu: state.native_menu,
            unsaved: unsaved.is_some(),
            menu_width: state.menu_width,
        },
        left_panel: state.left_panel,
        appearance: state.appearance,
        favorite_themes: state.favorite_themes,
        selected_theme: state.selected_theme,
        import_shortcut: state.import_shortcut,
        unsaved,
    }
}

/// Map a typed top bar action to the existing registered command.
pub fn command(session: &Session, snapshot: &Snapshot, action: &Action) -> Result<Command, String> {
    if session.library_generation() != snapshot.search.library {
        return Err("The library changed before the top bar action".into());
    }
    Ok(match action {
        Action::Search { library, text } => search_command(session, *library, text)?,
        Action::ToggleLeftPanel => ("view.leftPanel", json!({})),
        Action::Back => ("view.back", json!({})),
        Action::ToggleFilterBar => ("view.filterBar", json!({})),
        Action::CycleAppearance => ("view.appearance", json!({})),
        Action::OpenAppearanceSettings => ("app.settings", json!({"tab": "interface"})),
        Action::SelectTheme { id } => {
            if !snapshot.favorite_themes.iter().any(|favorite| favorite == id) {
                return Err("Choose a favourite theme from the Appearance menu".into());
            }
            ("view.theme", json!({"theme": id}))
        }
        Action::Discord => ("app.discord", json!({})),
        Action::KeyboardShortcuts => ("app.shortcuts", json!({})),
        Action::Export => ("dialog.export", json!({})),
        Action::ImportPhotos => ("file.addPhotos", json!({})),
        Action::Activity => ("panel.activity", json!({})),
    })
}

/// Map a changed search string to the one registered filter command.
pub fn search_command(session: &Session, library: u64, text: &str) -> Result<Command, String> {
    let params = crate::photos::search(session, Search { library, text })?;
    Ok(("library.filter", params))
}

/// The search text changed in a live pass; a sizing or measuring pass emits no action.
pub fn search_action(snapshot: &Snapshot, text: String) -> Option<Action> {
    (snapshot.search.text != text).then_some(Action::Search { library: snapshot.search.library, text })
}

#[cfg(test)]
mod tests {
    use super::*;
    use lightcraft_engine::Session;

    fn state() -> State {
        State {
            search: "moss".into(),
            filter_bar: true,
            appearance: AppearanceMode::Dark,
            favorite_themes: vec!["paper".into()],
            selected_theme: "charcoal".into(),
            ..State::default()
        }
    }

    #[test]
    fn snapshot_carries_search_filters_and_layout_facts() {
        let s = Session::with_demo();
        let snapshot = snapshot(&s, state());
        assert_eq!(snapshot.search.library, s.library_generation());
        assert_eq!(snapshot.search.text, "moss");
        assert!(snapshot.filters.bar);
        assert!(!snapshot.layout.unsaved);
        assert_eq!(snapshot.appearance, AppearanceMode::Dark);
    }

    #[test]
    fn commands_map_to_registered_ids_and_reject_unknown_favourite_themes() {
        let s = Session::with_demo();
        let snapshot = snapshot(&s, state());
        assert_eq!(command(&s, &snapshot, &Action::ToggleLeftPanel).ok(), Some(("view.leftPanel", json!({}))));
        assert_eq!(command(&s, &snapshot, &Action::Back).ok(), Some(("view.back", json!({}))));
        assert_eq!(command(&s, &snapshot, &Action::OpenAppearanceSettings).ok(), Some(("app.settings", json!({"tab": "interface"}))));
        assert_eq!(command(&s, &snapshot, &Action::SelectTheme { id: "paper".into() }).ok(), Some(("view.theme", json!({"theme": "paper"}))));
        assert!(command(&s, &snapshot, &Action::SelectTheme { id: "silver".into() }).is_err());
        assert_eq!(
            command(&s, &snapshot, &Action::Search { library: snapshot.search.library, text: "fern".into() }).ok(),
            Some(("library.filter", json!({"text": "fern"})))
        );
        assert!(command(&s, &snapshot, &Action::Search { library: snapshot.search.library.wrapping_add(1), text: "fern".into() }).is_err());
    }

    #[test]
    fn unchanged_search_emits_no_action() {
        let s = Session::with_demo();
        let snapshot = snapshot(&s, state());
        assert!(search_action(&snapshot, "moss".into()).is_none());
        assert_eq!(search_action(&snapshot, "fern".into()), Some(Action::Search { library: snapshot.search.library, text: "fern".into() }));
    }
}
