//! Modal dialogs: the desktop host's adapters for the shared dialog shell and small workspace
//! views, plus the app-level dialogs whose session, service and link work stays in the host.

pub use lightcraft_workspace_api::dialogs::common::{ABOUT_TABS, WHATS_NEW};
use lightcraft_workspace_api::dialogs::common::{
    CaptureTimeDraft, CreatePresetDraft, DeleteEffectsSnapshot, DeleteKeywordSnapshot, DeletePresetGroupSnapshot, EmptyRecentlyDeletedSnapshot,
    KeywordTagDraft, LabelNamesDraft, LightroomImportMode, LightroomResultSnapshot, MoveKeywordSnapshot, MovePhotosDraft, NewAlbumDraft,
    RemoveFolderSnapshot, SelectionSettingsDraft, WelcomeOpeningKind, WhatsNewBlock, welcome_opening_kind, welcome_page_command, whats_new_blocks,
};
pub(crate) use lightcraft_workspace_api::dialogs::common::{
    WELCOME_NEXT, WELCOME_PAGES, WELCOME_START, WELCOME_TITLE, welcome_pages, whats_new_glyphs,
};
use lightcraft_workspace_api::edit::{Destination, Settings as EditSettings, Transfer};
use lightcraft_workspace_runtime::edit as edit_adapter;
use lightcraft_workspace_ui::dialogs::shell::{BodyOutcome, DismissInput, ShellOptions, ShellWidth};
use lightcraft_workspace_ui::dialogs::small::{self as small_dialogs, EmptyDeletedIntent, LocalPreview};
use lightcraft_workspace_ui::dialogs::welcome::Labels as WelcomeLabels;
use lightcraft_workspace_ui::form::measuring;
use serde_json::json;

use crate::LightcraftApp;
use crate::state::Dialog;
use crate::theme::Tokens;

mod confirm;
mod cull;
pub(crate) mod export;
mod frame;
mod keyword_set;
mod rename;
mod sam_model;
mod save_effect;
mod text;

pub(crate) use confirm::album_entries;
pub use confirm::confirm_dialog;
pub use cull::{MAX_BURST_GAP, clamp_cull_burst, cull_params, fmt_gap, parse_gap};
pub(crate) use export::preset_lzw_note;
pub(crate) use frame::field_escape_closes;
pub use frame::{ConfirmStyle, confirm_style, list_height, prompt};
use frame::{DIALOG_CHROME_GUESS, DIALOG_MIN_BODY, clicked_backdrop, dialog_field, escaped_field, only_shows, return_confirms};
pub(crate) use lightcraft_workspace_api::dialogs::shell::{BACKDROP_PRESS, BACKDROP_SHOWN, FooterSpec};
pub(crate) use lightcraft_workspace_ui::dialogs::shell::{footer_buttons, framework_dialog_layer, host_ui, popup_open};
// The host namespace keeps the legacy footer helper reachable even when dialogs use the shell directly.
const _: fn(&mut egui::Ui, &'static str, &[FooterSpec]) -> Option<usize> = |ui, salt, buttons| footer_buttons(ui, salt, buttons);
use rename::{person_rename_plan, rename_body, rename_keyword_body, rename_person_body};
pub(crate) use sam_model::show_model_folder;
use sam_model::{sam_by_hand, sam_model_body};
use slideshow_export::slideshow_export_body;
use text::HostText;

pub mod credits;
pub mod faces;
pub mod import;
pub mod keymap;
pub mod lightroom_destination;
pub mod merge;
pub mod print_view;
pub mod rules_editor;
pub mod settings;
pub mod slideshow_export;
pub mod updates_ui;

/// The first-run tour's pages for this build's host: the web build (wasm32) hides the
/// desktop-only page.
fn welcome_pages_host() -> &'static [(&'static str, &'static str, &'static str)] {
    if cfg!(target_arch = "wasm32") { welcome_pages(true) } else { &WELCOME_PAGES }
}

/// The opening line a tour page paints under its text: the pages that name a shortcut carry the
/// command's live binding (`keys`), the Share page names Export alone on the web host, and the
/// rest paint the page's own sentence.
pub(crate) fn welcome_opening(page: usize, opening: &str, keys: Option<&str>, web_host: bool) -> String {
    match welcome_opening_kind(page, keys.is_some(), web_host) {
        WelcomeOpeningKind::WebExport => crate::i18n::tr("File › Export…").to_string(),
        WelcomeOpeningKind::ImportShortcut => {
            crate::i18n::tr_format!("Bring photos in with File › Import Photos… ({keys}).", keys = keys.unwrap_or_default())
        }
        WelcomeOpeningKind::DetailShortcut => crate::i18n::tr_format!("View › Detail View ({keys}).", keys = keys.unwrap_or_default()),
        WelcomeOpeningKind::PrintShortcut => {
            crate::i18n::tr_format!("File › Export… · File › Print… ({keys}).", keys = keys.unwrap_or_default())
        }
        WelcomeOpeningKind::Literal => crate::i18n::tr(opening).to_string(),
    }
}

/// The first-run tour: one page at a time, Back / Skip / Next under it. `close` is set when the
/// tour is finished (Next on the last page) or skipped.
fn welcome_body(app: &LightcraftApp, ui: &mut egui::Ui, page: &mut usize, close: &mut bool) {
    let pages = welcome_pages_host();
    let last = pages.len().saturating_sub(1);
    let current = (*page).min(last);
    let (_, _, opening) = pages[current];
    let workspace_page = current == 2 && app.ui.workflow.is_some();
    // The pages that name a shortcut show the command's live binding, painted the way the menus
    // paint theirs (`menubar::shortcut_text`: `⌘⇧I` on macOS, `Ctrl+Shift+I` elsewhere) — never
    // a hard-coded key. A command whose binding was removed shows the menu path alone.
    let mac = ui.ctx().os() == egui::os::OperatingSystem::Mac;
    let command = if workspace_page { Some("workspace.develop") } else { welcome_page_command(current) };
    let keys =
        command.and_then(|id| crate::shortcuts::shortcut_of(&app.ui.settings.keymap, id)).map(|sc| crate::menus::menubar::shortcut_text(sc, mac));
    let opening = if workspace_page {
        let path = crate::i18n::tr("Window › Workspace › Develop");
        keys.map_or_else(|| path.to_owned(), |keys| format!("{path} ({keys})"))
    } else {
        welcome_opening(current, opening, keys.as_deref(), cfg!(target_arch = "wasm32"))
    };
    if lightcraft_workspace_ui::dialogs::welcome::body(
        ui,
        pages,
        page,
        &opening,
        workspace_page,
        &HostText,
        WelcomeLabels { next: WELCOME_NEXT, start: WELCOME_START },
    ) {
        *close = true;
    }
}

/// The framework dialog of each kind of dialog: its id names its layer, its placement and its footer, so the
/// keyboard's place doesn't carry from a dialog to the one it opens. Each Keyword caller keeps its own, as before.
fn dialog_id(dialog: &Dialog) -> egui::Id {
    let keyword_caller = match dialog {
        Dialog::KeywordTag { editing, parent, .. } => Some((editing.clone(), parent.clone())),
        _ => None,
    };
    egui::Id::unique(("lightcraft.dialog", std::mem::discriminant(dialog), keyword_caller))
}

/// Block the underlying panels from the first frame, before the dialog's modal layer is recorded. Close background
/// menus on entry only; popups subsequently opened inside the dialog stay usable.
pub(crate) fn prepare(app: &LightcraftApp, ui: &mut egui::Ui) {
    let Some(dialog) = &app.ui.dialog else { return };
    lightcraft_workspace_ui::dialogs::shell::prepare(ui, dialog_id(dialog));
}

/// The width a dialog first takes (its content may be wider).
fn dialog_width(dlg: &Dialog) -> f32 {
    match dlg {
        Dialog::Import { .. } => crate::import::DIALOG_SIZE[0],
        Dialog::SmartRules { .. } => lightcraft_workspace_api::dialogs::shell::DIALOG_SMART_RULES_WIDTH,
        Dialog::AllMetadata { .. } => lightcraft_workspace_api::dialogs::shell::DIALOG_ALL_METADATA_WIDTH,
        Dialog::Print => lightcraft_workspace_api::dialogs::shell::DIALOG_PRINT_WIDTH,
        Dialog::FaceModel { .. } => lightcraft_workspace_api::dialogs::shell::DIALOG_FACE_MODEL_WIDTH,
        Dialog::LightroomCatalog { .. } => lightcraft_workspace_api::dialogs::shell::DIALOG_LIGHTROOM_CATALOG_WIDTH,
        Dialog::LightroomDestination { .. } => lightcraft_workspace_api::dialogs::shell::DIALOG_LIGHTROOM_DESTINATION_WIDTH,
        Dialog::Welcome { .. } => lightcraft_workspace_api::dialogs::shell::DIALOG_WELCOME_WIDTH,
        // release notes are running text: at the 380 default every note wraps into a tall, thin column (#4382)
        Dialog::WhatsNew => lightcraft_workspace_api::dialogs::shell::DIALOG_WHATS_NEW_WIDTH,
        Dialog::LensDatabase { .. } => lightcraft_workspace_api::dialogs::shell::DIALOG_LENS_DATABASE_WIDTH,
        Dialog::ManageEffects { .. } => lightcraft_workspace_api::dialogs::shell::DIALOG_MANAGE_EFFECTS_WIDTH,
        // Keep Export wide for the sliders, watermark preview and folder path even with compact dropdowns.
        Dialog::Export { .. } => lightcraft_workspace_api::dialogs::shell::DIALOG_EXPORT_WIDTH,
        _ => lightcraft_workspace_api::dialogs::shell::DIALOG_DEFAULT_WIDTH,
    }
}

/// Draw the open dialog. `blocked` is true when a quit prompt or settings notice was on screen at
/// the start of this frame: the dialog is still drawn (its state is preserved), but it takes no input
/// and none of its closes act. The caller freezes `blocked` for the whole frame so the click or key
/// that dismisses the prompt cannot also reach the dialog drawn after it. The blocking
/// library-problem/launch-list window gets the same treatment while it is actually on screen over
/// this dialog.
pub fn show(app: &mut LightcraftApp, ctx: &egui::Context, blocked: bool) {
    // When the pointer was last released: a dialog that a click opened waits out a double click before its title-bar
    // handle (`title_bar_handle`) takes presses.
    if ctx.input(|i| i.pointer.any_released()) {
        let now = ctx.input(|i| i.time);
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("lightcraft.dialog.last-release"), now));
    }
    let Some(dlg) = &app.ui.dialog else {
        // the next dialog shown is a new one, whichever it is
        ctx.data_mut(|d| d.remove::<egui::Id>(egui::Id::unique("lightcraft.dialog.shown-id")));
        return;
    };
    if save_effect::active(app, ctx) {
        return save_effect::show(app, ctx, blocked);
    }
    // Only show_root has the enabled root Ui required by the SDK About dialog.
    if matches!(dlg, Dialog::About) {
        return;
    }
    if matches!(dlg, Dialog::KeywordSet { .. }) {
        let raw_blocked = blocked || crate::panels::library_problem::blocks_dialog_input(app);
        keyword_set::show(app, ctx, raw_blocked);
        return;
    }
    // The framework dialog mounts its own modal layer; this area only gives it a parent `Ui` (the root `Ui` is
    // disabled under a dialog by `prepare`).
    host_ui(ctx, egui::Id::unique("lightcraft.dialog.host"), |ui| {
        craft::ui::runtime::overlay::stack_place(ctx, STACK_DIALOG, egui::Id::unique("lightcraft.dialog"), || shell(app, ui, blocked));
    });
}

