//! Shared framework dialog shell, footer buttons, sizing and dismissal policy.

use std::cell::Cell;

use craft::ui::buttons::Button as FrameworkButton;
use craft::ui::choice::Checkbox;
use craft::ui::contract::overlay::{Outside, OverlayFit, ViewportShare};
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _};
use craft::ui::dialog::Dialog as FrameworkDialog;
use craft::ui::runtime::overlay::CloseReason;
use egui::{Align2, Context, Id, Rect, Response, Ui, pos2};

pub use lightcraft_workspace_api::dialogs::shell::*;

use crate::form::{field_escape_closes, just_opened, measuring};
use crate::registry;
use crate::theme::SCRIM_ALPHA;

fn list_shrink_id() -> Id {
    Id::unique("dialog-list-shrink")
}

fn list_applied_id() -> Id {
    Id::unique("dialog-list-applied")
}

/// The height for a list in a dialog that scrolls on its own (What's New, All Metadata, the
/// shortcuts, smart-album rules): `preferred`, less what the dialog needs to fit the window.
pub fn list_height(ui: &Ui, preferred: f32) -> f32 {
    let shrink = ui.data(|d| d.get_temp::<f32>(list_shrink_id())).unwrap_or(0.0);
    let height = lightcraft_workspace_api::dialogs::shell::list_height(preferred, shrink);
    if !measuring(ui) {
        ui.data_mut(|d| *d.get_temp_mut_or_default::<f32>(list_applied_id()) += preferred - height);
    }
    height
}

/// A dialog's options: when `fit` names the dialog, the lists in it that scroll on their own give
/// up the room it needs to fit `max_height`. Measuring runs only draw.
pub fn fit_lists(ui: &mut Ui, fit: bool, max_height: f32, body: impl FnOnce(&mut Ui)) {
    if measuring(ui) {
        body(ui);
        return;
    }
    if !fit {
        ui.data_mut(|d| d.remove_temp::<f32>(list_shrink_id()));
        body(ui);
        return;
    }
    ui.data_mut(|d| d.insert_temp(list_applied_id(), 0.0_f32));
    let top = ui.cursor().top();
    body(ui);
    let applied = ui.data(|d| d.get_temp::<f32>(list_applied_id())).unwrap_or(0.0);
    let was = ui.data(|d| d.get_temp::<f32>(list_shrink_id())).unwrap_or(0.0);
    let shrink = lightcraft_workspace_api::dialogs::shell::list_shrink(ui.min_rect().bottom() - top, applied, max_height);
    if (shrink - was).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(list_shrink_id(), shrink));
        ui.ctx().request_repaint();
    }
}

/// One form row: label at the shared left column, control beside it.
pub fn field<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    crate::dialogs::controls::field(ui, label, add)
}

/// A dialog's one text field: opening focus, selection, refusal refocus and Escape handling.
pub fn dialog_field(ui: &mut Ui, widget: &str, text: &mut String, hint: &str, options: crate::text_field::Options<'_>) -> bool {
    let real = !measuring(ui);
    let mut draft = text.clone();
    let shown = {
        let target = if real { &mut *text } else { &mut draft };
        crate::text_field::TextField::singleline(widget, target).hint(hint.to_owned()).width(f32::INFINITY).select_on_focus(true).show(ui, options)
    };
    if real {
        registry::add_hit(widget, &shown.response);
    }
    if real && ui.is_enabled() && (just_opened(ui, widget) || (!shown.editing && shown.ending.is_none() && ui.memory(|m| m.focused().is_none()))) {
        crate::text_field::focus_id(ui.ctx(), shown.response.id);
    }
    if real && shown.cancelled() {
        field_escape_closes(ui);
    }
    real && shown.ending == Some(crate::text_field::Ending::Return)
}

/// Whether a dialog's one field took an Escape in this pass.
pub fn escaped_field(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<u64>(Id::unique("lightcraft.dialog.field-escaped"))) == Some(ctx.cumulative_pass_nr())
}

