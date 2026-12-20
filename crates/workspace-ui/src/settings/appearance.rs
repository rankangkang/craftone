//! Settings ▸ Interface: Appearance mode and theme cards, then presentation, motion and loupe
//! overlay preferences.

use craft::behavior::{NavShape, Proposal};
use craft::theme::Variant;
use craft::ui::buttons::Button;
use craft::ui::choice::{Radio, RadioGroup};
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _};
use craft::ui::runtime::env::Label;
use egui::{Align, Color32, Layout, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use lightcraft_workspace_api::settings::{
    AppearanceAction, AppearanceMode, AppearanceSettings, GridBadges, InfoOverlay, InterfaceAction, InterfaceSettings, KeywordChips, TempScale,
    ThemeId,
};

use crate::labels::Labels;
use crate::registry;
use crate::theme::{ThemeKind, Tokens};

use super::PageChrome;
use super::controls::{self, check, choices, heading, hint, option_check, row};

pub const KEYS: &[&str] = &[
    "Appearance",
    "Appearance Mode",
    "Sync with System",
    "Dark Mode",
    "Light Mode",
    "Light Theme",
    "Dark Theme",
    "In Use",
    "Add to favorites",
    "Remove from favorites",
    "Charcoal",
    "Midnight",
    "Silver",
    "Paper",
    "Reduce motion",
    "Use the system setting",
    "Turns off zoom and spinner animations. Fades stay. Follows the system's Reduce Motion until you change it here.",
    "Turns off zoom and spinner animations. Fades stay.",
    "Filmstrip",
    "Show file names",
    "When off, a photo's name and format show while it is under the pointer or has the keyboard focus.",
    "Show ratings, flags and edit badges",
    "Grid",
    "Ratings & flags",
    "Stars on hover",
    "Always",
    "Never",
    "Stars on hover: flags and colour labels always show; the stars and the edited mark appear while a photo is hovered or selected.",
    "Square Grid: show file names and formats",
    "Keywords",
    "Keywords of the selection",
    "Whole names",
    "Grouped by parent",
    "Grouped: keywords inside the same keyword share a line naming it, and long lists and the suggestions are shortened.",
    "Detail View",
    "Show the Navigator while zoomed in",
    "Info overlay",
    "Off",
    "Info 1",
    "Info 2",
    "View → Loupe Overlay → View Options chooses the lines Info 1 and Info 2 show.",
    "Develop",
    "Temp slider scale",
    "Standard",
    "Logarithmic",
    "Even in mireds",
    "How the Kelvin Temp slider of raw photos spreads 2000–50000 K: standard (linear to 7000 K in the middle, then logarithmic), logarithmic throughout, or even in mireds, where every step is the same colour shift. Only the slider changes, not the photo.",
];

/// Appearance Mode and the light/dark theme cards.
pub fn show(ui: &mut Ui, t: &Tokens, labels: &Labels, chrome: PageChrome, state: &mut AppearanceSettings) -> Vec<AppearanceAction> {
    let mut actions = Vec::new();
    heading(ui, t, "Appearance", labels.text("Appearance"));
    ui.label(RichText::new(labels.text("Appearance Mode")).color(t.text_label));
    ui.horizontal_wrapped(|ui| {
        use AppearanceMode::{Auto, Dark, Light};
        let before = state.mode;
        let mut mode = before;
        let options = [(Auto, labels.text("Sync with System")), (Dark, labels.text("Dark Mode")), (Light, labels.text("Light Mode"))];
        if choices(ui, "settingsAppearance", &options, &mut mode, chrome.workspace) && mode != before {
            state.mode = mode;
            actions.push(AppearanceAction::SetMode(mode));
        }
    });
    ui.add_space(4.0);
    let light_active = !state.active_theme().is_dark();
    let available = ui.available_width();
    let mut cards = |ui: &mut Ui, width: f32| {
        ui.spacing_mut().item_spacing.x = 12.0;
        let light = [(ThemeId::Silver, ThemeKind::Silver), (ThemeId::Paper, ThemeKind::Paper)];
        let dark = [(ThemeId::Charcoal, ThemeKind::Charcoal), (ThemeId::Midnight, ThemeKind::Midnight)];
        actions.extend(theme_card(
            ui,
            t,
            labels,
            ThemeCard { title: labels.text("Light Theme"), active: light_active, options: &light, width },
            &mut state.light_theme,
            &mut state.favorites,
        ));
        actions.extend(theme_card(
            ui,
            t,
            labels,
            ThemeCard { title: labels.text("Dark Theme"), active: !light_active, options: &dark, width },
            &mut state.dark_theme,
            &mut state.favorites,
        ));
    };
    if available < 440.0 {
        ui.vertical(|ui| cards(ui, available));
    } else {
        ui.horizontal_top(|ui| cards(ui, ((available - 12.0) / 2.0).floor()));
    }
    ui.add_space(2.0);
    actions
}

struct ThemeCard<'a> {
    title: &'a str,
    active: bool,
    options: &'a [(ThemeId, ThemeKind)],
    width: f32,
}

