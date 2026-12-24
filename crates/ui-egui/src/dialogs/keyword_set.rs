//! Edit Keyword Set: host lifecycle around the engine-free workspace form.
//!
//! The draft remains `UiState::dialog`, so automation and Save use the same command boundary.
//! Cancel never writes a set; an engine refusal keeps the draft open for correction.

use super::text::HostText;
use crate::LightcraftApp;
use crate::state::Dialog;

pub(super) fn show(app: &mut LightcraftApp, ctx: &egui::Context, blocked: bool) {
    let Some(mut dialog @ Dialog::KeywordSet { .. }) = app.ui.dialog.clone() else { return };
    let Dialog::KeywordSet { replaces, name, slots, as_new } = &dialog else { return };
    let replacing = replaces.is_some();
    let mut draft = lightcraft_workspace_api::dialogs::keyword_set::Draft { name: name.clone(), slots: slots.clone(), as_new: *as_new };
    let kind = crate::theme::current(ctx).unwrap_or_else(|| app.ui.settings.theme(app.system_theme(ctx)));
    let mode = if kind.is_dark() { craft::theme::Mode::Dark } else { craft::theme::Mode::Light };
    let outside = app.ui.settings.close_dialogs_outside;
    let title_bar = super::title_bar_band(app);
    let popup_was_open =
        egui::Popup::is_any_open(ctx) || craft::ui::runtime::overlay::family(ctx, egui::Id::unique("lightcraft.keyword-set")).len() > 1;
    let output = egui::Area::new(egui::Id::unique("keyword-set-host"))
        .fixed_pos(ctx.content_rect().min)
        .show(ctx, |ui| lightcraft_workspace_ui::dialogs::keyword_set::show(ui, &mut draft, replacing, mode, blocked, &HostText));
    let Some(output) = output.inner else { return };
    if !craft::ui::runtime::measure::active(ctx)
        && let Dialog::KeywordSet { name, slots, as_new, .. } = &mut dialog
    {
        *name = draft.name;
        *slots = draft.slots;
        *as_new = draft.as_new;
    }
    ctx.memory_mut(|memory| memory.set_modal_layer(output.response.layer_id));
    if !popup_was_open && let Some(band) = title_bar {
        super::title_bar_handle(ctx, band, output.response.rect);
    }
    let backdrop = if blocked {
        ctx.data_mut(|data| data.remove_temp::<bool>(egui::Id::unique("dialog-backdrop-press")));
        false
    } else {
        outside && super::clicked_backdrop(ctx, output.response.rect, title_bar, popup_was_open)
    };
    let close = if blocked {
        false
    } else if backdrop {
        true
    } else if output.accepted.is_some() {
        super::confirmed(app, ctx, &mut dialog)
    } else {
        output.closed
    };
    if !close && !blocked {
        let frame = ctx.cumulative_frame_nr();
        ctx.data_mut(|data| data.insert_temp(egui::Id::unique(super::BACKDROP_SHOWN), frame));
    }
    app.ui.dialog = (!close).then_some(dialog);
}
