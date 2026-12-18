//! Compatibility facade for the migrated sidebar row/list engine.
use std::sync::Arc;

use lightcraft_workspace_ui::{
    labels::Labels,
    sidebar::{dates, keywords, rows as view, sections, sources},
};

pub(crate) use lightcraft_workspace_api::sidebar::{AlbumDrag, MAX_DEPTH, REVEAL_RECT, SCROLL_TO_ROW, Said, SideEvent, SideRow, SideSpec};
#[cfg(test)]
pub(crate) use lightcraft_workspace_api::sidebar::{INDENT_STEP, MIN_INDENT_STEP, ROW_HEIGHT, step_for};
pub(crate) use lightcraft_workspace_ui::sidebar::rows::{SideOut, content_width, measuring, settle_layout, tree_inside, tree_open};
pub(crate) use lightcraft_workspace_ui::sidebar::rows::{entry, rule, submenu};
#[cfg(test)]
pub(crate) use lightcraft_workspace_ui::sidebar::rows::{indent_step, tree_inside_at, tree_open_at};
pub(crate) use lightcraft_workspace_ui::sidebar::rows::{set_tree_open, set_tree_open_with};

/// Removed, the Folders choice whose rows above were last opened opens again.
pub(super) const LIBFOLDER_REVEALED: &str = "libfolder-revealed";

/// The row labels shared by every sidebar list on the host side.
pub(crate) fn words(ctx: &egui::Context) -> Arc<Labels> {
    type Cached = (crate::i18n::Locale, Arc<Labels>);
    let language = crate::i18n::language();
    let id = egui::Id::unique("lightcraft-sidebar-words");
    if let Some((_, text)) = ctx.data(|data| data.get_temp::<Cached>(id)).filter(|(old, _)| *old == language) {
        return text;
    }
    let keys = view::KEYS.iter().chain(dates::KEYS).chain(keywords::KEYS).chain(sections::KEYS).chain(sources::KEYS).copied();
    let text = Arc::new(Labels::new(keys.map(|key| (key, crate::i18n::tr(key).to_owned()))));
    ctx.data_mut(|data| data.insert_temp(id, (language, text.clone())));
    text
}

/// What a disclosure triangle is called: "Expand Travel" / "Collapse Travel".
pub(crate) fn disclosure_name(open: bool, name: &str) -> String {
    let expand = crate::i18n::tr_format!("Expand {name}", name = "{name}");
    let collapse = crate::i18n::tr_format!("Collapse {name}", name = "{name}");
    lightcraft_workspace_api::sidebar::disclosure_name(open, name, &expand, &collapse)
}

/// A sidebar list on the framework's collection.
pub(crate) fn side_list(ui: &mut egui::Ui, spec: SideSpec<'_>, rows: Vec<SideRow>) -> SideOut {
    view::side_list(ui, spec, rows, &words(ui.ctx()))
}

/// Where a row's menu hangs; the host's point is converted for the workspace menu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum MenuAt {
    Point(egui::Pos2),
    Rect(egui::Rect),
}

impl From<MenuAt> for view::MenuAt {
    fn from(at: MenuAt) -> Self {
        match at {
            MenuAt::Point(point) => view::MenuAt::Point(point),
            MenuAt::Rect(rect) => view::MenuAt::Rect(rect),
        }
    }
}

pub(crate) fn host_menu(
    ui: &mut egui::Ui,
    slot: &str,
    name: &str,
    response: Option<&egui::Response>,
    request: Option<(String, MenuAt)>,
    body: impl FnMut(&mut egui::Ui, &str),
) {
    view::host_menu(ui, slot, name, response, request.map(|(key, at)| (key, at.into())), body);
}

#[cfg(test)]
use lightcraft_workspace_ui::sidebar::rows::library_selection;

#[cfg(test)]
#[test]
fn quiet_library_selection_text_keeps_contrast() {
    use craft::theme::contrast_ratio;

    for kind in crate::theme::ThemeKind::ALL {
        let t = crate::theme::Tokens::for_kind(kind);
        let (selected, hover, ink) = library_selection(kind, &t);
        for fill in [selected, hover] {
            assert!(contrast_ratio(ink, fill) >= 4.5, "{kind:?}: selected text against row");
        }
    }
}