fn theme_card(
    ui: &mut Ui,
    t: &Tokens,
    labels: &Labels,
    card: ThemeCard<'_>,
    value: &mut ThemeId,
    favorites: &mut Vec<String>,
) -> Vec<AppearanceAction> {
    let ThemeCard { title, active, options, width } = card;
    let mut actions = Vec::new();
    let dark_setting = value.is_dark();
    egui::Frame::new().fill(t.inset).stroke(Stroke::new(1.0, if active { t.accent } else { t.field_border })).corner_radius(6).inner_margin(8).show(
        ui,
        |ui| {
            ui.vertical(|ui| {
                let inner = (width - 18.0).clamp(120.0, 240.0);
                ui.set_width(inner);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(title).font(t.semibold(12.0)).color(t.text));
                    if active {
                        ui.label(RichText::new(labels.text("In Use")).size(11.0).color(t.accent));
                    }
                });
                let shown = options.iter().find(|(theme, _)| theme == value).or(options.first()).map(|(_, kind)| *kind).unwrap_or_default();
                theme_preview(ui, shown, inner);
                let real = controls::live(ui);
                if !real {
                    for _ in options {
                        ui.allocate_exact_size(vec2(inner, 24.0), Sense::hover());
                    }
                    return;
                }
                let selected = options.iter().position(|(candidate, _)| candidate == value).unwrap_or(0) as u8;
                let radio_width = (inner - 24.0 - ui.spacing().item_spacing.x).max(24.0);
                let mut rows = Vec::with_capacity(options.len());
                let mut body = |ui: &mut Ui, _: &mut craft::ui::contract::BodyCx<'_>| {
                    ui.set_min_width(radio_width);
                    ui.set_max_width(radio_width);
                    for (index, (_, kind)) in options.iter().enumerate() {
                        ui.allocate_ui_with_layout(vec2(radio_width, 24.0), Layout::left_to_right(Align::Center), |ui| {
                            let response = Radio::new(index as u8)
                                .id_salt(("settings-theme-choice", title, kind.id()))
                                .label(labels.text(kind.label()).to_owned())
                                .show(ui);
                            if controls::live(ui) {
                                registry::register_response(format!("radio:theme-{}", kind.id()), response.interact_rect, &response);
                                rows.push((*kind, response.interact_rect));
                            }
                        });
                    }
                };
                let child = ui.new_child(
                    egui::UiBuilder::new().max_rect(Rect::from_min_size(ui.cursor().min, vec2(radio_width, f32::INFINITY))).sizing_pass().invisible(),
                );
                let group = || {
                    RadioGroup::new(title.to_owned(), Bind::given(selected))
                        .id_salt(("settings-theme-family", title))
                        .nav(NavShape::Flat)
                        .enabled(ui.is_enabled())
                };
                let size = group().measure_in(&child, Proposal::Ideal, &mut body);
                let (area, _) = ui.allocate_exact_size(vec2(inner, size.y.max(24.0)), Sense::hover());
                let group_rect = Rect::from_min_size(area.min, vec2(radio_width, area.height()));
                let output = RadioGroup::new(title.to_owned(), Bind::given(selected))
                    .id_salt(("settings-theme-family", title))
                    .nav(NavShape::Flat)
                    .enabled(ui.is_enabled())
                    .show_at(ui, group_rect, &mut body);
                if let Some(index) = output.output.events.committed().copied().filter(|_| ui.is_enabled())
                    && let Some((next, _)) = options.get(index as usize)
                    && *next != *value
                {
                    *value = *next;
                    actions.push(if dark_setting { AppearanceAction::SetDarkTheme(*next) } else { AppearanceAction::SetLightTheme(*next) });
                }
                for (kind, radio_rect) in rows {
                    let row = Rect::from_min_max(pos2(area.left(), radio_rect.center().y - 12.0), pos2(area.right(), radio_rect.center().y + 12.0));
                    let hovered = ui.ctx().pointer_hover_pos().is_some_and(|point| row.contains(point));
                    let favorite = favorites.iter().any(|id| id == kind.id());
                    let rect = Rect::from_min_size(pos2(area.right() - 24.0, radio_rect.center().y - 12.0), vec2(24.0, 24.0));
                    let alias = format!("button:themeFavorite-{}", kind.id());
                    if favorite || hovered {
                        let action = labels.text(if favorite { "Remove from favorites" } else { "Add to favorites" });
                        let name = format!("{action}: {}", labels.text(kind.label()));
                        let out = Button::new(name)
                            .id_salt(("settings-theme-favorite", title, kind.id()))
                            .painted(Label::Empty)
                            .variant(Variant::GHOST)
                            .tooltip(action.to_owned())
                            .show_at(ui, rect);
                        registry::register_response(alias, out.response.interact_rect, &out.response);
                        crate::icons::paint(
                            ui.painter(),
                            rect.shrink(4.0),
                            if favorite { crate::icons::Icon::StarFilled } else { crate::icons::Icon::Star },
                            if favorite { t.accent } else { t.text_dim },
                        );
                        if out.clicked() && ui.is_enabled() {
                            if favorite {
                                favorites.retain(|id| id != kind.id());
                            } else {
                                favorites.push(kind.id().to_owned());
                            }
                            actions.push(AppearanceAction::ToggleFavorite(match kind {
                                ThemeKind::Charcoal => ThemeId::Charcoal,
                                ThemeKind::Midnight => ThemeId::Midnight,
                                ThemeKind::Silver => ThemeId::Silver,
                                ThemeKind::Paper => ThemeId::Paper,
                            }));
                        }
                    } else {
                        registry::register(ui, alias, rect);
                    }
                }
            });
        },
    );
    actions
}