/// The button shown as `name` in a dialog body, with its real response registered.
pub fn dialog_button(ui: &mut Ui, name: &str, label: &str) -> bool {
    let shown = FrameworkButton::new(label.to_owned()).id_salt(("lc-dialog-button", name)).show(ui);
    if measuring(ui) {
        return false;
    }
    registry::register_response(name, shown.response.rect, &shown.response);
    ui.is_enabled() && shown.clicked()
}

/// A framework checkbox in a dialog body; measuring runs edit nothing.
pub fn dialog_check(ui: &mut Ui, name: &str, label: &str, value: &mut bool) {
    let real = !measuring(ui);
    let mut draft = *value;
    let shown = Checkbox::new(Bind::bound(&mut draft)).id_salt(("lc-dialog-check", name)).label(label.to_owned()).show(ui);
    if !real {
        return;
    }
    registry::register_response(name, shown.response.interact_rect, &shown.response);
    if ui.is_enabled() {
        *value = draft;
    }
}

/// Draws `buttons` in a framework dialog's footer at their natural size, in order, each
/// registered under its automation name. Returns the index clicked in a real run.
pub fn footer_buttons(ui: &mut Ui, salt: impl egui::AsIdSalt, buttons: &[FooterSpec]) -> Option<usize> {
    footer_button_responses(ui, salt, buttons).0
}

/// [`footer_buttons`], with each button's response in a real run (none while measuring).
pub fn footer_button_responses(ui: &mut Ui, salt: impl egui::AsIdSalt, buttons: &[FooterSpec]) -> (Option<usize>, Vec<Response>) {
    use craft::theme::Variant;
    let real = !measuring(ui);
    let salt = Id::unique(salt);
    let mut clicked = None;
    let mut responses = Vec::new();
    for (at, button) in buttons.iter().enumerate() {
        let shown = FrameworkButton::new(button.label.clone())
            .id_salt((salt, button.name.as_str()))
            .enabled(button.enabled)
            .variant(if button.primary { Variant::PRIMARY } else { Variant::SECONDARY })
            .show(ui);
        if real {
            registry::register_response(button.name.clone(), shown.response.rect, &shown.response);
            if button.enabled && ui.is_enabled() && (shown.clicked() || registry::same_pass_click(&shown.response)) {
                clicked = Some(at);
            }
            responses.push(shown.response.clone());
        }
    }
    (clicked, responses)
}

/// The egui layer the framework shows dialog `id` on.
pub fn framework_dialog_layer(id: Id) -> egui::LayerId {
    egui::LayerId::new(egui::Order::Foreground, craft::ui::runtime::memory::sub(id, "area"))
}

/// Whether a popup is open above the open dialog.
pub fn popup_open(ctx: &Context) -> bool {
    use craft::ui::runtime::overlay;
    overlay::top(ctx).and_then(|id| overlay::entry(ctx, id)).is_some_and(|entry| !entry.rank.is_modal())
}

/// A parent `Ui` for a framework dialog, which mounts its own layer.
pub fn host_ui<R>(ctx: &Context, id: Id, add: impl FnOnce(&mut Ui) -> R) -> R {
    let mut ui = Ui::new(ctx.clone(), id, egui::UiBuilder::new().layer_id(egui::LayerId::background()).max_rect(ctx.content_rect()));
    add(&mut ui)
}

/// Block the underlying panels from the first frame and close background menus on entry only.
pub fn prepare(ui: &mut Ui, id: Id) {
    ui.disable();
    let key = id.with("prepared");
    let pass = ui.ctx().cumulative_pass_nr();
    let previous = ui.data_mut(|data| data.get_temp::<u64>(key));
    if previous.is_none_or(|previous| previous != pass && previous.checked_add(1) != Some(pass)) {
        egui::Popup::close_all(ui.ctx());
        craft::ui::runtime::overlay::close_popups(ui.ctx());
    }
    ui.data_mut(|data| data.insert_temp(key, pass));
}

