//! Blocking library-error and launch-chooser dialogs plus the temporary-session banner.

use craft::behavior::Proposal;
use craft::ui::buttons::Button as FrameworkButton;
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _};
use craft::ui::dialog::Dialog;
use craft::ui::runtime::overlay::{Backdrop, CloseReason};
use egui::{Align, Id, Layout, Rect, RichText, Shape, Stroke, Ui, pos2, vec2};
use lightcraft_workspace_api::library_problem::{
    self as model, Availability, BannerSnapshot, CHOOSER_WINDOW_ID, ChooserKey, ChooserSnapshot, ERROR_WINDOW_ID, ErrorSnapshot, Intent, KeyOutcome,
    RowSnapshot, WindowSnapshot,
};

use crate::{
    form::measuring,
    registry,
    target::{self, Target},
    text::Text,
    theme::Tokens,
};

pub const KEYS: &[&str] = &[
    model::ERROR_TITLE_KEY,
    model::CHOOSER_TITLE_KEY,
    model::ERROR_MISSING_HOME_KEY,
    model::ERROR_AT_KEY,
    model::EXPLANATION,
    model::CHOOSER_PROMPT_KEY,
    model::NO_RECENT_KEY,
    model::CHECKING_KEY,
    model::SLOW_CHECK_KEY,
    model::OPEN_NOW_KEY,
    model::LAST_OPENED_KEY,
    model::LIBRARY_STAYS_KEY,
    model::TEMPORARY_SESSION_KEY,
    "Try Again",
    "Choose Another Library…",
    "Continue Without Saving",
    "Quit",
    "Remove from List",
    "Open",
    "Open Another…",
    "New Library…",
    "Open Library…",
];

fn window_id(id: &str) -> Id {
    Id::unique(id)
}

fn announce_dialog(ctx: &egui::Context, response: &egui::Response, description: &str) {
    ctx.accesskit_node_builder(response.id, |node| {
        node.set_role(egui::accesskit::Role::AlertDialog);
        node.set_modal();
        node.set_description(description.to_owned());
    });
}

/// Keyboard navigation in the launch chooser (Escape belongs to the framework dialog).
pub fn chooser_keys(ctx: &egui::Context, count: usize, selected: Option<usize>, over: Option<u64>) -> (Option<usize>, bool) {
    let focused = ctx.memory(|memory| memory.focused().is_some());
    use egui::{Key, Modifiers};
    let (up, down, enter) = ctx.input_mut(|input| {
        let up = input.consume_key(Modifiers::NONE, Key::ArrowUp);
        let down = input.consume_key(Modifiers::NONE, Key::ArrowDown);
        let enter = !focused && input.consume_key(Modifiers::NONE, Key::Enter);
        (up, down, enter)
    });
    let event = if up {
        Some(ChooserKey::Up)
    } else if down {
        Some(ChooserKey::Down)
    } else if enter {
        Some(ChooserKey::Enter)
    } else {
        None
    };
    let Some(event) = event else { return (None, false) };
    let KeyOutcome { selected: next, intent } = model::chooser_key(count, selected, over, event);
    (next, matches!(intent, Some(Intent::Open(_))))
}

/// One action button of a blocking window: registered as `button:{id}` in a live pass.
fn action_button(ui: &mut Ui, window: &str, id: &str, label: &str, enabled: bool, text: &dyn Text) -> bool {
    let enabled = enabled && ui.is_enabled();
    let mut button = FrameworkButton::new(text.label(label).to_owned()).id_salt((window, id)).size(craft::theme::ControlSize::Sm).enabled(enabled);
    let size = button.measure_in(ui, Proposal::Ideal).max(vec2(0.0, 26.0));
    let (_, rect) = ui.allocate_space(size);
    let shown = button.show_at(ui, rect);
    let real = !measuring(ui);
    if real {
        registry::register_response(format!("button:{id}"), shown.response.rect, &shown.response);
    }
    real && enabled && (shown.clicked() || registry::same_pass_click(&shown.response))
}