fn theme_preview(ui: &mut Ui, kind: ThemeKind, width: f32) {
    let p = Tokens::for_kind(kind);
    let (rect, _) = ui.allocate_exact_size(vec2(width, (width * 0.56).round().min(130.0)), Sense::hover());
    let painter = ui.painter_at(rect);
    let bar = |y: f32, x: f32, w: f32, c: Color32| painter.rect_filled(Rect::from_min_size(pos2(x, y), vec2(w, 2.0)), 1.0, c);
    painter.rect_filled(rect, 3.0, p.canvas);
    let top = Rect::from_min_size(rect.min, vec2(rect.width(), 13.0));
    painter.rect_filled(top, 0.0, p.chrome);
    for x in [6.0, 14.0, 20.0] {
        painter.rect_filled(Rect::from_min_size(top.min + vec2(x, 4.5), vec2(4.0, 4.0)), 1.0, p.icon);
    }
    let search = Rect::from_center_size(top.center(), vec2(rect.width() * 0.34, 8.0));
    painter.rect(search, 2.0, p.field, Stroke::new(1.0, p.field_border), StrokeKind::Inside);
    bar(search.center().y - 1.0, search.center().x - 9.0, 18.0, p.text_dim);
    for i in 0..4 {
        painter.rect_filled(Rect::from_min_size(pos2(top.right() - 10.0 - i as f32 * 9.0, top.top() + 4.5), vec2(4.0, 4.0)), 2.0, p.icon);
    }
    let bottom = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 12.0), rect.max);
    painter.rect_filled(bottom, 0.0, p.chrome);
    for x in [6.0, 13.0, 20.0] {
        painter.rect_filled(Rect::from_min_size(bottom.min + vec2(x, 4.0), vec2(4.0, 4.0)), 1.0, p.icon);
    }
    let stars_x = bottom.center().x - 30.0;
    for i in 0..5 {
        painter.circle_filled(pos2(stars_x + i as f32 * 5.0, bottom.center().y), 1.4, p.star);
    }
    let copy = Rect::from_min_size(pos2(stars_x + 28.0, bottom.top() + 2.5), vec2(30.0, 7.0));
    painter.rect_filled(copy, 3.0, p.button);
    let strip = Rect::from_min_max(pos2(rect.right() - 12.0, top.bottom()), pos2(rect.right(), bottom.top()));
    painter.rect_filled(strip, 0.0, p.chrome);
    painter.line_segment([strip.left_top(), strip.left_bottom()], Stroke::new(1.0, p.divider));
    for i in 0..5 {
        let r = Rect::from_min_size(pos2(strip.left() + 3.0, strip.top() + 4.0 + i as f32 * 9.0), vec2(6.0, 6.0));
        if i == 0 {
            painter.rect_filled(r.expand(1.5), 1.5, p.tool_active);
        }
        painter.rect_stroke(r, 1.0, Stroke::new(1.0, if i == 0 { p.text } else { p.icon }), StrokeKind::Inside);
    }
    let panel = Rect::from_min_max(pos2(strip.left() - (rect.width() * 0.27).round(), top.bottom()), pos2(strip.left(), bottom.top()));
    painter.rect_filled(panel, 0.0, p.chrome);
    painter.line_segment([panel.left_top(), panel.left_bottom()], Stroke::new(1.0, p.divider));
    let hist = Rect::from_min_size(panel.min + vec2(4.0, 4.0), vec2(panel.width() - 8.0, 14.0));
    painter.rect_filled(hist, 1.0, p.inset);
    let curve = [0.2, 0.55, 0.9, 0.7, 0.5, 0.62, 0.4, 0.3, 0.18, 0.1];
    let mut pts = vec![hist.left_bottom()];
    for (i, h) in curve.iter().enumerate() {
        pts.push(pos2(hist.left() + hist.width() * i as f32 / (curve.len() - 1) as f32, hist.bottom() - hist.height() * h));
    }
    pts.push(hist.right_bottom());
    for pair in pts.windows(2) {
        if let [a, b] = pair {
            let r = Rect::from_min_max(pos2(a.x, a.y.max(b.y)), pos2(b.x, hist.bottom()));
            painter.rect_filled(r, 0.0, p.track.gamma_multiply(0.5));
        }
    }
    painter.add(egui::Shape::line(pts, Stroke::new(1.0, p.text_dim)));
    let sliders = [0.55, 0.62, 0.35, 0.7, 0.6, 0.45];
    let mut y = hist.bottom() + 7.0;
    bar(y, panel.left() + 5.0, 14.0, p.text);
    y += 6.0;
    for v in sliders {
        if y + 7.0 > panel.bottom() {
            break;
        }
        bar(y, panel.left() + 5.0, 12.0, p.text_label);
        bar(y, panel.right() - 10.0, 5.0, p.text_dim);
        let track_y = y + 5.0;
        painter.line_segment([pos2(panel.left() + 5.0, track_y), pos2(panel.right() - 5.0, track_y)], Stroke::new(1.0, p.track));
        painter.circle_filled(pos2(panel.left() + 5.0 + (panel.width() - 10.0) * v, track_y), 1.8, p.thumb);
        y += 10.0;
    }
    let film = Rect::from_min_max(pos2(rect.left(), bottom.top() - 18.0), pos2(panel.left(), bottom.top()));
    let stage = Rect::from_min_max(pos2(rect.left(), top.bottom()), pos2(panel.left(), film.top()));
    let photo = Rect::from_center_size(stage.center(), vec2(stage.width() * 0.62, stage.height() - 8.0));
    painter.rect_filled(photo, 0.0, Color32::from_rgb(0x6f, 0x8f, 0xb4));
    let horizon = photo.top() + photo.height() * 0.62;
    painter.add(egui::Shape::convex_polygon(
        vec![
            pos2(photo.left(), horizon),
            pos2(photo.left() + photo.width() * 0.3, photo.top() + photo.height() * 0.3),
            pos2(photo.left() + photo.width() * 0.55, horizon),
        ],
        Color32::from_rgb(0x4a, 0x55, 0x66),
        Stroke::NONE,
    ));
    painter.add(egui::Shape::convex_polygon(
        vec![
            pos2(photo.left() + photo.width() * 0.35, horizon),
            pos2(photo.left() + photo.width() * 0.68, photo.top() + photo.height() * 0.2),
            pos2(photo.right(), horizon),
        ],
        Color32::from_rgb(0x5a, 0x63, 0x72),
        Stroke::NONE,
    ));
    painter.rect_filled(Rect::from_min_max(pos2(photo.left(), horizon), photo.max), 0.0, Color32::from_rgb(0x3d, 0x5a, 0x3a));
    painter.line_segment([film.left_top(), film.right_top()], Stroke::new(1.0, p.divider));
    for i in 0..5 {
        let cell = Rect::from_min_size(pos2(film.left() + 4.0 + i as f32 * 17.0, film.top() + 3.0), vec2(15.0, 12.0));
        if cell.right() > film.right() - 2.0 {
            break;
        }
        let selected = i == 1;
        painter.rect_filled(cell, 0.0, if selected { p.cell_selected } else { p.cell });
        let thumb = cell.shrink(2.5);
        painter.rect_filled(thumb, 0.0, Color32::from_rgb(0x6f + 8 * i as u8, 0x80, 0x8f));
        if selected {
            painter.rect_stroke(thumb, 0.0, Stroke::new(3.0, p.ring_active), StrokeKind::Outside);
            painter.rect_stroke(thumb, 0.0, Stroke::new(1.0, p.ring_inner), StrokeKind::Outside);
        }
    }
}