/// A click on the dimmed backdrop around the dialog. Pressed and released outside the window,
/// with no popup open at press time, and only after the dialog was shown on an earlier frame.
pub fn clicked_backdrop(ctx: &Context, window: Rect, title_bar: Option<Rect>, popup_was_open: bool) -> bool {
    let press_id = Id::unique(BACKDROP_PRESS);
    let frame = ctx.cumulative_frame_nr();
    let shown = ctx.data(|d| d.get_temp::<u64>(Id::unique(BACKDROP_SHOWN))).is_some_and(|f| f + 1 >= frame);
    if !shown {
        ctx.data_mut(|d| d.remove_temp::<bool>(press_id));
        return false;
    }
    let (press, release, clicked) = ctx.input(|i| {
        let at = |down: bool| {
            i.events.iter().rev().find_map(|e| match e {
                egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, .. } if *pressed == down => Some(*pos),
                _ => None,
            })
        };
        (at(true), at(false), i.pointer.primary_clicked())
    });
    if let Some(p) = press {
        let outside = !window.contains(p) && !title_bar.is_some_and(|b| b.contains(p)) && !popup_was_open;
        ctx.data_mut(|d| d.insert_temp(press_id, outside));
    }
    let Some(release) = release else { return false };
    let pressed_outside = ctx.data_mut(|d| d.remove_temp::<bool>(press_id)).unwrap_or(false);
    clicked && pressed_outside && !window.contains(release) && !title_bar.is_some_and(|b| b.contains(release))
}

/// The shell's final confirm/close decision for a pass's framework, footer and key events.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DismissDecision {
    pub confirm: bool,
    pub close: bool,
}

pub struct DismissInput {
    pub blocked: bool,
    pub close_outside: bool,
    pub backdrop: bool,
    pub popup_was_open: bool,
    pub escaped_field: bool,
    pub escape_taken: bool,
    pub closed: Option<CloseReason>,
    pub can_confirm: bool,
    pub picked: Option<usize>,
    pub ok_at: Option<usize>,
    pub informational: bool,
    pub body_confirm: bool,
    pub body_close: bool,
}

/// Resolve backdrop, Escape, Return and footer picks without executing a command.
pub fn resolve_dismiss(input: DismissInput) -> DismissDecision {
    let mut confirm = input.body_confirm;
    let mut close = input.body_close;
    if input.blocked {
        return DismissDecision { confirm: false, close: false };
    }
    if input.close_outside && input.backdrop {
        close = true;
    }
    if input.escaped_field && !input.popup_was_open {
        close = true;
    }
    match input.closed {
        Some(CloseReason::Escape) if input.popup_was_open || input.escape_taken => {}
        Some(CloseReason::Enter) => confirm |= input.can_confirm,
        Some(_) => close = true,
        None => {}
    }
    match input.picked {
        Some(at) if Some(at) == input.ok_at && !input.informational => confirm = true,
        Some(_) => close = true,
        None => {}
    }
    DismissDecision { confirm, close }
}

/// Where a dialog starts when it owns widths of its own, or as content-sized.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShellWidth {
    Auto { initial: f32 },
    Content,
}

/// Everything the host configures for one framework dialog pass.
pub struct ShellOptions<'a> {
    pub id: Id,
    pub title: &'a str,
    pub width: ShellWidth,
    pub settings: bool,
    pub blocked: bool,
    pub footer: Vec<FooterSpec>,
    pub ok: Option<usize>,
    pub primary: bool,
    pub close_on_enter: bool,
    pub fit_lists: bool,
    pub resizable: Option<egui::Vec2>,
    pub dim: bool,
    pub title_bar: Option<Rect>,
    pub keep_outside: bool,
}

/// What the body itself requested this pass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BodyOutcome {
    pub can_confirm: Option<bool>,
    pub confirm: bool,
    pub close: bool,
}