fn status_text<'a>(row: &'a RowSnapshot, text: &'a dyn Text) -> Option<(&'a str, bool)> {
    match &row.status {
        Availability::Missing(reason) => Some((reason.as_str(), true)),
        Availability::Checking { slow: true } => Some((text.label(model::SLOW_CHECK_KEY), false)),
        Availability::Checking { slow: false } => Some((text.label(model::CHECKING_KEY), false)),
        Availability::Available => None,
    }
}

fn status_color(status: &Availability, t: &Tokens) -> egui::Color32 {
    match status {
        Availability::Checking { .. } => t.accent,
        Availability::Available => t.pick,
        Availability::Missing(_) => t.caution,
    }
}

fn recent_row(ui: &mut Ui, t: &Tokens, i: usize, row: &RowSnapshot, selected: bool, text: &dyn Text) -> (bool, bool) {
    let ok = row.can_open();
    let (main, dim) = if ok { (t.text, t.text_dim) } else { (t.text_dim, t.text_dim) };
    let background = ui.painter().add(Shape::Noop);
    let inner = egui::Frame::NONE.inner_margin(egui::Margin::symmetric(8, 5)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.horizontal(|ui| {
            ui.add(egui::Label::new(RichText::new(&row.name).font(t.semibold(12.5)).color(main)).truncate().selectable(false));
            let when = if row.open_now {
                Some(text.label(model::OPEN_NOW_KEY).to_owned())
            } else {
                row.last_opened.as_ref().map(|day| format!("{} {day}", text.label(model::LAST_OPENED_KEY)))
            };
            if let Some(when) = when {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(when).size(11.0).color(dim)).selectable(false));
                });
            }
        });
        ui.add(egui::Label::new(RichText::new(&row.parent).size(11.0).color(dim)).truncate().selectable(false));
        if let Some((why, caution)) = status_text(row, text) {
            ui.add(egui::Label::new(RichText::new(why).size(11.0).color(if caution { t.caution } else { dim })).wrap().selectable(false));
        }
    });
    let rect = inner.response.rect;
    let live = !measuring(ui);
    let mut picked = (false, false);
    let mut hovered = false;
    if live {
        let out = target::target(ui, ("library-recent", i), rect, Target::new(row.name.clone()).selected(selected).pointer_only());
        registry::register_response(format!("libraryRecent:{i}"), rect, &out.response);
        picked = (out.clicked(), out.double_clicked());
        hovered = out.response.hovered();
    }
    let fill = if selected {
        Some(t.tool_active)
    } else if hovered {
        Some(t.hover)
    } else {
        None
    };
    if let Some(fill) = fill {
        ui.painter().set(background, Shape::rect_filled(rect, 4.0, fill));
    }
    // A compact status badge: colour and the status line together carry the state.
    let badge = Rect::from_center_size(pos2(rect.left() + 3.0, rect.top() + 11.0), vec2(6.0, 6.0));
    ui.painter().rect_filled(badge, 3.0, status_color(&row.status, t));
    ui.painter().rect_stroke(badge.expand(0.5), 3.0, Stroke::new(0.8, t.divider), egui::StrokeKind::Inside);
    picked
}