/// The places on the window's dialog stack, bottom first: the framework stacks the modal layers shown at them in this
/// order, whichever appeared or was pressed last. The app's dialog, then the blocking library window, then a quit
/// prompt or settings notice.
pub(crate) const STACK_DIALOG: usize = 0;
pub(crate) const STACK_LIBRARY: usize = 1;
pub(crate) const STACK_PROMPT: usize = 2;

/// Test support: one pass of a dialog harness drawn as `draw_window` draws it while the quit prompt may cover the
/// dialog. A new prompt's creation pass shows only the prompt and is run again (`shield_pass`); later passes draw the
/// dialog under the prompt's barrier (`show` gets whether the prompt blocks it) and the prompt above it. The caller
/// runs `notices::filter_raw_input` on the frame's raw input first, as `raw_input_hook` does.
#[cfg(test)]
pub(crate) fn show_under_prompt(app: &mut LightcraftApp, ctx: &egui::Context, show: impl FnOnce(&mut LightcraftApp, bool)) {
    use crate::panels::notices;
    notices::begin_draw(app);
    if ctx.current_pass_index() == 0 {
        notices::prepare_ui_pass(app, ctx);
    }
    if notices::shield_pass(app, ctx) {
        notices::show(app, ctx);
        ctx.request_discard("notice: shield the prompt's creation frame");
        return;
    }
    let blocks = notices::blocks_input(app);
    show(app, blocks);
    if blocks {
        notices::restore_prompt_pointer(app, ctx);
    }
    notices::show(app, ctx);
    if blocks {
        notices::hide_background_pointer(ctx);
        notices::restore_prompt_pointer(app, ctx);
    }
}

/// A framework checkbox in a dialog body, registered as `name`; a measuring run edits nothing.
fn dialog_check(ui: &mut egui::Ui, name: &str, label: &str, value: &mut bool) {
    lightcraft_workspace_ui::dialogs::shell::dialog_check(ui, name, crate::i18n::tr(label), value);
}

/// The footer of the generic dialog: Cancel and the confirm, the confirm on the right with Cancel to its left (macOS
/// and GNOME's order), filled with the accent when it is the dialog's primary action.
struct Footer {
    buttons: Vec<FooterSpec>,
    ok: Option<usize>,
    informational: bool,
    primary: bool,
}

impl Footer {
    /// Cancel (none in a dialog that only shows something) and the confirm (none when it has no label).
    fn of(app: &LightcraftApp, dlg: &Dialog) -> Footer {
        let informational = is_informational(dlg);
        let sam = SamState::of(app);
        let primary = !informational && confirm_style(dlg) == ConfirmStyle::Primary;
        let mut footer = Footer { buttons: Vec::new(), ok: None, informational, primary };
        if !informational {
            let label = crate::i18n::tr(cancel_label(dlg, &sam)).to_string();
            footer.buttons.push(FooterSpec { label, name: "button:dialogCancel".into(), enabled: true, primary: false });
        }
        let ok = ok_label(app, dlg, informational, &sam);
        if !ok.is_empty() {
            let enabled = can_confirm(app, dlg, informational);
            footer.ok = Some(footer.buttons.len());
            footer.buttons.push(FooterSpec {
                label: crate::i18n::tr(&ok).to_string(),
                name: "button:dialogOk".into(),
                enabled,
                primary: primary && enabled,
            });
        }
        footer
    }
}

fn shell(app: &mut LightcraftApp, host: &mut egui::Ui, blocked: bool) {
    let ctx = host.ctx().clone();
    // A caller's measuring run of the whole dialog shows nothing the user can reach, and the dialog's id may open only
    // one stage a pass: the real run of the same pass shows it.
    // A press made in such a run is not the dialog's: until it is released, the dialog takes no input, so the release
    // of that press cannot click what lies under it.
    let speculative_id = egui::Id::unique("lightcraft.dialog.speculative-press");
    if craft::ui::runtime::measure::active(&ctx) {
        if ctx.input(|i| i.pointer.any_pressed()) {
            ctx.data_mut(|d| d.insert_temp(speculative_id, true));
        }
        return;
    }
    let speculative = ctx.data(|d| d.get_temp::<bool>(speculative_id)).unwrap_or(false);
    let released = ctx.input(|i| i.pointer.any_released());
    let held = speculative && (released || ctx.input(|i| i.pointer.any_down()));
    if speculative && (released || !held) {
        ctx.data_mut(|d| d.remove_temp::<bool>(speculative_id));
    }
    let Some(mut dlg) = app.ui.dialog.clone() else { return };
    let at_start = dlg.clone();
    let mut raw_blocked = blocked || held || crate::panels::library_problem::blocks_dialog_input(app);
    let t = Tokens::get(&ctx);
    let screen = ctx.content_rect();
    let title_bar = title_bar_band(app);
    let raw_title = dialog_title(app, &dlg);
    let title = crate::i18n::tr(&raw_title).to_owned();
    // The import review can be resized (its photo grid takes the room).
    let import = matches!(dlg, Dialog::Import { .. });

    // The Print dialog sizes itself to the window and scrolls its settings column on its own.
    let print = matches!(dlg, Dialog::Print);
    // Settings keeps its top edge, and the widest it has been, while tabs of different sizes are shown.
    let settings = matches!(dlg, Dialog::Settings { .. });
    let id = dialog_id(&dlg);
    // The dialog's title bar, padding and footer as measured last time it was shown (never less than the guess).
    let chrome_id = id.with("chrome");
    let chrome = ctx.data(|d| d.get_temp::<f32>(chrome_id)).unwrap_or(DIALOG_CHROME_GUESS).max(DIALOG_CHROME_GUESS);
    let body_max = lightcraft_workspace_api::dialogs::shell::dialog_body_max(screen.height(), settings, chrome);
    // A press held from before this dialog was shown (on the dialog it replaced, or on the window under it) is not
    // this dialog's either: its release must not land on what this dialog put under the pointer.
    let shown_id = egui::Id::unique("lightcraft.dialog.shown-id");
    let replaced = ctx.data(|d| d.get_temp::<egui::Id>(shown_id)) != Some(id);
    ctx.data_mut(|d| d.insert_temp(shown_id, id));
    let now = ctx.input(|i| i.time);
    let delay = ctx.options(|o| o.input_options.max_double_click_delay);
    if replaced {
        // opened by a click (released just now): the first half of a possible double click
        let clicked = ctx.data(|d| d.get_temp::<f64>(egui::Id::unique("lightcraft.dialog.last-release"))).is_some_and(|at| now - at <= delay);
        ctx.data_mut(|d| d.insert_temp(shown_id.with("at"), if clicked { now } else { f64::NEG_INFINITY }));
    }
    // A click that opened the dialog may be the first of a double click: the bar's handle waits out that double click,
    // so its second half is not taken as a double click on the bar (which zooms the window).
    let settled = now - ctx.data(|d| d.get_temp::<f64>(shown_id.with("at"))).unwrap_or(f64::NEG_INFINITY) > delay;
    if replaced && ctx.input(|i| i.pointer.any_down() && !i.pointer.any_pressed()) {
        ctx.data_mut(|d| d.insert_temp(speculative_id, true));
        raw_blocked = true;
    }
    let footer = Footer::of(app, &dlg);
    let (informational, ok_at, primary) = (footer.informational, footer.ok, footer.primary);
    let options = ShellOptions {
        id,
        title: &title,
        width: if import { ShellWidth::Content } else { ShellWidth::Auto { initial: dialog_width(&dlg) } },
        settings,
        blocked: raw_blocked,
        footer: footer.buttons,
        ok: ok_at,
        primary,
        close_on_enter: return_confirms(&dlg),
        fit_lists: !import && !print,
        resizable: import.then_some(egui::vec2(crate::import::DIALOG_SIZE[0], crate::import::DIALOG_SIZE[1])),
        dim: true,
        title_bar,
        keep_outside: false,
    };
    let mut confirm = false;
    let mut close = false;
    let output = lightcraft_workspace_ui::dialogs::shell::show(host, options, |ui| {
        if import {
            // The review is as large as its window (it can be resized): its body takes the width the dialog gives
            // it, less the scroll bar's gutter while it scrolls; a width of its own would run under the clip.
            // It sizes its photo grid to the room the window's body has, not to the endless height of a scrolling
            // body; the body itself still scrolls what goes on below (an opened recipe).
            let window_h = ctx.data(|d| d.get_temp::<f32>(id.with("window-height"))).unwrap_or(crate::import::DIALOG_SIZE[1]);
            let room = (window_h - chrome).min(body_max).max(DIALOG_MIN_BODY);
            crate::import::note_body_room(ui, room);
        }
        dialog_content(app, ui, &t, body_max, &mut confirm, &mut close, &mut dlg);
        if import {
            crate::import::note_dialog_bottom(ui);
        }
        BodyOutcome { can_confirm: Some(can_confirm(app, &dlg, informational)), confirm, close }
    });
    let Some(output) = output else { return };
    if !output.real {
        return;
    }
    if import && ctx.data(|d| d.get_temp::<f32>(id.with("window-height"))).is_none_or(|h| (h - output.window_rect.height()).abs() > 0.5) {
        ctx.data_mut(|d| d.insert_temp(id.with("window-height"), output.window_rect.height()));
        ctx.request_repaint();
    }
    if !output.popup_was_open
        && settled
        && let Some(band) = title_bar
    {
        title_bar_handle(&ctx, band, output.window_rect);
    }
    settle_dialog(
        app,
        &ctx,
        dlg,
        Closing {
            at_start: &at_start,
            informational,
            ok_at,
            confirm,
            close,
            raw_blocked,
            blocked,
            window: output.window_rect,
            title_bar,
            popup_was_open: output.popup_was_open,
            closed: output.closed,
            picked: output.picked,
        },
    );
}

/// What a pass made of the open dialog: what its body asked for, the window it drew, and what the
/// framework and the footer reported.
struct Closing<'a> {
    at_start: &'a Dialog,
    informational: bool,
    ok_at: Option<usize>,
    confirm: bool,
    close: bool,
    raw_blocked: bool,
    blocked: bool,
    window: egui::Rect,
    title_bar: Option<egui::Rect>,
    popup_was_open: bool,
    closed: Option<craft::ui::runtime::overlay::CloseReason>,
    picked: Option<usize>,
}

/// Applies a pass's input to the open dialog — a backdrop click, Esc, Return or the footer — and
/// leaves `app.ui.dialog` as it ends: closed, or the draft the body wrote. A dialog opened from
/// inside this one keeps its place.
fn settle_dialog(app: &mut LightcraftApp, ctx: &egui::Context, mut dlg: Dialog, closing: Closing<'_>) {
    let Closing { at_start, informational, ok_at, confirm, close, raw_blocked, blocked, window, title_bar, popup_was_open, closed, picked } = closing;
    let import = matches!(dlg, Dialog::Import { .. });
    // The startup dialog is recorded once it was presented, not when the logic tick picked it: a host that runs
    // `logic` and quits before a visible frame does not burn the tour, and a crash while it is up still does not
    // reopen it on every launch. A frame whose input a notice owns is not a presentation: the dialog is drawn but
    // cannot be used, so the recording waits for a pass where the dialog actually takes input.
    if !raw_blocked && matches!(at_start, Dialog::Welcome { .. } | Dialog::WhatsNew) {
        app.ui.record_startup_dialog_seen();
    }
    if raw_blocked {
        // A press made under the prompt or library window must not be remembered as a backdrop press for a release
        // that arrives after that covering window goes away.
        ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::unique(BACKDROP_PRESS)));
    }
    // (the import review keeps its hand-picked photos however the click lands; the title bar is not the backdrop)
    let outside = !raw_blocked && app.ui.settings.close_dialogs_outside && !import && clicked_backdrop(ctx, window, title_bar, popup_was_open);
    let decision = lightcraft_workspace_ui::dialogs::shell::resolve_dismiss(DismissInput {
        blocked: raw_blocked,
        close_outside: app.ui.settings.close_dialogs_outside && !import,
        backdrop: outside,
        popup_was_open,
        escaped_field: escaped_field(ctx),
        escape_taken: crate::widgets::escape_taken(ctx),
        closed,
        can_confirm: can_confirm(app, &dlg, informational),
        picked,
        ok_at,
        informational,
        body_confirm: confirm,
        body_close: close,
    });
    let mut close = decision.close;
    if !raw_blocked && decision.confirm {
        close |= confirmed(app, ctx, &mut dlg);
    }
    // a dialog opened from inside this one (a button in Settings that shows a licence) takes its place
    if app.ui.dialog.as_ref().is_some_and(|now| *now != *at_start) {
        return;
    }
    if !close && !blocked {
        let frame = ctx.cumulative_frame_nr();
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique(BACKDROP_SHOWN), frame));
    }
    if close && import {
        app.renderer.forget_imports();
        app.review_listed = None;
    }
    app.ui.dialog = if close { None } else { Some(dlg) };
}

