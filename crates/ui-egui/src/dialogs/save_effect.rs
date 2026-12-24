//! Save Effect's shared modal shell adapter. The application draft and existing confirm command
//! remain the only owners of preset validation and writes.

use lightcraft_workspace_api::dialogs::shell::{BACKDROP_PRESS, BACKDROP_SHOWN};
use lightcraft_workspace_ui::dialogs::shell::{self, BodyOutcome, FooterSpec, ShellOptions, ShellWidth};

use crate::LightcraftApp;
use crate::state::Dialog;

pub(super) fn active(app: &LightcraftApp, _ctx: &egui::Context) -> bool {
    matches!(app.ui.dialog, Some(Dialog::SaveEffect { .. }))
}

pub(super) fn owner() -> egui::Id {
    egui::Id::unique("lightcraft.save-effect")
}

/// Context-only legacy callers still mount the same real SDK shell, never an egui Window.
/// The production root path below does not introduce this extra Area.
pub(super) fn show(app: &mut LightcraftApp, ctx: &egui::Context, blocked: bool) {
    egui::Area::new(egui::Id::unique("save-effect-host")).fixed_pos(ctx.content_rect().min).show(ctx, |ui| show_root(app, ui, blocked));
}

pub(super) fn show_root(app: &mut LightcraftApp, root: &mut egui::Ui, blocked: bool) {
    let Some(mut dialog @ Dialog::SaveEffect { .. }) = app.ui.dialog.clone() else { return };
    let at_start = dialog.clone();
    let ctx = root.ctx().clone();
    let blocked = blocked || crate::panels::library_problem::blocks_dialog_input(app);
    let title_bar = super::title_bar_band(app);
    let sam = super::SamState::of(app);
    let can_confirm = super::can_confirm(app, &dialog, false);
    let primary = super::confirm_style(&dialog) == super::ConfirmStyle::Primary;
    let buttons = vec![
        FooterSpec {
            label: crate::i18n::tr(super::cancel_label(&dialog, &sam)).to_owned(),
            name: "button:dialogCancel".into(),
            enabled: true,
            primary: false,
        },
        FooterSpec {
            label: crate::i18n::tr(&super::ok_label(app, &dialog, false, &sam)).to_owned(),
            name: "button:dialogOk".into(),
            enabled: can_confirm,
            primary: primary && can_confirm,
        },
    ];
    let options = ShellOptions {
        id: owner(),
        title: crate::i18n::tr("New Effect Preset"),
        width: ShellWidth::Content,
        settings: false,
        blocked,
        footer: buttons,
        ok: Some(1),
        primary,
        close_on_enter: false,
        fit_lists: false,
        resizable: None,
        dim: true,
        title_bar,
        keep_outside: true,
    };
    let output = shell::show(root, options, |ui| {
        // the dialog is as wide as its body asks: a fixed width, not the whole window
        ui.set_width(crate::panels::mask_effects::SAVE_BODY_WIDTH);
        ui.spacing_mut().item_spacing.y = 8.0;
        let mut submitted = false;
        if let Dialog::SaveEffect { name, group, fields, amount, brush } = &mut dialog {
            submitted = crate::panels::mask_effects::save_body(app, ui, name, group, fields, amount, brush);
        }
        BodyOutcome { can_confirm: Some(super::can_confirm(app, &dialog, false)), confirm: submitted, close: false }
    });
    let Some(output) = output else { return };
    if !output.real {
        return;
    }
    if !output.popup_was_open
        && let Some(band) = title_bar
    {
        super::title_bar_handle(&ctx, band, output.window_rect);
    }
    let mut close = false;
    let mut confirm = output.body.confirm;
    if blocked {
        ctx.data_mut(|data| data.remove_temp::<bool>(egui::Id::unique(BACKDROP_PRESS)));
    } else {
        close |= output.closed.is_some();
        match output.picked {
            Some(0) => close = true,
            Some(1) => confirm = true,
            _ => {}
        }
        if app.ui.settings.close_dialogs_outside && super::clicked_backdrop(&ctx, output.window_rect, title_bar, output.popup_was_open) {
            close = true;
        }
        if confirm {
            close |= super::confirmed(app, &ctx, &mut dialog);
        }
    }
    // A command may replace the dialog. Never overwrite that handoff with our old draft.
    if app.ui.dialog.as_ref().is_some_and(|now| *now != at_start) {
        return;
    }
    if !close && !blocked {
        // Context callbacks hold egui's lock. Read the frame before the write
        // callback rather than recursively acquiring a read lock inside data_mut.
        let frame = ctx.cumulative_frame_nr();
        ctx.data_mut(|data| data.insert_temp(egui::Id::unique(BACKDROP_SHOWN), frame));
    }
    if close {
        let popup = egui::Id::unique("lightcraft.save-effect.group-popup");
        ctx.data_mut(|data| {
            data.remove_temp::<bool>(popup);
            data.remove_temp::<u64>(popup.with("shown-pass"));
        });
    }
    app.ui.dialog = if close { None } else { Some(dialog) };
}