fn blocking_window(
    ui: &mut Ui,
    id: &str,
    title: &str,
    width: f32,
    stack: usize,
    mut body: impl FnMut(&mut Ui),
    mut footer: impl FnMut(&mut Ui),
) -> Option<(Option<CloseReason>, egui::Response)> {
    let ctx = ui.ctx().clone();
    let mut shown = None;
    craft::ui::runtime::overlay::stack_place(&ctx, stack, window_id(id), || {
        let output = Dialog::new(title.to_owned())
            .id(window_id(id))
            .opened(Bind::given(true))
            .closable(false)
            .backdrop(Backdrop::Scrim)
            .overlay(|mut overlay| {
                if id == CHOOSER_WINDOW_ID {
                    overlay.focus = overlay.focus.initial(craft::ui::runtime::focus::Initial::Keep);
                }
                overlay
            })
            .footer(|ui, _| footer(ui))
            .show(ui, |ui, _| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 8.0;
                let height_id = window_id(id).with("body-height");
                let real = !measuring(ui);
                let top = ui.cursor().top();
                if let Some(height) = ui.ctx().data(|data| data.get_temp::<f32>(height_id)) {
                    ui.set_min_height(height);
                }
                body(ui);
                if real {
                    let height = (ui.cursor().top() - ui.spacing().item_spacing.y - top).max(0.0);
                    if ui.ctx().data(|data| data.get_temp::<f32>(height_id)).is_none_or(|kept| (kept - height).abs() > 0.5) {
                        ui.ctx().data_mut(|data| data.insert_temp(height_id, height));
                        ui.ctx().request_repaint();
                    }
                }
            })
            .output;
        if !measuring(ui) {
            shown = Some((output.closed, output.response));
        }
    });
    shown
}

fn show_error(ui: &mut Ui, snapshot: &ErrorSnapshot, text: &dyn Text, stack: usize) -> Option<Intent> {
    let t = Tokens::get(ui.ctx());
    let mut choice = None;
    let description = if snapshot.path.is_empty() {
        format!("{} {} {}", text.label(model::ERROR_MISSING_HOME_KEY), snapshot.error, text.label(model::EXPLANATION))
    } else {
        format!("{} {}. {} {}", text.label(model::ERROR_AT_KEY), snapshot.path, snapshot.error, text.label(model::EXPLANATION))
    };
    let shown = blocking_window(
        ui,
        ERROR_WINDOW_ID,
        text.label(model::ERROR_TITLE_KEY),
        440.0,
        stack,
        |ui| {
            if snapshot.path.is_empty() {
                ui.label(RichText::new(text.label(model::ERROR_MISSING_HOME_KEY)).color(t.text));
            } else {
                ui.label(RichText::new(text.label(model::ERROR_AT_KEY)).color(t.text_label));
                ui.add(egui::Label::new(RichText::new(&snapshot.path).font(t.semibold(12.5)).color(t.text)).selectable(true));
            }
            ui.add(egui::Label::new(RichText::new(&snapshot.error).color(t.caution)).wrap().selectable(true));
            ui.label(RichText::new(text.label(model::EXPLANATION)).color(t.text_dim));
        },
        |ui| {
            let can_retry = snapshot.can_retry && !snapshot.path.is_empty();
            for (id, label, enabled, action) in [
                ("libraryRetry", "Try Again", can_retry, Intent::Retry),
                ("libraryChoose", "Choose Another Library…", snapshot.can_pick, Intent::Choose),
                ("libraryTemporary", "Continue Without Saving", true, Intent::Temporary),
                ("libraryQuit", "Quit", true, Intent::Quit),
            ] {
                if action_button(ui, ERROR_WINDOW_ID, id, label, enabled, text) {
                    choice = Some(action);
                }
            }
        },
    );
    if let Some((_, response)) = &shown {
        announce_dialog(ui.ctx(), response, &description);
    }
    choice
}