/// The band of the top bar that doubles as the window's title bar, as drawn last frame: `None`
/// without the integrated title bar (Windows, Linux, the web), in macOS full screen, and while the
/// bar isn't on screen (the full-screen photo view).
fn title_bar_band(app: &LightcraftApp) -> Option<egui::Rect> {
    // (the full-screen photo view draws no top bar, so the frame it is entered on still holds last frame's region)
    if !app.integrated_titlebar || app.window_is_fullscreen || app.ui.fullscreen {
        return None;
    }
    app.widgets.iter().find(|(id, _)| id == "region:titlebar").map(|(_, r)| *r)
}

/// The bar's controls are disabled under a dialog, and the modal layer takes the hits of the layers
/// below it: this keeps the bar a window handle (drag to move, double-click to zoom), above the
/// modal like a sheet's title bar. A tall dialog reaching into the band keeps its own clicks: the
/// handle is the band on either side of it, and isn't run while the pointer is on the dialog (each
/// handle records whether the window may move, and one the pointer isn't in would say yes).
fn title_bar_handle(ctx: &egui::Context, band: egui::Rect, dialog: egui::Rect) {
    // (egui lifts an area that wasn't there the frame before above the rest: a handle drawn again as the pointer leaves
    // the dialog would sit over an open dropdown and take the press meant for its item)
    if ctx.pointer_hover_pos().is_some_and(|p| dialog.contains(p) && band.contains(p)) {
        // The pointer is on the dialog where it reaches into the bar: a press there is the dialog's, so the window
        // may not move. (The bar's own empty area cannot tell: a framework modal is not a `Middle` panel over it.)
        let pass = ctx.cumulative_pass_nr();
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("title_bar_window_movable"), (pass, false)));
    }
    if egui::Popup::is_any_open(ctx) || popup_open(ctx) || ctx.pointer_hover_pos().is_some_and(|p| dialog.contains(p)) {
        return;
    }
    let sides =
        if band.intersects(dialog) { [(band.min.x, dialog.min.x), (dialog.max.x, band.max.x)] } else { [(band.min.x, band.max.x), (0.0, 0.0)] };
    for (i, (from, to)) in sides.into_iter().enumerate().filter(|(_, (from, to))| to - from > 1.0) {
        let part = egui::Rect::from_x_y_ranges(from..=to, band.y_range());
        // (above the order the framework's dialogs are in: it lists its layers above every other area of their order,
        // and egui gives the layers under its modal no hits)
        egui::Area::new(egui::Id::unique("dialog-title-bar").with(i)).order(egui::Order::Tooltip).fixed_pos(part.min).show(ctx, |ui| {
            craft_window::title_bar::empty_area(ui, part);
        });
    }
}

/// The title of a dialog.
fn dialog_title(app: &LightcraftApp, dlg: &Dialog) -> String {
    match dlg {
        Dialog::TextPrompt { title, .. } => title.as_str(),
        Dialog::NewAlbum { folder: true, .. } => "Create Folder",
        Dialog::NewAlbum { .. } => "Create Album",
        Dialog::RenameAlbum { .. } => "Rename Album",
        Dialog::Rename { .. } => "Rename Photos",
        Dialog::Import { .. } => "Import Photos",
        Dialog::LightroomResult { .. } => "Lightroom Catalog Import",
        Dialog::LabelNames { .. } => "Edit Color Label Names",
        Dialog::CaptureTime { .. } => "Edit Capture Time",
        Dialog::RenameKeyword { .. } => "Rename Keyword",
        Dialog::RenamePerson { .. } => "Rename Person",
        Dialog::KeywordTag { editing: None, .. } => "Create Keyword Tag",
        Dialog::KeywordTag { .. } => "Edit Keyword Tag",
        Dialog::DeleteKeyword { .. } => "Delete Keyword",
        Dialog::MoveKeyword { .. } => "Merge Keywords",
        Dialog::KeywordSet { .. } => "Edit Keyword Set",
        Dialog::MergeKeywords { .. } => "Merge Keywords",
        Dialog::NewSmartAlbum { .. } => "Create Smart Album",
        Dialog::AllMetadata { .. } => "All Metadata",
        Dialog::ExportHistory { .. } => "Export History",
        Dialog::CameraReport { .. } => "RAW Compatibility",
        Dialog::SystemInfo { .. } => "System Info",
        Dialog::DenoiseModel { .. } => "AI Denoise Model",
        Dialog::FaceModel { info, .. } if info["download"].is_string() => "Download Face Model",
        Dialog::FaceModel { .. } => "Add Face Model",
        Dialog::WhatsNew => "What's New",
        Dialog::Welcome { .. } => WELCOME_TITLE,
        Dialog::Cull { .. } => "Assisted Culling",
        Dialog::SmartRules { id: None, .. } => "New Smart Album",
        Dialog::SmartRules { .. } => "Edit Smart Album",
        Dialog::AutoStack { .. } => "Auto-Stack by Capture Time",
        Dialog::CreatePreset { .. } => "Create Preset",
        Dialog::SyncSelection { .. } => "Synchronize",
        Dialog::CopySettings { .. } => "Choose Edit Settings to Copy",
        Dialog::PasteSettings { .. } => "Paste Selected Settings",
        Dialog::ExportVariants { .. } => "Export Multiple Sizes and Formats",
        Dialog::Export { .. } => "Export",
        Dialog::ContactSheet { .. } => "Contact Sheet PDF",
        Dialog::SlideshowExport { .. } => "Export Slideshow",
        Dialog::Print => "Print",
        Dialog::Merge { opts } => opts.title(),
        Dialog::MergeResult { .. } => "Photo Merge Result",
        Dialog::Settings { .. } => "Settings",
        Dialog::ConfirmRejected { .. } => "Review Rejected Photos",
        Dialog::ConfirmDelete { .. } => "Delete Photos",
        Dialog::EmptyRecentlyDeleted { .. } => "Empty Recently Deleted",
        Dialog::MovePhotos { .. } => "Move Photos",
        Dialog::LightroomCatalog { .. } => "Lightroom Classic Catalog",
        Dialog::LightroomDestination { .. } => "Import Lightroom Catalog",
        Dialog::LensDatabase { .. } => "Lens Profiles",
        Dialog::SaveEffect { .. } => "New Effect Preset",
        Dialog::ManageEffects { .. } => "Manage Effect Presets",
        Dialog::DeleteEffects { names } if names.len() == 1 => "Delete Effect Preset",
        Dialog::DeleteEffects { .. } => "Delete Effect Presets",
        Dialog::DeletePresetGroup { .. } => "Delete Preset Group",
        Dialog::RemoveFolder { disk: true, .. } => "Remove Disk from Library",
        Dialog::RemoveFolder { .. } => "Remove Folder from Library",
        Dialog::SynchronizeFolder { .. } => "Synchronize Folder",
        // (nothing to download from in this build: the dialog explains the manual install)
        Dialog::SamModel { .. } if sam_by_hand(&app.runtime().session().segmenter) => "Install the SAM 3 Model",
        Dialog::SamModel { .. } => "Download the SAM 3 Model?",
        Dialog::About => "About Craftone",
        Dialog::Shortcuts => "Keyboard Shortcuts",
        Dialog::ViewOptions => "View Options",
    }
    .to_string()
}

/// Whether a dialog only shows something: a model file LightCraft cannot use has nothing to confirm, nor has a
/// dialog that only shows something (one Close, no Cancel / OK).
fn is_informational(dlg: &Dialog) -> bool {
    let unusable_model = matches!(dlg, Dialog::DenoiseModel { info, .. } | Dialog::FaceModel { info, .. } if info["kind"] == "unsupported");
    unusable_model || matches!(dlg, Dialog::LightroomResult { first: None, .. }) || only_shows(dlg)
}

/// What the SAM 3 download looks like: installed, running, failed, and whether there is nowhere to download from.
struct SamState {
    installed: bool,
    running: bool,
    failed: bool,
    /// no download location in this build: nothing to offer but the manual install
    by_hand: bool,
}

impl SamState {
    fn of(app: &LightcraftApp) -> Self {
        let sam = &app.runtime().session().segmenter;
        SamState {
            installed: sam.installed(),
            running: sam.download_status().running,
            failed: sam.download_status().error.is_some(),
            by_hand: sam_by_hand(sam),
        }
    }
}

/// The label of a dialog's cancel button.
fn cancel_label(dlg: &Dialog, sam: &SamState) -> &'static str {
    match dlg {
        Dialog::SamModel { .. } if sam.running || sam.installed || sam.by_hand => "Close",
        Dialog::SamModel { .. } | Dialog::LensDatabase { .. } => "Not Now",
        Dialog::LightroomResult { .. } => "Close",
        _ => "Cancel",
    }
}

/// The label of a dialog's confirm button (empty: it has none).
fn ok_label(app: &LightcraftApp, dlg: &Dialog, informational: bool, sam: &SamState) -> String {
    match dlg {
        Dialog::Import { opts } => import_ok_label(opts),
        Dialog::ExportVariants { .. } => photos_ok_label("Export", app.runtime().session().selection.ids.len().max(1)),
        Dialog::Export { photos, .. } => {
            photos_ok_label("Export", photos.as_ref().map_or_else(|| app.runtime().session().selection.ids.len().max(1), |(_, ids)| ids.len()))
        }
        Dialog::SamModel { .. } => sam_ok_label(dlg, sam).to_string(),
        _ => fixed_ok_label(app, dlg, informational).to_string(),
    }
}

/// "Import 3 Photos", "Export 1 Photo": a verb and how many photos it acts on.
fn photos_ok_label(verb: &str, n: usize) -> String {
    crate::i18n::tr_format!("{verb} {n} Photo{}", crate::i18n::plural_s(n), verb = crate::i18n::tr(verb), n = n)
}

/// The import review's confirm: "Import 3 Photos", or with Move "Move 3 Photos". A checked file whose photo is in
/// Recently Deleted is restored, not moved (its files stay where they are), so Move counts those apart:
/// "Move 2 Photos · Restore 1 Photo", or "Restore 1 Photo" when nothing is left to move.
fn import_ok_label(opts: &crate::import::ImportDialog) -> String {
    let n = opts.selected_count();
    if !(opts.copy && opts.move_files) {
        return photos_ok_label("Import", n);
    }
    let restored = opts.restored_count();
    match (n - restored, restored) {
        (_, 0) => photos_ok_label("Move", n),
        (0, r) => photos_ok_label("Restore", r),
        (m, r) => format!("{} · {}", photos_ok_label("Move", m), photos_ok_label("Restore", r)),
    }
}