/// What the modal shell drew and reported.
pub struct ShellOutput {
    pub response: Response,
    pub window_rect: Rect,
    pub closed: Option<CloseReason>,
    pub picked: Option<usize>,
    pub body: BodyOutcome,
    pub content_width: f32,
    pub content_height: f32,
    pub shown_layer: Option<egui::LayerId>,
    pub popup_was_open: bool,
    pub real: bool,
}

/// Show the shared framework dialog. Measurement and sizing passes register nothing, write no
/// draft or remembered layout, and never request a repaint.
pub fn show(host: &mut Ui, options: ShellOptions<'_>, mut body: impl FnMut(&mut Ui) -> BodyOutcome) -> Option<ShellOutput> {
    let ctx = host.ctx().clone();
    if craft::ui::runtime::measure::active(&ctx) {
        return None;
    }
    let real_outer = !host.is_sizing_pass();
    let screen = ctx.content_rect();
    let metrics = DialogMetrics::new(screen.width(), screen.height());
    let top = lightcraft_workspace_api::dialogs::shell::dialog_top(screen.height());
    let chrome_id = options.id.with("chrome");
    let chrome = ctx.data(|d| d.get_temp::<f32>(chrome_id)).unwrap_or(DIALOG_CHROME_GUESS).max(DIALOG_CHROME_GUESS);
    let body_max = DialogChrome { screen_height: screen.height(), settings: options.settings, measured: chrome }.body_max();
    let widest_id = options.id.with("widest");
    let widest = if options.settings { ctx.data(|d| d.get_temp::<f32>(widest_id)).unwrap_or(0.0).min(screen.width() * 0.9) } else { 0.0 };
    let room = metrics.room();
    let grown_id = options.id.with("grown");
    let grown = ctx.data(|d| d.get_temp::<f32>(grown_id)).unwrap_or(0.0).min(room);
    let auto_size = match options.width {
        ShellWidth::Auto { initial } => {
            let width = metrics.width(initial, widest);
            Some((width, width.max(grown)))
        }
        ShellWidth::Content => None,
    };
    let popup_was_open = egui::Popup::is_any_open(&ctx) || popup_open(&ctx);
    if real_outer && options.dim {
        let rect =
            options.title_bar.map_or(screen, |band| Rect::from_min_max(pos2(screen.min.x, band.max.y.clamp(screen.min.y, screen.max.y)), screen.max));
        egui::Area::new(Id::unique("dialog-dim")).order(egui::Order::Middle).fixed_pos(screen.min).interactable(false).show(&ctx, |ui| {
            ui.painter().rect_filled(rect, 0.0, egui::Color32::from_black_alpha(SCRIM_ALPHA));
        });
    }
    let default_can = options.ok.and_then(|at| options.footer.get(at)).map(|button| button.enabled);
    let can_now: Cell<Option<bool>> = Cell::new(None);
    let picked: Cell<Option<usize>> = Cell::new(None);
    let shown_layer: Cell<Option<egui::LayerId>> = Cell::new(None);
    let last_body: Cell<BodyOutcome> = Cell::new(BodyOutcome::default());
    let mut content_width = 0.0_f32;
    let mut content_height = 0.0_f32;
    let mut open = true;
    let mut dialog = FrameworkDialog::new(options.title.to_owned())
        .id(options.id)
        .opened(Bind::bound(&mut open))
        .enabled(!options.blocked)
        .closable(false)
        .initial_focus(craft::ui::runtime::focus::Initial::Keep);
    if !options.footer.is_empty() {
        let mut buttons = options.footer;
        let ok = options.ok;
        let primary = options.primary;
        let salt = options.id;
        let can_ref = &can_now;
        let picked_ref = &picked;
        dialog = dialog.footer(move |ui, _| {
            if let (Some(at), Some(can)) = (ok, can_ref.get())
                && let Some(button) = buttons.get_mut(at)
            {
                button.enabled = can;
                button.primary = primary && can;
            }
            if let Some(at) = footer_buttons(ui, salt, &buttons) {
                picked_ref.set(Some(at));
            }
        });
    }
    let (share_w, share_h) = metrics.viewport_share();
    let share = ViewportShare::new(share_w, share_h);
    dialog = dialog.backdrop(craft::ui::runtime::overlay::Backdrop::None).overlay(|overlay| overlay.fit(OverlayFit::ContentCapped(share)));
    if options.keep_outside {
        dialog = dialog.overlay(|mut overlay| {
            overlay.dismiss = overlay.dismiss.outside(Outside::Keep);
            overlay
        });
    }
    dialog = dialog.close_on_enter(options.close_on_enter);
    if let Some(size) = options.resizable {
        dialog = dialog.resizable(true).overlay(|overlay| overlay.size(size));
    }
    if options.settings {
        dialog = dialog.first_place(pos2(screen.center().x, screen.top() + top), Align2::CENTER_TOP);
    }
    let withheld: Vec<egui::Event> = if real_outer && options.blocked {
        ctx.input_mut(|input| {
            let (keys, rest) = std::mem::take(&mut input.events)
                .into_iter()
                .partition(|event| matches!(event, egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::Ime(_) | egui::Event::Paste(_)));
            input.events = rest;
            keys
        })
    } else {
        Vec::new()
    };
    let output = dialog
        .show(host, |ui, _| {
            let live = !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx());
            if live {
                shown_layer.set(Some(ui.layer_id()));
            }
            if let Some((width, max_width)) = auto_size {
                ui.set_min_width(width);
                ui.set_max_width(max_width);
            }
            ui.spacing_mut().item_spacing.y = 8.0;
            fit_lists(ui, options.fit_lists, body_max, |ui| {
                let outcome = body(ui);
                if live {
                    last_body.set(outcome);
                }
                can_now.set(Some(outcome.can_confirm.or(default_can).unwrap_or(false)));
            });
            if live {
                content_width = ui.min_rect().width();
                content_height = ui.min_rect().height();
            }
        })
        .output;
    if !withheld.is_empty() {
        ctx.input_mut(|input| input.events.extend(withheld));
    }
    if !real_outer {
        let rect = output.response.rect;
        return Some(ShellOutput {
            response: output.response,
            window_rect: rect,
            closed: output.closed,
            picked: None,
            body: BodyOutcome::default(),
            content_width: 0.0,
            content_height: 0.0,
            shown_layer: None,
            popup_was_open,
            real: false,
        });
    }
    let layer = shown_layer.get().unwrap_or_else(|| framework_dialog_layer(options.id));
    let window_rect = ctx.memory(|memory| memory.area_rect(layer.id)).unwrap_or(output.response.rect);
    let mut window = output.response.clone();
    window.layer_id = layer;
    window.rect = window_rect;
    window.interact_rect = window_rect;
    registry::register_response("dialog:window", window.rect, &window);
    if options.settings && content_width > widest + 0.5 {
        ctx.data_mut(|d| d.insert_temp(widest_id, content_width));
    }
    if let Some(measured) =
        lightcraft_workspace_api::dialogs::shell::measured_chrome(window_rect.height(), content_height, body_max, chrome, screen.height())
    {
        ctx.data_mut(|d| d.insert_temp(chrome_id, measured));
        ctx.request_repaint();
    }
    if auto_size.is_some()
        && lightcraft_workspace_api::dialogs::shell::grown_width(
            content_width,
            auto_size.map_or(room, |(_, max)| max),
            ctx.data(|d| d.get_temp::<f32>(grown_id)).is_some(),
            room,
        )
        .is_some()
    {
        ctx.data_mut(|d| d.insert_temp(grown_id, content_width.min(room)));
        ctx.request_repaint();
    }
    Some(ShellOutput {
        response: window,
        window_rect,
        closed: output.closed,
        picked: picked.get(),
        body: last_body.get(),
        content_width,
        content_height,
        shown_layer: Some(layer),
        popup_was_open,
        real: true,
    })
}