fn show_chooser(ui: &mut Ui, snapshot: &ChooserSnapshot, text: &dyn Text, stack: usize) -> Option<Intent> {
    let t = Tokens::get(ui.ctx());
    let mut choice = None;
    let mut clicked_row = None;
    let mut remove = false;
    let description = format!("{} {}", text.label(model::CHOOSER_PROMPT_KEY), snapshot.error);
    let shown = blocking_window(
        ui,
        CHOOSER_WINDOW_ID,
        text.label(model::CHOOSER_TITLE_KEY),
        500.0,
        stack,
        |ui| {
            ui.label(RichText::new(text.label(model::CHOOSER_PROMPT_KEY)).color(t.text_label));
            if snapshot.rows.is_empty() {
                let response = ui.label(RichText::new(text.label(model::NO_RECENT_KEY)).color(t.text_dim));
                if !measuring(ui) {
                    registry::register(ui, "indicator:noRecentLibraries", response.rect);
                }
            }
            egui::ScrollArea::vertical().max_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for row in &snapshot.rows {
                    let (clicked, double) = recent_row(ui, &t, row.index, row, snapshot.selected == Some(row.index), text);
                    if double {
                        clicked_row = Some((row.index, true));
                    } else if clicked {
                        clicked_row = Some((row.index, false));
                    }
                }
            });
            if !snapshot.error.is_empty() {
                ui.add(egui::Label::new(RichText::new(&snapshot.error).color(t.caution)).wrap().selectable(true));
            }
            ui.horizontal(|ui| {
                remove |= action_button(ui, CHOOSER_WINDOW_ID, "libraryForget", "Remove from List", snapshot.selected.is_some(), text);
                ui.label(RichText::new(text.label(model::LIBRARY_STAYS_KEY)).size(11.0).color(t.text_dim));
            });
        },
        |ui| {
            if action_button(ui, CHOOSER_WINDOW_ID, "libraryOpen", "Open", snapshot.selected_can_open(), text) {
                choice = snapshot.selected.map(Intent::Open);
            }
            if action_button(ui, CHOOSER_WINDOW_ID, "libraryOpenAnother", "Open Another…", snapshot.can_pick, text) {
                choice = Some(Intent::Choose);
            }
            if action_button(ui, CHOOSER_WINDOW_ID, "libraryNew", "New Library…", snapshot.can_pick, text) {
                choice = Some(Intent::New);
            }
            if action_button(ui, CHOOSER_WINDOW_ID, "libraryQuit", "Quit", true, text) {
                choice = Some(Intent::Quit);
            }
        },
    );
    if let Some((closed, response)) = &shown {
        announce_dialog(ui.ctx(), response, &description);
        if choice.is_none() && *closed == Some(CloseReason::Escape) {
            choice = Some(if snapshot.over.is_some() { Intent::Keep } else { Intent::Quit });
        }
    }
    if remove && let Some(index) = snapshot.selected {
        return Some(Intent::Forget(index));
    }
    if let Some((index, true)) = clicked_row {
        return Some(Intent::Open(index));
    }
    if choice.is_none()
        && let Some((index, false)) = clicked_row
    {
        choice = Some(Intent::Select(index));
    }
    choice
}

/// Draw the blocking library window and return its chosen intent.
pub fn show(ui: &mut Ui, snapshot: &WindowSnapshot, text: &dyn Text, stack: usize) -> Option<Intent> {
    if measuring(ui) {
        return None;
    }
    match snapshot {
        WindowSnapshot::Error(error) => show_error(ui, error, text, stack),
        WindowSnapshot::Chooser(chooser) => show_chooser(ui, chooser, text, stack),
    }
}

/// Banner under the top bar while the session is temporary.
pub fn banner(ui: &mut Ui, snapshot: &BannerSnapshot, text: &dyn Text) -> Option<Intent> {
    if !snapshot.visible {
        return None;
    }
    let t = Tokens::get(ui.ctx());
    let real = !measuring(ui);
    let mut reopen = false;
    egui::Panel::top("library-problem-banner")
        .exact_size(30.0)
        .frame(egui::Frame::NONE.fill(t.caution).inner_margin(egui::Margin::symmetric(12, 0)))
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                let response = ui.label(RichText::new(text.label(model::TEMPORARY_SESSION_KEY)).font(t.semibold(12.5)).color(t.canvas));
                if real {
                    registry::register(ui, "indicator:temporarySession", response.rect);
                }
                let button = FrameworkButton::new(text.label("Open Library…").to_owned())
                    .id_salt("libraryReopen")
                    .size(craft::theme::ControlSize::Sm)
                    .show(ui);
                if real {
                    registry::register_response("button:libraryReopen", button.response.rect, &button.response);
                    reopen = ui.is_enabled() && (button.clicked() || registry::same_pass_click(&button.response));
                }
            });
        });
    if real && reopen { Some(Intent::Reopen) } else { None }
}