/// The confirm labels that are one fixed phrase.
fn fixed_ok_label(app: &LightcraftApp, dlg: &Dialog, informational: bool) -> &'static str {
    match dlg {
        // worded with a count or by the SAM state: `ok_label` builds them
        Dialog::Import { .. } | Dialog::ExportVariants { .. } | Dialog::Export { .. } | Dialog::SamModel { .. } => "",
        Dialog::LightroomResult { first: Some(_), .. } => "Show in Library",
        Dialog::ContactSheet { .. } => "Choose PDF…",
        Dialog::SlideshowExport { .. } => "Export…",
        Dialog::Print => "Print to PDF…",
        Dialog::Merge { .. } => "Merge",
        Dialog::DenoiseModel { info, .. } if !informational && info["download"].is_string() => "Accept & Download",
        Dialog::DenoiseModel { .. } if !informational => "Install",
        Dialog::FaceModel { info, .. } if !informational && info["download"].is_string() => "Download",
        Dialog::FaceModel { .. } if !informational => "Install",
        Dialog::ConfirmRejected { .. } => "Move to Recently Deleted",
        Dialog::ConfirmDelete { .. } | Dialog::DeleteKeyword { .. } | Dialog::DeleteEffects { .. } | Dialog::DeletePresetGroup { .. } => "Delete",
        Dialog::EmptyRecentlyDeleted { .. } => "Empty",
        Dialog::SaveEffect { .. }
        | Dialog::NewAlbum { .. }
        | Dialog::NewSmartAlbum { .. }
        | Dialog::SmartRules { id: None, .. }
        | Dialog::CreatePreset { .. } => "Create",
        Dialog::SmartRules { .. } | Dialog::LabelNames { .. } => "Save",
        Dialog::RenameKeyword { from, to } if app.runtime().session().catalog.has_keyword(to) && !lightcraft_catalog::keywords::same(from, to) => {
            "Merge Keywords"
        }
        Dialog::RenameAlbum { .. } | Dialog::Rename { .. } | Dialog::RenameKeyword { .. } => "Rename",
        Dialog::AutoStack { .. } => "Create Stacks",
        Dialog::CaptureTime { .. } => "Change Time",
        Dialog::Cull { .. } => "Cull",
        Dialog::SyncSelection { .. } => "Synchronize",
        Dialog::CopySettings { .. } => "Copy",
        Dialog::PasteSettings { .. } => "Paste",
        Dialog::TextPrompt { command, .. } => lightcraft_workspace_api::dialogs::common::prompt_verb(command),
        Dialog::MovePhotos { .. } => "Move",
        // (not "Merge": that is photo merging, HDR / panorama, in some languages)
        Dialog::MoveKeyword { .. } | Dialog::MergeKeywords { .. } => "Merge Keywords",
        Dialog::KeywordSet { .. } => "Save",
        Dialog::KeywordTag { editing: None, .. } => "Create",
        Dialog::KeywordTag { .. } => "Save",
        Dialog::RemoveFolder { .. } => "Remove",
        Dialog::LightroomCatalog { .. } => "Import Lightroom Catalog…",
        d @ Dialog::LightroomDestination { .. } => crate::lightroom_destination::ok_label(d),
        Dialog::Welcome { .. } => "",
        Dialog::LensDatabase { .. } => "Download",
        Dialog::SynchronizeFolder { .. } if informational => "Close",
        Dialog::SynchronizeFolder { .. } => "Synchronize",
        Dialog::RenamePerson { from, to, .. } if person_rename_plan(&app.runtime().session().catalog, from, to).needs_merge => "Merge",
        Dialog::RenamePerson { .. } => "Rename",
        // the dialogs that only show something, or a model file that can't be used
        Dialog::About
        | Dialog::Shortcuts
        | Dialog::Settings { .. }
        | Dialog::ExportHistory { .. }
        | Dialog::CameraReport { .. }
        | Dialog::SystemInfo { .. }
        | Dialog::AllMetadata { .. }
        | Dialog::WhatsNew
        | Dialog::ManageEffects { .. }
        | Dialog::ViewOptions
        | Dialog::MergeResult { .. }
        | Dialog::LightroomResult { .. }
        | Dialog::DenoiseModel { .. }
        | Dialog::FaceModel { .. } => "Close",
    }
}

/// The label of the SAM 3 dialog's confirm button.
fn sam_ok_label(dlg: &Dialog, sam: &SamState) -> &'static str {
    match dlg {
        Dialog::SamModel { then: Some(_), .. } if sam.installed => "Continue",
        Dialog::SamModel { .. } if sam.installed || sam.running || sam.by_hand => "",
        Dialog::SamModel { error, .. } if error.is_some() || sam.failed => "Try Again",
        _ => "Download",
    }
}

// Preview and confirm must refer to the same photos as the dialog header,
// including when automation changes only the active photo in a selection.
fn transfer_warning(app: &LightcraftApp, dlg: &Dialog) -> Option<&'static str> {
    match dlg {
        Dialog::SyncSelection { selection, generation, source, .. } => {
            lightcraft_workspace_runtime::dialogs::confirm::sync_warning(app.runtime().session(), *generation, *source, selection)
        }
        Dialog::PasteSettings { selection, generation, clipboard, .. } => {
            lightcraft_workspace_runtime::dialogs::confirm::paste_warning(app.runtime().session(), *generation, *clipboard, selection)
        }
        _ => None,
    }
}

/// Whether the confirm button works: installing waits for the licence to be accepted (and Synchronize waits for the
/// scan), a rename waits for its conflicts to be settled, smart-album rules that can't mean anything wait to be fixed.
fn can_confirm(app: &LightcraftApp, dlg: &Dialog, informational: bool) -> bool {
    let rename_blocked = match dlg {
        Dialog::RenamePerson { from, to, merge } => {
            let plan = person_rename_plan(&app.runtime().session().catalog, from, to);
            plan.block.is_some() || (plan.needs_merge && !*merge)
        }
        _ => false,
    };
    if transfer_warning(app, dlg).is_some() {
        return false;
    }
    let waiting = matches!(
        dlg,
        Dialog::DenoiseModel { accepted: false, .. } | Dialog::FaceModel { accepted: false, .. } | Dialog::SynchronizeFolder { counts: None, .. }
    );
    let bad_rules = matches!(dlg, Dialog::SmartRules { id, rules, .. }
        if no_match_album(app, *id).is_none()
            && !rules.check_for(&app.runtime().session().catalog, id.map(lightcraft_catalog::AlbumId)).is_empty());
    !dlg.waits_for_path_copy() && !rename_blocked && (informational || (!waiting && !bad_rules))
}

/// Say where a folder made on disk is: the new folder holds no photos yet, so the Folders list may not show it.
/// Shared by the dialog's button and `ui.dialog.confirm`.
pub(crate) fn toast_created_folder(app: &mut LightcraftApp, ctx: &egui::Context, dlg: &Dialog, made: &serde_json::Value) {
    if let Dialog::TextPrompt { command, params, .. } = dlg
        && command == "folder.create"
    {
        let (path, parent) = (made["path"].as_str().unwrap_or_default(), params["parent"].as_str().unwrap_or_default());
        app.toast(ctx, crate::panels::left::created_text(path, parent));
    }
}

/// The dialog's confirm was pressed: do it. Whether the dialog closes.
fn confirmed(app: &mut LightcraftApp, ctx: &egui::Context, dlg: &mut Dialog) -> bool {
    let mut closed = false;
    match confirm_dialog(app, dlg) {
        // the import review stays open on an error (e.g. an unusable folder template), and so
        // does Export (e.g. no folder chosen) so the choices aren't lost, and Edit Capture Time
        // (a time that isn't a date, or a shift it refuses), and the lens database offer (a download that can't
        // start: Download again or Not Now)
        Err(e)
            if matches!(
                dlg,
                Dialog::Import { .. }
                    | Dialog::Export { .. }
                    | Dialog::ContactSheet { .. }
                    | Dialog::SlideshowExport { .. }
                    | Dialog::Print
                    | Dialog::NewAlbum { .. }
                    | Dialog::NewSmartAlbum { .. }
                    | Dialog::SmartRules { .. }
                    | Dialog::KeywordTag { .. }
                    | Dialog::KeywordSet { .. }
                    | Dialog::SynchronizeFolder { .. }
                    | Dialog::SaveEffect { .. }
                    | Dialog::CaptureTime { .. }
                    | Dialog::LensDatabase { .. }
            ) =>
        {
            app.toast(ctx, e)
        }
        // the SAM 3 dialog stays open to show the download (or why it can't start)
        Err(e) if matches!(dlg, Dialog::SamModel { .. }) => {
            if let Dialog::SamModel { error, .. } = dlg {
                *error = Some(e);
            }
        }
        // Rename Group asked in another library closes: no other name makes that prompt go through
        Err(e)
            if matches!(&dlg, Dialog::TextPrompt { command, params, .. }
                if command == "preset.renameGroup"
                    && params.get("library").is_some_and(|l| l.as_u64() != Some(app.runtime().library_generation()))) =>
        {
            app.toast_error(ctx, e);
            closed = true;
        }
        // a one-line prompt that is refused stays open with its text, so the name can be fixed
        Err(e) if matches!(dlg, Dialog::TextPrompt { .. }) => app.toast_error(ctx, e),
        // a folder made on disk says so (the new folder holds no photos yet)
        Ok(r) if matches!(&dlg, Dialog::TextPrompt { command, .. } if command == "folder.create") => {
            toast_created_folder(app, ctx, dlg, &r);
            closed = true;
        }
        Ok(r) if matches!(dlg, Dialog::NewAlbum { .. }) && r.get("skipped").and_then(serde_json::Value::as_u64).is_some_and(|n| n > 0) => {
            // albums hold library photos (issue #684): say which part of the selection stayed out
            crate::panels::grid::toast_skipped(app, ctx, &r);
            closed = true;
        }
        // a move says how it went, or why nothing moved
        Ok(r) if matches!(dlg, Dialog::MovePhotos { .. }) => {
            if let Dialog::MovePhotos { name, .. } = dlg {
                let text = crate::panels::left::moved_text(r["moved"].as_u64().unwrap_or(0), name);
                app.toast(ctx, text);
            }
            closed = true;
        }
        // (nor is a refusal to empty Recently Deleted, or to delete a preset group, dropped in silence: another
        // library opened, the group changed)
        Err(e) if matches!(dlg, Dialog::MovePhotos { .. } | Dialog::EmptyRecentlyDeleted { .. } | Dialog::DeletePresetGroup { .. }) => {
            app.toast(ctx, e);
            closed = !dlg.waits_for_path_copy();
        }
        // photos whose capture time doesn't read are left as they were: say so
        Ok(r) if matches!(dlg, Dialog::CaptureTime { .. }) && r["unreadable"].as_u64().is_some_and(|n| n > 0) => {
            app.toast(ctx, crate::i18n::tr("Photos whose capture time can't be read were left as they were"));
            closed = true;
        }
        // where a Lightroom catalog goes: stays open to be corrected (a folder that isn't
        // empty), unless the library it names has gone
        Err(e) if matches!(dlg, Dialog::LightroomDestination { .. }) => {
            closed = !crate::lightroom_destination::keeps_open_on_error(app, dlg);
            app.toast(ctx, e);
        }
        Ok(_) if keeps_open(app, dlg) => {
            if let Dialog::SamModel { error, .. } = dlg {
                *error = None;
            }
        }
        _ => closed = true,
    }

    closed
}

/// Whether a dialog stays open after its action succeeded (the SAM 3 dialog while the model
/// downloads).
pub fn keeps_open(app: &LightcraftApp, dlg: &Dialog) -> bool {
    matches!(dlg, Dialog::SamModel { .. }) && !app.runtime().session().segmenter.installed()
}

