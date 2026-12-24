//! In-window menu bar drawing over host-owned translated menu models.

use egui::{Ui, vec2};

use crate::form::measuring;
use crate::registry::{register, register_response};

/// One menu row ready to draw. The host owns command ids, parameters, translation and execution;
/// `action` is an opaque index echoed back when a row runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuNode<'a> {
    Item {
        /// Stable row identity used for egui's id salt (`id|params` in the host).
        key: String,
        /// Command id used in the `menuitem:<id>` automation name.
        id: &'a str,
        label: &'a str,
        shortcut: Option<&'a str>,
        enabled: bool,
        checked: Option<bool>,
        action: usize,
    },
    Separator,
    Submenu {
        label: &'a str,
        /// Stable untranslated name used in the `menusub:<label>` automation name.
        key: &'a str,
        children: Vec<MenuNode<'a>>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Menu<'a> {
    /// Stable top-level menu name used in the `menu:<name>` automation name.
    pub id: &'a str,
    /// Caption after host translation.
    pub title: &'a str,
    pub items: Vec<MenuNode<'a>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuBar<'a> {
    pub menus: Vec<Menu<'a>>,
    pub main_menu: &'a str,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Outcome {
    pub width: f32,
    pub action: Option<usize>,
}

/// Human-readable shortcut text for menus: `Cmd+Shift+Z` → `⇧⌘Z` on macOS, `Ctrl+Shift+Z` elsewhere.
/// On macOS the modifiers come in AppKit's and Apple's HIG order, ⌃⌥⇧⌘, however the binding spells them.
pub fn shortcut_text(sc: &str, mac: bool) -> String {
    if mac {
        let (mut ctrl, mut alt, mut shift, mut cmd) = (false, false, false, false);
        let mut key = "";
        for part in sc.split('+') {
            match part {
                "Ctrl" => ctrl = true,
                "Alt" => alt = true,
                "Shift" => shift = true,
                "Cmd" => cmd = true,
                k => key = k,
            }
        }
        let mods: String = [(ctrl, '⌃'), (alt, '⌥'), (shift, '⇧'), (cmd, '⌘')].into_iter().filter_map(|(on, glyph)| on.then_some(glyph)).collect();
        let key = match key {
            "Delete" => "⌫",
            "Escape" => "⎋",
            "Left" => "←",
            "Right" => "→",
            "Up" => "↑",
            "Down" => "↓",
            k => k,
        };
        format!("{mods}{key}")
    } else {
        sc.replace("Cmd", "Ctrl")
    }
}

type Clicked = std::cell::RefCell<Option<usize>>;

/// Escape a caption for the framework's menu rows, which read `&` as a mnemonic marker.
fn literal(caption: &str) -> String {
    caption.replace('&', "&&")
}

/// Draw the in-window menu bar in its allocated `width`. Titles collapse into "…" or a single
/// "Menu" when narrow. Returns the width used and the host action index that ran, if any.
pub fn show_in_window(ui: &mut Ui, bar: &MenuBar<'_>, width: f32, mac: bool) -> Outcome {
    use craft::ui::contract::{Props as _, Show as _};
    use craft::ui::menu::{MenuBar as CraftMenuBar, MenuTitle};

    let clicked: Clicked = Default::default();
    // The bar's own keys are off: the host binds Alt+digit and holds Alt for its tools.
    let keys = false;
    let height = ui.max_rect().height().min(48.0);
    let room = egui::Rect::from_min_size(ui.cursor().min, vec2(width, height));
    let (shown, record) = craft::ui::runtime::inspect::record(ui, egui::Id::unique("lc-menubar-inspect"), |ui| {
        let titles: Vec<MenuTitle<'_>> = bar
            .menus
            .iter()
            .map(|menu| {
                let clicked = &clicked;
                MenuTitle::new(literal(menu.title), move |ui: &mut Ui| nodes_ui(ui, &menu.items, mac, clicked, 1))
            })
            .collect();
        // A measuring or sizing run must never open a menu: disabled, its titles sense nothing.
        CraftMenuBar::new(literal(bar.main_menu), titles).id_salt("in-window-menu-bar").keyboard(keys).enabled(!measuring(ui)).show_at(ui, room)
    });
    let used = shown.titles.width().max(0.0);
    ui.allocate_exact_size(vec2(used, height), egui::Sense::hover());
    if let Some(record) = record.filter(|_| !measuring(ui)) {
        let mut shown_titles = 0;
        let mut overflow = None;
        for element in &record.elements {
            if element.part.is_none() || element.component != "MenuBar" {
                continue;
            }
            let Some(name) = element.facts.as_ref().and_then(|facts| facts.name.as_deref()) else { continue };
            let hit = record.hits.iter().find(|hit| hit.owner == element.id && hit.part == element.part).map_or(element.rect, |hit| hit.rect);
            let mut response = shown.response.clone();
            response.id = element.id;
            response.rect = element.rect;
            response.interact_rect = hit;
            match bar.menus.iter().find(|menu| menu.title == name) {
                Some(menu) => {
                    shown_titles += 1;
                    register_response(format!("menu:{}", menu.id), element.rect, &response);
                }
                None => overflow = Some((element.rect, response)),
            }
        }
        if let Some((rect, response)) = overflow {
            register_response(if shown_titles == 0 { "menu:all" } else { "menu:more" }, rect, &response);
        }
    }
    Outcome { width: used, action: clicked.into_inner() }
}

fn nodes_ui(ui: &mut Ui, nodes: &[MenuNode<'_>], mac: bool, clicked: &Clicked, depth: usize) {
    use craft::ui::contract::{Props as _, Show as _};
    use craft::ui::display::Divider;
    use craft::ui::menu::{Menu as CraftMenu, MenuItem};

    for node in nodes {
        match node {
            MenuNode::Separator => {
                Divider::horizontal().show(ui);
            }
            MenuNode::Submenu { label, key, children } => {
                let head = CraftMenu::submenu_row(ui, literal(label), |ui, _| nodes_ui(ui, children, mac, clicked, depth + 1));
                if !measuring(ui) {
                    register_response(format!("menusub:{key}"), head.response.rect, &head.response);
                }
            }
            MenuNode::Item { key, id, label, shortcut, enabled, checked, action } => {
                let mut row = MenuItem::new(literal(label)).id_salt(key).enabled(*enabled);
                if let Some(on) = checked {
                    row = row.check(*on);
                }
                if let Some(sc) = shortcut {
                    row = row.shortcut(shortcut_text(sc, mac));
                }
                let out = row.show(ui);
                if measuring(ui) {
                    continue;
                }
                register_response(format!("menuitem:{id}"), out.response.rect, &out.response);
                if *enabled && out.ran {
                    *clicked.borrow_mut() = Some(*action);
                }
            }
        }
    }
    if !measuring(ui) {
        let strip = vec2(0.0, 16.0);
        register(ui, format!("menu-level:{depth}"), ui.min_rect().intersect(ui.clip_rect().expand2(strip)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_text_uses_platform_order_and_key_symbols() {
        assert_eq!(shortcut_text("Shift+Alt+Ctrl+Cmd+K", true), "⌃⌥⇧⌘K");
        assert_eq!(shortcut_text("Cmd+Delete", true), "⌘⌫");
        assert_eq!(shortcut_text("Cmd+Shift+Z", false), "Ctrl+Shift+Z");
    }
}