/// The rest of the Interface tab: motion, filmstrip, grid, keywords, detail view and develop
/// presentation.
pub fn interface(ui: &mut Ui, t: &Tokens, labels: &Labels, chrome: PageChrome, state: &mut InterfaceSettings) -> Vec<InterfaceAction> {
    let mut actions = Vec::new();
    ui.horizontal(|ui| {
        let mut reduce = state.reduce_motion;
        let response = option_check(ui, &mut reduce, labels.text("Reduce motion"), chrome.workspace);
        if controls::live(ui) {
            registry::register(ui, "check:settings.reduceMotion".to_owned(), response.rect);
        }
        if response.changed() && controls::live(ui) && ui.is_enabled() {
            state.reduce_motion = reduce;
            state.reduce_motion_override = true;
            actions.push(InterfaceAction::SetReduceMotion(reduce));
        }
        let tip = if state.reduce_motion_system_available {
            labels.text("Turns off zoom and spinner animations. Fades stay. Follows the system's Reduce Motion until you change it here.")
        } else {
            labels.text("Turns off zoom and spinner animations. Fades stay.")
        };
        let _ = response.on_hover_text(tip);
        if state.reduce_motion_system_available
            && state.reduce_motion_override
            && crate::text_button::show(ui, "settings.reduceMotionFollow", labels.text("Use the system setting"), false).clicked()
            && controls::live(ui)
            && ui.is_enabled()
        {
            state.reduce_motion_override = false;
            actions.push(InterfaceAction::FollowSystemReduceMotion);
        }
    });

    heading(ui, t, "Filmstrip", labels.text("Filmstrip"));
    let mut film_names = state.film_names;
    if check(ui, "settings.filmNames", &mut film_names, labels.text("Show file names")) {
        state.film_names = film_names;
        actions.push(InterfaceAction::SetFilmNames(film_names));
    }
    hint(ui, t, labels.text("When off, a photo's name and format show while it is under the pointer or has the keyboard focus."));
    let mut film_badges = state.film_badges;
    if check(ui, "settings.filmBadges", &mut film_badges, labels.text("Show ratings, flags and edit badges")) {
        state.film_badges = film_badges;
        actions.push(InterfaceAction::SetFilmBadges(film_badges));
    }

    heading(ui, t, "Grid", labels.text("Grid"));
    row(ui, t, labels.text("Ratings & flags"), |ui| {
        use GridBadges::{Always, Auto, Never};
        let before = state.grid_badges;
        let mut badges = before;
        let options = [(Auto, labels.text("Stars on hover")), (Always, labels.text("Always")), (Never, labels.text("Never"))];
        if choices(ui, "settingsGridBadges", &options, &mut badges, chrome.workspace) && badges != before {
            state.grid_badges = badges;
            actions.push(InterfaceAction::SetGridBadges(badges));
        }
    });
    hint(
        ui,
        t,
        labels
            .text("Stars on hover: flags and colour labels always show; the stars and the edited mark appear while a photo is hovered or selected."),
    );
    let mut show_filenames = state.show_filenames;
    if check(ui, "settings.showFilenames", &mut show_filenames, labels.text("Square Grid: show file names and formats")) {
        state.show_filenames = show_filenames;
        actions.push(InterfaceAction::SetShowFilenames(show_filenames));
    }

    heading(ui, t, "Keywords", labels.text("Keywords"));
    row(ui, t, labels.text("Keywords of the selection"), |ui| {
        use KeywordChips::{Grouped, Paths};
        let before = state.keyword_chips;
        let mut chips = before;
        let options = [(Paths, labels.text("Whole names")), (Grouped, labels.text("Grouped by parent"))];
        if choices(ui, "settingsKeywordChips", &options, &mut chips, chrome.workspace) && chips != before {
            state.keyword_chips = chips;
            actions.push(InterfaceAction::SetKeywordChips(chips));
        }
    });
    hint(ui, t, labels.text("Grouped: keywords inside the same keyword share a line naming it, and long lists and the suggestions are shortened."));

    heading(ui, t, "Detail View", labels.text("Detail View"));
    let mut navigator = state.navigator;
    if check(ui, "settings.navigator", &mut navigator, labels.text("Show the Navigator while zoomed in")) {
        state.navigator = navigator;
        actions.push(InterfaceAction::SetNavigator(navigator));
    }
    row(ui, t, labels.text("Info overlay"), |ui| {
        use InfoOverlay::{Basic, Exposure, Off};
        let before = state.info_overlay;
        let mut overlay = before;
        let options = [(Off, labels.text("Off")), (Basic, labels.text("Info 1")), (Exposure, labels.text("Info 2"))];
        if choices(ui, "settingsInfo", &options, &mut overlay, chrome.workspace) && overlay != before {
            state.info_overlay = overlay;
            actions.push(InterfaceAction::SetInfoOverlay(overlay));
        }
    });
    hint(ui, t, labels.text("View → Loupe Overlay → View Options chooses the lines Info 1 and Info 2 show."));

    heading(ui, t, "Develop", labels.text("Develop"));
    row(ui, t, labels.text("Temp slider scale"), |ui| {
        use TempScale::{Logarithmic, Mired, Standard};
        let before = state.temp_scale;
        let mut scale = before;
        let options = [(Standard, labels.text("Standard")), (Logarithmic, labels.text("Logarithmic")), (Mired, labels.text("Even in mireds"))];
        if choices(ui, "settingsTempScale", &options, &mut scale, chrome.workspace) && scale != before {
            state.temp_scale = scale;
            actions.push(InterfaceAction::SetTempScale(scale));
        }
    });
    hint(
        ui,
        t,
        labels.text(
            "How the Kelvin Temp slider of raw photos spreads 2000–50000 K: standard (linear to 7000 K in the middle, then logarithmic), logarithmic throughout, or even in mireds, where every step is the same colour shift. Only the slider changes, not the photo.",
        ),
    );
    actions
}