/// The body of the AutoStack dialog.
fn auto_stack_body(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens, dlg: &mut Dialog) {
    let Dialog::AutoStack { gap } = dlg else { return };
    ui.label(egui::RichText::new(crate::i18n::tr("Stack photos taken within this time of each other:")).color(t.text_label));
    cull::gap_control(
        ui,
        "slider:autoStackGap",
        "value:autoStackGap",
        crate::i18n::tr("Stack photos taken within this time of each other:"),
        gap,
        1.0..=86400.0,
        false,
    );
    let (preview, scope) = {
        let session = app.runtime_mut().session_mut();
        let preview = session.execute("stack.auto", &json!({"gap": *gap, "preview": true})).unwrap_or_default();
        let scope = if session.selection.ids.len() > 1 { "the selected photos" } else { "the photos in view" };
        (preview, scope)
    };
    ui.label(
        egui::RichText::new({
            let (stacks, photos) = (preview["stacks"].as_u64().unwrap_or(0), preview["photos"].as_u64().unwrap_or(0));
            crate::i18n::tr_format!(
                "Creates {stacks} stack{} from {photos} of {scope}",
                if stacks == 1 { "" } else { "s" },
                stacks = stacks,
                photos = photos,
                scope = crate::i18n::tr(scope)
            )
        })
        .color(t.text_dim),
    );
}

/// The body of the Cull dialog.
fn cull_body(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens, dlg: &mut Dialog) {
    cull::body(app, ui, t, dlg);
}

/// The What's New blocks in the current language, parsed once per language and reused on every
/// redraw: the dialog repaints while it scrolls, and the whole history would be re-translated and
/// re-parsed each frame.
fn whats_new_cached() -> std::rc::Rc<[WhatsNewBlock]> {
    type Cached = Option<(crate::i18n::Locale, std::rc::Rc<[WhatsNewBlock]>)>;
    thread_local! {
        static CACHE: std::cell::RefCell<Cached> = const { std::cell::RefCell::new(None) };
    }
    let language = crate::i18n::language();
    CACHE.with_borrow_mut(|cache| match cache {
        Some((cached, blocks)) if *cached == language => blocks.clone(),
        _ => {
            let blocks: std::rc::Rc<[WhatsNewBlock]> = whats_new_blocks(WHATS_NEW, |line| whats_new_glyphs(crate::i18n::tr(line))).into();
            *cache = Some((language, blocks.clone()));
            blocks
        }
    })
}

/// The body of the WhatsNew dialog.
fn whats_new_body(ui: &mut egui::Ui, dlg: &mut Dialog) {
    let Dialog::WhatsNew = dlg else { return };
    lightcraft_workspace_ui::dialogs::whats_new::body(ui, &whats_new_cached());
}

/// The body of the LightroomResult dialog.
fn lightroom_result_body(ui: &mut egui::Ui, dlg: &mut Dialog) {
    let Dialog::LightroomResult { summary, library, details, first } = dlg else { return };
    let snapshot = LightroomResultSnapshot { summary: summary.clone(), library: library.clone(), details: details.clone(), first: *first };
    small_dialogs::lightroom_result(ui, &snapshot, &HostText);
}

fn camera_body(ui: &mut egui::Ui, report: &lightcraft_engine::camera_check::Report) {
    use crate::i18n::{tr, tr_format};
    use lightcraft_engine::camera_check::Outcome;
    if report.cancelled {
        ui.label(tr("Cancelled. This is a partial report."));
    }
    ui.label(tr_format!(
        "Checked {done} of {total} · Decoded {ok} · Preview only {preview} · Failed {failed}",
        done = report.rows.len(),
        total = report.total,
        ok = report.decoded,
        preview = report.preview_only,
        failed = report.failed
    ));
    ui.label(tr("Rows follow the selection order. Copies sharing one file are checked once."));
    if ui.button(tr("Copy redacted JSON")).clicked()
        && let Ok(text) = serde_json::to_string_pretty(report)
    {
        ui.ctx().copy_text(text);
    }
    let height = ui.text_style_height(&egui::TextStyle::Body);
    egui::ScrollArea::vertical().max_height(ui.available_height()).show_rows(ui, height, report.rows.len(), |ui, range| {
        for row in &report.rows[range] {
            let verdict = tr(match row.outcome {
                Outcome::Decoded => "Decoded",
                Outcome::PreviewOnly => "Preview only",
                Outcome::Unreadable => "Cannot read file",
                Outcome::Unrecognized => "Unrecognized RAW format",
                Outcome::DecodeFailed => "Decode failed",
                Outcome::InvalidSamples => "Invalid sensor samples",
                Outcome::Inconsistent => "Header mismatch",
            });
            let dimensions = row.dimensions.map(|[w, h]| format!("{w} × {h}")).unwrap_or_default();
            let line = format!("{} · {}  {}  {}", row.position, verdict, row.format.as_deref().unwrap_or_default(), dimensions);
            ui.add(egui::Label::new(&line).truncate()).on_hover_text(line);
        }
    });
}

/// The body of the SystemInfo dialog.
fn system_info_body(ui: &mut egui::Ui, dlg: &mut Dialog) {
    let Dialog::SystemInfo { rows } = dlg else { return };
    small_dialogs::system_info(ui, rows, &HostText);
}

/// The body of the AllMetadata dialog.
fn all_metadata_body(ui: &mut egui::Ui, dlg: &mut Dialog) {
    let Dialog::AllMetadata { title, rows, search } = dlg else { return };
    let mut snapshot = lightcraft_workspace_runtime::dialogs::confirm::all_metadata_snapshot(title, rows, search);
    let ctx = ui.ctx().clone();
    let options = crate::text_field::options(&ctx);
    small_dialogs::all_metadata(ui, &mut snapshot, &HostText, options);
    if !measuring(ui) {
        search.clone_from(&snapshot.search);
    }
}

/// A saved view that matches nothing regardless of its stored criteria.
fn no_match_album(app: &LightcraftApp, id: Option<u64>) -> Option<&lightcraft_catalog::Filter> {
    id.and_then(|id| app.runtime().session().catalog.album(lightcraft_catalog::AlbumId(id)))
        .and_then(|album| album.smart.as_deref())
        .filter(|filter| filter.only_none)
}

/// The body of the SmartRules dialog.
fn smart_rules_body(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens, close: &mut bool, dlg: &mut Dialog) {
    let Dialog::SmartRules { id, name, rules, instance, allow_matching, .. } = dlg else { return };
    let real = !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx());
    if real {
        crate::dialogs::rules_editor::rules_reorder::bind(ui.ctx(), *instance);
        app.smart_rules_refocus.bind(*instance);
    }
    use craft::ui::contract::{Bind, Props as _, Show as _};
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ui.spacing().interact_size.y.max(24.0)), egui::Sense::hover());
    let eligible = real && ui.is_enabled() && ui.is_visible() && ui.clip_rect().intersects(rect);
    let shown = craft::ui::text::TextField::new(crate::i18n::tr("Name").to_owned(), Bind::bound(name))
        .id_salt("field:smartName")
        .placeholder(crate::i18n::tr("Name").to_owned())
        // A covering legacy prompt freezes the draft, including gesture-cancel restores.
        // Disabled presentation alone can still produce an SDK Cancel on the old focus.
        .read_only(!ui.is_enabled())
        .limit(None)
        .show_at(ui, rect);
    if real {
        crate::widgets::register_response("field:smartName", shown.response.rect, &shown.response);
    }
    // Only this plain Name opts into the observed legacy one-Escape whole-draft close.
    // No programmatic draft-revert/completion path is installed here: public `escaped`
    // also covers Escape-reason Revert and must not be treated as proof of a physical key.
    *close |= eligible && shown.escaped;
    ui.add_space(6.0);
    if let Some(saved) = no_match_album(app, *id).cloned() {
        smart_rules_no_match_body(app, ui, allow_matching, saved);
        return;
    }
    // the folder an album made from a folder view carries is not in the editor, but it counts
    let folder = id
        .and_then(|id| app.runtime().session().catalog.album(lightcraft_catalog::AlbumId(id)))
        .and_then(|a| a.smart.as_deref().and_then(|f| f.library_folder.clone()));
    // problems, count and albums: cached until the catalog or the rules change (not per frame)
    let (runtime, caches) = app.split_runtime_caches();
    let now = (runtime.session().clock)();
    let view = caches.rules_view(&runtime.session().catalog, rules, *id, folder, &now);
    let env = crate::panels::rules_editor::Env { problems: view.problems.clone(), today: now, albums: view.albums.clone() };
    // a drag that began in another dialog is not this one's, whatever its rules say
    egui::ScrollArea::vertical().max_height(list_height(ui, 360.0)).auto_shrink([false, true]).show(ui, |ui| {
        crate::panels::rules_editor::edit(ui, rules, &env, &mut app.smart_rules_refocus);
    });
    ui.add_space(4.0);
    if view.problems.is_empty() {
        ui.label(egui::RichText::new(smart_rules_match_text(view.count)).color(t.text_dim));
    } else {
        ui.label(egui::RichText::new(crate::i18n::tr("Fix the marked rules to save this album.")).color(t.caution));
    }
}

/// The existing rules are read-only while editing a no-match album's matching behavior.
fn smart_rules_no_match_body(app: &mut LightcraftApp, ui: &mut egui::Ui, allow_matching: &mut bool, mut saved: lightcraft_catalog::Filter) {
    dialog_check(ui, "field:smartAllowMatching", "Allow saved rules to match photos", allow_matching);
    let preview = if *allow_matching {
        saved.only_none = false;
        smart_rules_match_text(smart_filter_preview_count(app, &saved))
    } else {
        crate::i18n::tr("Only 0 photos").to_string()
    };
    // Keep one live node across both states: the screen reader gets changed text without moving focus.
    let status = ui.push_id("smartRulesMatchStatus", |ui| ui.label(preview)).inner;
    if !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx()) {
        crate::widgets::announce_live(&status);
    }
}

fn smart_rules_match_text(n: usize) -> String {
    crate::i18n::tr_format!("{n} photo{} match · updates automatically as photos change", if n == 1 { "" } else { "s" }, n = n)
}

fn smart_filter_preview_count(app: &mut LightcraftApp, rules: &lightcraft_catalog::Filter) -> usize {
    if rules.only_none {
        return 0;
    }
    // counted when the library or the rules change (or, for "in the last…" rules, the minute), not every frame
    let now = (app.runtime().session().clock)();
    let minute = if rules.depends_on_now() { now.get(..16).unwrap_or(&now) } else { "" };
    let (runtime, caches) = app.split_runtime_caches();
    caches.dialog_count(&runtime.session().catalog, ("smartAlbum", format!("{rules:?}"), minute), || {
        lightcraft_catalog::rules::set_now(Some(now.clone()));
        runtime.session().catalog.query(rules, &Default::default()).len()
    })
}

/// The body of the NewSmartAlbum dialog.
fn new_smart_album_body(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens, confirm: &mut bool, dlg: &mut Dialog) {
    let Dialog::NewSmartAlbum { name, .. } = dlg else { return };
    if dialog_field(ui, "field:smartAlbumName", name, "Name") {
        *confirm = true;
    }
    let rules = app.runtime().session().view_rules();
    let n = smart_filter_preview_count(app, &rules);
    ui.label(
        egui::RichText::new(crate::i18n::tr_format!("Matches: {}", crate::i18n::filter_label(&rules, &app.runtime().session().catalog)))
            .color(t.text_label),
    );
    ui.label(
        egui::RichText::new(crate::i18n::tr_format!(
            "{n} photo{} now · updates automatically as photos change",
            if n == 1 { "" } else { "s" },
            n = n
        ))
        .color(t.text_dim),
    );
}

/// The body of the CaptureTime dialog.
fn capture_time_body(app: &mut LightcraftApp, ui: &mut egui::Ui, dlg: &mut Dialog) {
    let Dialog::CaptureTime { mode, time, days, hours, minutes, zone, each } = dlg else { return };
    let mut draft =
        CaptureTimeDraft { mode: mode.clone(), time: time.clone(), days: *days, hours: *hours, minutes: *minutes, zone: *zone, each: *each };
    let snapshot = lightcraft_workspace_runtime::dialogs::confirm::capture_time_snapshot(app.runtime().session(), &draft);
    let ctx = ui.ctx().clone();
    let options = crate::text_field::options(&ctx);
    small_dialogs::capture_time(ui, &mut draft, &snapshot, &HostText, options);
    if !measuring(ui) {
        *mode = draft.mode;
        *time = draft.time;
        *days = draft.days;
        *hours = draft.hours;
        *minutes = draft.minutes;
        *zone = draft.zone;
        *each = draft.each;
    }
}

/// The body of the LabelNames dialog.
fn label_names_body(app: &mut LightcraftApp, ui: &mut egui::Ui, _t: &Tokens, dlg: &mut Dialog) -> bool {
    let Dialog::LabelNames { names, save_as } = dlg else {
        return false;
    };
    let sets = lightcraft_workspace_runtime::dialogs::confirm::label_sets(app.runtime().session());
    let mut draft = LabelNamesDraft::new(names, save_as);
    let escaped = small_dialogs::label_names(ui, &mut draft, &sets, &HostText);
    if !measuring(ui) && ui.is_enabled() {
        let (next_names, next_save_as) = draft.into_parts();
        *names = next_names;
        *save_as = next_save_as;
    }
    escaped
}

/// The body of the MergeKeywords dialog.
fn merge_keywords_body(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens, confirm: &mut bool, dlg: &mut Dialog) {
    let Dialog::MergeKeywords { from, into } = dlg else { return };
    ui.label(
        egui::RichText::new(crate::i18n::tr_format!("Replace {} with:", from.iter().map(|f| format!("“{f}”")).collect::<Vec<_>>().join(", ")))
            .color(t.text_label),
    );
    if dialog_field(ui, "field:keywordInto", into, "Keyword") {
        *confirm = true;
    }
    let suggestions = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.suggestions(&runtime.session().catalog, from, into, 12)
    };
    let options: Vec<String> = suggestions.iter().filter(|k| !from.iter().any(|f| lightcraft_catalog::keywords::is_under(k, f))).cloned().collect();
    ui.horizontal_wrapped(|ui| {
        for k in options {
            use craft::ui::contract::{Props as _, Show as _};
            // a keyword chip: a small framework button named by the keyword
            let chip = craft::ui::buttons::Button::new(k.clone()).id_salt(("keywordIntoChip", &k)).size(craft::theme::ControlSize::Sm).show(ui);
            if !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx()) {
                crate::widgets::register_response(format!("button:keywordInto-{k}"), chip.response.rect, &chip.response);
                if chip.clicked() {
                    *into = k;
                }
            }
        }
    });
}

/// The body of the NewAlbum dialog.
fn new_album_body(app: &mut LightcraftApp, ui: &mut egui::Ui, confirm: &mut bool, dlg: &mut Dialog) {
    let Dialog::NewAlbum { name, folder, parent, include_selected, ids } = dlg else {
        return;
    };
    let mut draft = NewAlbumDraft {
        name: name.clone(),
        folder: *folder,
        parent: *parent,
        include_selected: *include_selected,
        ids: ids.clone(),
        selected: app.runtime().session().selected().len(),
    };
    let submitted = small_dialogs::new_album(ui, &mut draft, &HostText);
    if !measuring(ui) {
        *name = draft.name;
        *include_selected = draft.include_selected;
    }
    if submitted {
        *confirm = true;
    }
}

fn local_preview_key(app: &LightcraftApp, ui: &egui::Ui, action: Transfer, groups: &[String], replace: bool) -> egui::Id {
    ui.make_persistent_id((
        action,
        groups,
        replace,
        app.runtime().session().catalog.revision,
        app.runtime().library_generation(),
        app.runtime().session().clipboard_generation(),
        app.selection_seen.1,
        app.runtime().active_photo_id(),
    ))
}

fn local_preview_data(ui: &egui::Ui, key: egui::Id) -> Option<(String, std::sync::Arc<Vec<Destination>>)> {
    ui.data(|data| data.get_temp::<(String, std::sync::Arc<Vec<Destination>>)>(key))
}

fn run_local_preview(app: &mut LightcraftApp, ui: &mut egui::Ui, key: egui::Id, action: Transfer, groups: &[String], replace: bool) {
    let (command, params) = edit_adapter::settings(EditSettings { action, groups, replace, preview: true });
    let result = crate::transfer::command(app, command, &params, Some(key)).unwrap_or_else(|| app.run(command, params));
    match result {
        Ok(v) if v["pending"] == true => {}
        Ok(v) => store_local_preview(ui.ctx(), key, &v["local"]),
        Err(e) => app.toast_error(ui.ctx(), e),
    }
}

pub(crate) fn store_local_preview(ctx: &egui::Context, key: egui::Id, v: &serde_json::Value) {
    let preview = edit_adapter::local_preview(v);
    let text = crate::i18n::tr_format!(
        "Add {add} · Update {update} · Remove {remove} · Conflicts {conflicts} · Skip {skip}",
        add = preview.total.added,
        update = preview.total.updated,
        remove = preview.total.removed,
        conflicts = preview.total.conflicts,
        skip = preview.total.skipped
    );
    ctx.data_mut(|data| data.insert_temp(key, (text, std::sync::Arc::new(preview.photos))));
}

fn create_preset_body(ui: &mut egui::Ui, confirm: &mut bool, dlg: &mut Dialog) {
    let Dialog::CreatePreset { name, group, groups } = dlg else { return };
    let mut draft = CreatePresetDraft { name: name.clone(), group: group.clone(), groups: groups.clone() };
    let labels = export::labels(ui.ctx());
    let ctx = ui.ctx().clone();
    let options = crate::text_field::options(&ctx);
    let submitted = small_dialogs::create_preset(ui, &mut draft, &labels, &HostText, options);
    if !measuring(ui) {
        *name = draft.name;
        *group = draft.group;
        *groups = draft.groups;
    }
    if submitted {
        *confirm = true;
    }
}

/// The body of the PasteSettings dialog.
fn paste_settings_body(app: &mut LightcraftApp, ui: &mut egui::Ui, dlg: &mut Dialog) {
    let Dialog::PasteSettings { groups, selection, .. } = dlg else { return };
    let labels = export::labels(ui.ctx());
    let action = Transfer::Paste;
    let key = local_preview_key(app, ui, action, groups, app.ui.replace_local_edits);
    let preview = local_preview_data(ui, key);
    let mut draft = SelectionSettingsDraft { groups: groups.clone(), selected: selection.len(), replace_local_edits: app.ui.replace_local_edits };
    let view = preview.as_ref().map(|(summary, photos)| LocalPreview { key, summary: summary.as_str(), photos: photos.as_slice() });
    let workspace = crate::workspace::in_workspace(ui.ctx());
    let clicked = small_dialogs::paste_settings(ui, &mut draft, &labels, &HostText, workspace, view);
    if !measuring(ui) {
        *groups = draft.groups;
        app.ui.replace_local_edits = draft.replace_local_edits;
    }
    if clicked {
        run_local_preview(app, ui, key, action, groups, app.ui.replace_local_edits);
        ui.ctx().request_repaint();
    }
}

/// The body of the Synchronize dialog.
fn sync_settings_body(app: &mut LightcraftApp, ui: &mut egui::Ui, dlg: &mut Dialog) {
    let Dialog::SyncSelection { groups, source, selection, .. } = dlg else { return };
    let labels = export::labels(ui.ctx());
    let action = Transfer::Sync;
    let key = local_preview_key(app, ui, action, groups, app.ui.replace_local_edits);
    let preview = local_preview_data(ui, key);
    let epoch = app.selection_seen.1;
    let source_name = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.photos.row(runtime.session(), epoch, *source).map(|photo| photo.name.to_owned())
    };
    let mut draft = SelectionSettingsDraft { groups: groups.clone(), selected: selection.len(), replace_local_edits: app.ui.replace_local_edits };
    let view = preview.as_ref().map(|(summary, photos)| LocalPreview { key, summary: summary.as_str(), photos: photos.as_slice() });
    let workspace = crate::workspace::in_workspace(ui.ctx());
    let clicked = small_dialogs::sync_settings(ui, &mut draft, source_name.as_deref(), &labels, &HostText, workspace, view);
    if !measuring(ui) {
        *groups = draft.groups;
        app.ui.replace_local_edits = draft.replace_local_edits;
    }
    if clicked {
        run_local_preview(app, ui, key, action, groups, app.ui.replace_local_edits);
        ui.ctx().request_repaint();
    }
}

/// The body of the ContactSheet dialog.
fn contact_sheet_body(app: &mut LightcraftApp, ui: &mut egui::Ui, dlg: &mut Dialog) {
    let Dialog::ContactSheet { options } = dlg else { return };
    let mut draft = lightcraft_workspace_runtime::dialogs::confirm::contact_sheet_draft(options);
    let selected = app.runtime().session().selected().len();
    small_dialogs::contact_sheet(ui, &mut draft, selected, &HostText);
    if !measuring(ui) {
        *options = lightcraft_workspace_runtime::dialogs::confirm::contact_sheet_options(&draft);
    }
}

/// Export keeps the established dialog chrome and confirmation authority.
fn export_body(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens, dlg: &mut Dialog) {
    export::export_body(app, ui, t, dlg);
}

/// Recorded keyword option responses for the measured interaction flow tests.
fn observe_keyword_option(ui: &egui::Ui, alias: &str, response: &egui::Response) {
    #[cfg(test)]
    keyword_tag_options_flow_tests::observe(ui, alias, response);
    #[cfg(not(test))]
    let _ = (ui, alias, response);
}

fn keyword_tag_body(app: &mut LightcraftApp, ui: &mut egui::Ui, confirm: &mut bool, dlg: &mut Dialog) {
    let Dialog::KeywordTag {
        editing,
        name,
        parent,
        inside,
        synonyms,
        include_on_export,
        export_containing,
        export_synonyms,
        person,
        add_to_selected,
        ..
    } = dlg
    else {
        return;
    };
    let mut draft = KeywordTagDraft {
        editing: editing.clone(),
        name: name.clone(),
        parent: parent.clone(),
        inside: *inside,
        synonyms: synonyms.clone(),
        include_on_export: *include_on_export,
        export_containing: *export_containing,
        export_synonyms: *export_synonyms,
        person: *person,
        add_to_selected: *add_to_selected,
        has_selection: !app.runtime().session().selection.ids.is_empty(),
    };
    let submitted = small_dialogs::keyword_tag(ui, &mut draft, &HostText, &mut observe_keyword_option);
    if !measuring(ui) {
        *name = draft.name;
        *inside = draft.inside;
        *synonyms = draft.synonyms;
        *include_on_export = draft.include_on_export;
        *export_containing = draft.export_containing;
        *export_synonyms = draft.export_synonyms;
        *person = draft.person;
        *add_to_selected = draft.add_to_selected;
    }
    if submitted {
        *confirm = true;
    }
}

/// The body of the MoveKeyword dialog.
fn move_keyword_body(ui: &mut egui::Ui, dlg: &mut Dialog) {
    let Dialog::MoveKeyword { keyword, parent } = dlg else { return };
    let snapshot = MoveKeywordSnapshot { keyword: keyword.clone(), parent: parent.clone() };
    small_dialogs::move_keyword(ui, &snapshot, &HostText);
}

/// The body of the DeleteKeyword dialog.
fn delete_keyword_body(ui: &mut egui::Ui, dlg: &mut Dialog) {
    let Dialog::DeleteKeyword { keyword, count } = dlg else { return };
    let snapshot = DeleteKeywordSnapshot { keyword: keyword.clone(), count: *count };
    small_dialogs::delete_keyword(ui, &snapshot, &HostText);
}

/// The body of the DeleteEffects dialog.
fn delete_effects_body(ui: &mut egui::Ui, dlg: &mut Dialog) {
    let Dialog::DeleteEffects { names } = dlg else { return };
    let snapshot = DeleteEffectsSnapshot { names: names.clone() };
    small_dialogs::delete_effects(ui, &snapshot, &HostText);
}

/// The body of the DeletePresetGroup dialog. Presets have no undo.
fn delete_preset_group_body(ui: &mut egui::Ui, dlg: &mut Dialog) {
    let Dialog::DeletePresetGroup { name, ids, .. } = dlg else { return };
    let snapshot = DeletePresetGroupSnapshot { name: name.clone(), count: ids.len() };
    small_dialogs::delete_preset_group(ui, &snapshot, &HostText);
}

/// The body of the MovePhotos dialog.
fn move_photos_body(ui: &mut egui::Ui, dlg: &mut Dialog) {
    let Dialog::MovePhotos { name, files, dont_ask, .. } = dlg else { return };
    let mut draft = MovePhotosDraft { name: name.clone(), files: *files, dont_ask: *dont_ask };
    small_dialogs::move_photos(ui, &mut draft, &HostText);
    if !measuring(ui) {
        *dont_ask = draft.dont_ask;
    }
}

/// The body of the LightroomCatalog dialog.
fn lightroom_catalog_body(app: &mut LightcraftApp, ui: &mut egui::Ui, dlg: &mut Dialog) {
    let Dialog::LightroomCatalog { folder, catalog } = dlg else { return };
    let mode = match app.ui.settings.lightroom_import {
        crate::state::LightroomImport::Ask => LightroomImportMode::Ask,
        crate::state::LightroomImport::AlwaysMerge => LightroomImportMode::AlwaysMerge,
    };
    let on_disk = app.runtime().session().library.as_ref().is_some_and(|l| l.on_disk);
    let snapshot = lightcraft_workspace_runtime::dialogs::confirm::lightroom_catalog_snapshot(folder, catalog.as_deref(), mode, on_disk);
    small_dialogs::lightroom_catalog(ui, &snapshot, &HostText);
}

/// The body of the RemoveFolder dialog.
fn remove_folder_body(ui: &mut egui::Ui, dlg: &mut Dialog) {
    let Dialog::RemoveFolder { name, count, path, disk } = dlg else { return };
    let snapshot = RemoveFolderSnapshot { name: name.clone(), count: *count, path: path.clone(), disk: *disk };
    small_dialogs::remove_folder(ui, &snapshot, &HostText);
}

fn confirm_rejected_body(ui: &mut egui::Ui, review: &serde_json::Value) {
    let snapshot = lightcraft_workspace_runtime::dialogs::confirm::rejected_snapshot(review);
    small_dialogs::confirm_rejected(ui, &snapshot, &HostText);
}

fn empty_recently_deleted_body(app: &mut LightcraftApp, ui: &mut egui::Ui, dlg: &mut Dialog) {
    let Dialog::EmptyRecentlyDeleted { ids, files, paths, copy_result, .. } = dlg else { return };
    let live = !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx());
    if live && let Some(copied) = copy_result.as_ref().and_then(|result| result.get()).copied() {
        *copy_result = None;
        if copied {
            app.toast(ui.ctx(), crate::i18n::copied_file_paths(paths.len()));
        } else {
            app.toast_error(ui.ctx(), crate::i18n::tr("The browser could not copy the paths. Use Save Path List to keep a text file."));
        }
    }
    let snapshot = EmptyRecentlyDeletedSnapshot { photos: ids.len(), files: *files, paths: paths.to_vec() };
    let copy_pending = copy_result.is_some();
    let can_save_paths = app.services.copy_file_paths.is_some() && app.services.write.is_some();
    let intent = small_dialogs::empty_recently_deleted(ui, &snapshot, copy_pending, can_save_paths, &HostText);
    if !live {
        return;
    }
    match intent {
        Some(EmptyDeletedIntent::CopyPaths) => {
            if let Some(copy) = &app.services.copy_file_paths {
                let result = std::sync::Arc::new(std::sync::OnceLock::new());
                *copy_result = Some(result.clone());
                let ctx = ui.ctx().clone();
                copy(
                    paths.as_ref(),
                    Box::new(move |copied| {
                        let _ = result.set(copied);
                        ctx.request_repaint();
                    }),
                );
            } else {
                ui.ctx().copy_text(paths.join("\n"));
                let message = if paths.len() == 1 {
                    crate::i18n::tr("Copy requested for one file path").to_owned()
                } else {
                    crate::i18n::tr_format!("Copy requested for {count} file paths", count = paths.len())
                };
                app.toast(ui.ctx(), message);
            }
        }
        Some(EmptyDeletedIntent::SavePaths) => {
            if let Some(write) = &mut app.services.write {
                match write("recently-deleted-paths.txt", paths.join("\n").as_bytes()) {
                    Ok(()) => app.toast(ui.ctx(), crate::i18n::tr("Path list sent for saving")),
                    Err(error) => app.toast_error(ui.ctx(), crate::i18n::tr_format!("Could not save the path list: {error}", error = error)),
                }
            }
        }
        None => {}
    }
}

fn lens_database_body(ui: &mut egui::Ui) {
    let snapshot = lightcraft_workspace_runtime::dialogs::confirm::lens_database_snapshot();
    small_dialogs::lens_database(ui, snapshot, &HostText);
}

/// About owns its SDK layer. Never put it inside the legacy modal window.
pub(crate) fn show_root(app: &mut LightcraftApp, root: &mut egui::Ui, blocked: bool) {
    if save_effect::active(app, root.ctx()) {
        return save_effect::show_root(app, root, blocked);
    }
    if !matches!(app.ui.dialog, Some(Dialog::About)) {
        return show(app, root.ctx(), blocked);
    }
    // A higher-priority native prompt owns this pass, including its dismissal event.
    if blocked || crate::panels::library_problem::blocks_dialog_input(app) {
        return;
    }
    use craft::ui::patterns::form_dialogs::{AboutDialog, AboutInfo, AboutLink};
    // The channel's name and version line (Nightly: `0.21.0 (nightly-v1)`), and on Nightly the exact source
    // commit, so a report can name the build (plain text, as the catalogs carry no translated sentence for it).
    let version = match crate::channel::commit() {
        Some(commit) => format!("{} · Nightly build {}", crate::channel::display_version(), &commit[..commit.len().min(12)]),
        None => crate::channel::display_version(),
    };
    let info = AboutInfo::new(
        crate::channel::name(),
        crate::i18n::tr("A clean-room, pure-Rust photo library and raw developer."),
        lightcraft_engine::version_label(&version),
    )
    .community(AboutLink::new(crate::i18n::tr("Craftone issues"), crate::links::ISSUES))
    .links([
        AboutLink::new(crate::i18n::tr("Craftone website"), crate::links::APP_PAGE),
        AboutLink::new(crate::i18n::tr("Source code on GitHub"), crate::links::GITHUB),
        AboutLink::new(crate::i18n::tr("LightCraft upstream project"), crate::links::UPSTREAM),
    ])
    .built_with(crate::i18n::tr_format!(
        "MIT OR Apache-2.0. Fonts: {} (OFL). Icons: original.",
        crate::theme::font_credits(app.chinese_font.is_some())
    ));
    let dialog = AboutDialog::new(&info, credits::framework_credits());
    let ctx = root.ctx().clone();
    let (out, record) = craft::ui::runtime::inspect::record(root, egui::Id::unique("about-app-contract"), |ui| {
        craft::ui::runtime::overlay::stack_place(&ctx, STACK_DIALOG, egui::Id::unique("lightcraft.dialog"), || dialog.show(ui))
    });
    // The framework dialog's window and its OK under the names every dialog has, with their real responses.
    if !root.is_sizing_pass() && !craft::ui::runtime::measure::active(root.ctx()) {
        crate::widgets::register_response("dialog:window", out.response.rect, &out.response);
        let ok = [crate::i18n::tr("OK"), crate::i18n::tr("Close")];
        if let Some(element) = record.iter().flat_map(|record| record.elements.iter()).find(|element| {
            element.component == "Button"
                && element.part.is_none()
                && element.facts.as_ref().and_then(|facts| facts.name.as_deref()).is_some_and(|name| ok.contains(&name))
        }) && let Some(response) = root.ctx().read_response(element.id)
        {
            crate::widgets::register_response("button:dialogOk", element.rect, &response);
        }
    }
    if let Some(url) = out.link {
        let _ = crate::links::open(app, &url);
    }
    if out.closed.is_some() && matches!(app.ui.dialog, Some(Dialog::About)) {
        app.ui.dialog = None;
    }
}

/// The body of the open dialog: what each kind of dialog shows between its title and its buttons. `confirm` is set
/// by a dialog that is confirmed from its body (a text field's Return).
fn dialog_content(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens, body_max: f32, confirm: &mut bool, close: &mut bool, dlg: &mut Dialog) {
    if let Some(warning) = transfer_warning(app, dlg) {
        app.ui.replace_local_edits = false;
        let line = ui.colored_label(t.caution, crate::i18n::tr(warning));
        ui.ctx().accesskit_node_builder(line.id, |node| node.set_live(egui::accesskit::Live::Polite));
        return;
    }
    match dlg {
        Dialog::AutoStack { .. } => auto_stack_body(app, ui, t, dlg),
        Dialog::Cull { .. } => cull_body(app, ui, t, dlg),
        Dialog::WhatsNew => whats_new_body(ui, dlg),
        Dialog::Welcome { page } => welcome_body(app, ui, page, close),
        Dialog::DenoiseModel { info, accepted } => crate::panels::denoise::model_dialog(app, ui, t, info, accepted),
        Dialog::FaceModel { info, accepted, .. } => crate::panels::faces::model_dialog(app, ui, t, info, accepted),
        Dialog::LightroomResult { .. } => lightroom_result_body(ui, dlg),
        Dialog::ExportHistory { records } => export::history(app, ui, records),
        Dialog::CameraReport { report } => camera_body(ui, report),
        Dialog::SystemInfo { .. } => system_info_body(ui, dlg),
        Dialog::AllMetadata { .. } => all_metadata_body(ui, dlg),
        Dialog::SmartRules { .. } => smart_rules_body(app, ui, t, close, dlg),
        Dialog::NewSmartAlbum { .. } => new_smart_album_body(app, ui, t, confirm, dlg),
        Dialog::CaptureTime { .. } => capture_time_body(app, ui, dlg),
        Dialog::LabelNames { .. } => {
            *close |= label_names_body(app, ui, t, dlg);
        }
        Dialog::Rename { .. } => rename_body(app, ui, t, dlg),
        Dialog::RenamePerson { .. } => rename_person_body(app, ui, t, confirm, dlg),
        Dialog::RenameKeyword { .. } => rename_keyword_body(app, ui, t, confirm, dlg),
        Dialog::MergeKeywords { .. } => merge_keywords_body(app, ui, t, confirm, dlg),
        Dialog::TextPrompt { value, hint, .. } => {
            let ctx = ui.ctx().clone();
            let options = crate::text_field::options(&ctx);
            if small_dialogs::text_prompt(ui, value, hint, "field:prompt", &HostText, options) {
                *confirm = true;
            }
        }
        Dialog::NewAlbum { .. } => new_album_body(app, ui, confirm, dlg),
        Dialog::RenameAlbum { name, .. } => {
            let ctx = ui.ctx().clone();
            let options = crate::text_field::options(&ctx);
            if small_dialogs::text_prompt(ui, name, "Name", "field:albumName", &HostText, options) {
                *confirm = true;
            }
        }
        Dialog::CreatePreset { .. } => create_preset_body(ui, confirm, dlg),
        Dialog::SyncSelection { .. } => sync_settings_body(app, ui, dlg),
        Dialog::CopySettings { groups } => {
            let labels = export::labels(ui.ctx());
            small_dialogs::copy_settings(ui, groups, &labels);
        }
        Dialog::PasteSettings { .. } => paste_settings_body(app, ui, dlg),
        Dialog::SlideshowExport { settings } => slideshow_export_body(app, ui, settings),
        Dialog::ContactSheet { .. } => contact_sheet_body(app, ui, dlg),
        Dialog::ExportVariants { dir, variants, set_name } => export::variants(app, ui, dir, variants, set_name),
        Dialog::Export { .. } => export_body(app, ui, t, dlg),
        Dialog::Merge { opts } => crate::merge::body(app, ui, opts),
        Dialog::MergeResult { summary, omitted } => crate::merge::result_body(ui, summary, omitted),
        Dialog::Import { opts } => crate::import::body(app, ui, opts),
        // (Settings is never taller than `body_max`, so the scroll area round it never
        // scrolls: its tab bar stays put and its pages scroll by themselves)
        Dialog::Settings { tab } => crate::panels::settings::window(app, ui, tab, body_max),
        Dialog::SamModel { error, .. } => sam_model_body(app, ui, error.as_deref()),
        Dialog::KeywordTag { .. } => keyword_tag_body(app, ui, confirm, dlg),
        // Edit Keyword Set owns its framework dialog above, not this legacy body dispatcher.
        Dialog::KeywordSet { .. } => {}
        Dialog::MoveKeyword { .. } => move_keyword_body(ui, dlg),
        Dialog::DeleteKeyword { .. } => delete_keyword_body(ui, dlg),
        Dialog::SaveEffect { name, group, fields, amount, brush } => {
            if crate::panels::mask_effects::save_body(app, ui, name, group, fields, amount, brush) {
                *confirm = true;
            }
        }
        Dialog::ManageEffects { search, selected, rename, confirm_delete, new_group } => {
            crate::panels::mask_effects::manage_body(app, ui, search, selected, rename, confirm_delete, new_group)
        }
        Dialog::DeleteEffects { .. } => delete_effects_body(ui, dlg),
        Dialog::ConfirmRejected { review } => confirm_rejected_body(ui, review),
        Dialog::DeletePresetGroup { .. } => delete_preset_group_body(ui, dlg),
        Dialog::ConfirmDelete { count } => small_dialogs::confirm_delete(ui, *count, &HostText),
        Dialog::EmptyRecentlyDeleted { .. } => empty_recently_deleted_body(app, ui, dlg),
        Dialog::MovePhotos { .. } => move_photos_body(ui, dlg),
        d @ Dialog::SynchronizeFolder { .. } => crate::sync::body(app, ui, d),
        Dialog::LightroomCatalog { .. } => lightroom_catalog_body(app, ui, dlg),
        d @ Dialog::LightroomDestination { .. } => crate::lightroom_destination::body(app, ui, d),
        Dialog::LensDatabase { .. } => lens_database_body(ui),
        Dialog::RemoveFolder { .. } => remove_folder_body(ui, dlg),
        // About is mounted on the root UI, not here: the framework shell has no body for it.
        Dialog::About => {}
        Dialog::Shortcuts => crate::panels::keymap::body(app, ui, t),
        Dialog::ViewOptions => crate::panels::settings::view_options(app, ui, t),
        Dialog::Print => *close |= crate::print_view::body(app, ui, t),
    }
}

#[cfg(test)]
mod whats_new_tests {
    use lightcraft_workspace_api::dialogs::common::plain_markdown;

    use super::{WHATS_NEW, WhatsNewBlock as B, whats_new_blocks, whats_new_cached};

    #[test]
    fn wrapped_lines_continue_their_bullet_or_paragraph() {
        // #4383: the file wraps a bullet over indented lines; they're one bullet, not one per line.
        let text = "# What's new\n\n## Unreleased\n\n### Flatpak updates\n- Help can now update Flatpak bundles.\n  This repair must arrive first. Flatpaks\n  keep their version.\n- Second `cmd` item.\n\nA paragraph that\nwraps here.\n\n### Grain\n- Grain is new. See [film grain](grain.md).\n";
        let blocks = whats_new_blocks(text, str::to_string);
        assert_eq!(
            blocks,
            [
                B::Release("Unreleased".into()),
                B::Change("Flatpak updates".into()),
                B::Bullet("Help can now update Flatpak bundles. This repair must arrive first. Flatpaks keep their version.".into()),
                B::Bullet("Second cmd item.".into()),
                B::Paragraph("A paragraph that wraps here.".into()),
                B::Change("Grain".into()),
                B::Bullet("Grain is new. See film grain.".into()),
            ]
        );
    }

    #[test]
    fn each_line_is_translated_as_the_catalog_holds_it() {
        // The catalogs are keyed by the file's lines, so the joined text is made of translated lines.
        let text = "### Change\n- first line\n  second line\n";
        let blocks = whats_new_blocks(text, |s| format!("<{s}>"));
        assert_eq!(blocks, [B::Change("<Change>".into()), B::Bullet("<first line> <second line>".into())]);
    }

    #[test]
    fn links_show_their_label() {
        assert_eq!(plain_markdown("See [film grain](grain.md)."), "See film grain.");
        assert_eq!(plain_markdown("[a](x.md) and [b](y.md)"), "a and b");
        assert_eq!(plain_markdown("Details: [focus-points.md](focus-points.md)."), "Details: focus-points.md.");
        // Brackets that aren't a link stay as they are.
        for text in ["a [b] c", "x[0] = 1", "[open", "a ](b)", "[a [b](c)"] {
            assert_eq!(plain_markdown(text), text.replace("[b](c)", "b"), "{text}");
        }
        // A link the file wraps over two lines is whole once they are joined.
        let blocks = whats_new_blocks("- See the [AI\n  Denoise](denoise.md) page.\n", str::to_string);
        assert_eq!(blocks, [B::Bullet("See the AI Denoise page.".into())]);
    }

    #[test]
    fn emphasis_shows_its_text_and_code_keeps_its_asterisks() {
        assert_eq!(
            plain_markdown("Settings ▸ **At launch**: *Open the last library* or *Ask me*."),
            "Settings ▸ At launch: Open the last library or Ask me."
        );
        assert_eq!(plain_markdown("**View ▸ Show Focus Point** (⌥F)"), "View ▸ Show Focus Point (⌥F)");
        // In a code span, text is kept as written.
        assert_eq!(plain_markdown("matched `*.jpg` case-sensitively"), "matched *.jpg case-sensitively");
        assert_eq!(plain_markdown("With `RUST_LOG=warn,lightcraft*=info`, the log"), "With RUST_LOG=warn,lightcraft*=info, the log");
        assert_eq!(plain_markdown("Agents use `slideshow.templates.*`, and **this**"), "Agents use slideshow.templates.*, and this");
        // What would be emphasis or a link outside a code span is kept inside one.
        assert_eq!(plain_markdown("glob `*x*` and `[a](b)` and `**not bold**`"), "glob *x* and [a](b) and **not bold**");
        // An asterisk that doesn't open emphasis stays.
        for text in ["2 * 3 = 6", "a*b*c", "lightcraft*", "* not", "**", "*x *"] {
            assert_eq!(plain_markdown(text), text, "{text}");
        }
        // Emphasis wrapped over two lines of the file, and a link inside emphasis.
        let blocks = whats_new_blocks("- the window's **Remove from\n  List** does the same; **[docs](a.md)**.\n", str::to_string);
        assert_eq!(blocks, [B::Bullet("the window's Remove from List does the same; docs.".into())]);
        // A code span inside emphasis keeps its asterisk; the emphasis closes after it.
        assert_eq!(plain_markdown("*Match `*.jpg` files* now"), "Match *.jpg files now");
        assert_eq!(plain_markdown("**All `*` and `**` kept**."), "All * and ** kept.");
        assert_eq!(plain_markdown("*open `tick only* here"), "open tick only here");
        // Headings lose their code ticks too.
        let blocks = whats_new_blocks("### `--import <folder>` takes HEIC\n### `>=` and `<=` work\n", str::to_string);
        assert_eq!(blocks, [B::Change("--import <folder> takes HEIC".into()), B::Change(">= and <= work".into())]);
        // Deep nesting stops at the limit instead of recursing on.
        let deep = format!("{}x{}", "**[".repeat(40), "](a)**".repeat(40));
        assert!(!plain_markdown(&deep).is_empty());
    }

    #[test]
    fn the_shipped_notes_have_no_raw_links_or_split_bullets() {
        let blocks = whats_new_blocks(WHATS_NEW, str::to_string);
        let wrapped = WHATS_NEW.lines().filter(|l| l.starts_with("  ") && !l.trim().is_empty()).count();
        assert!(wrapped > 0, "the notes wrap their bullets");
        for block in &blocks {
            let (B::Bullet(s) | B::Paragraph(s) | B::Change(s) | B::Release(s)) = block;
            assert!(!s.contains("]("), "raw link in {s}");
            assert!(!s.contains('`'), "code tick in {s}");
            assert!(!s.contains("**"), "raw emphasis in {s}");
        }
        // Every wrapped line was joined into the block above it: no block starts with lower-case
        // text cut from the middle of a sentence because of a wrap.
        let bullets = blocks.iter().filter(|b| matches!(b, B::Bullet(_))).count();
        let starts = WHATS_NEW.lines().filter(|l| l.starts_with("- ")).count();
        assert_eq!(bullets, starts);
    }

    #[test]
    fn the_cached_notes_follow_the_language() {
        // The dialog reuses its parsed blocks across redraws; a language change must not keep the old ones.
        let before = crate::i18n::language();
        crate::i18n::set_language(crate::i18n::Locale::En);
        let english = whats_new_cached();
        assert!(std::rc::Rc::ptr_eq(&english, &whats_new_cached()), "a redraw reuses the parsed blocks");
        let headings = || WHATS_NEW.lines().filter_map(|l| l.strip_prefix("### "));
        let other = *crate::i18n::Locale::ALL
            .iter()
            .find(|l| **l != crate::i18n::Locale::En && headings().any(|h| l.tr(h) != h))
            .expect("a language that translates the notes");
        crate::i18n::set_language(other);
        let translated = whats_new_cached();
        crate::i18n::set_language(before);
        assert_ne!(english, translated, "the blocks are re-read in the new language");
    }
}

#[cfg(test)]
#[path = "dialogs/smart_rules_flow_tests.rs"]
mod smart_rules_flow_tests;

#[cfg(test)]
#[path = "dialogs/new_album_flow_tests.rs"]
mod new_album_port_tests;

#[cfg(test)]
#[path = "dialogs/new_album_sdk_route_tests.rs"]
mod new_album_sdk_route_tests;

#[cfg(test)]
#[path = "dialogs/keyword_tag_options_flow_tests.rs"]
mod keyword_tag_options_flow_tests;
#[cfg(test)]
#[path = "dialogs/label_names_flow_tests.rs"]
mod label_names_port_tests;
