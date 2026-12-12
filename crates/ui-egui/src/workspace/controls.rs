use egui::{Id, Rect, Ui, pos2, vec2};

use crate::LightcraftApp;
use crate::theme::Tokens;

fn photo_key() -> Id {
    Id::unique("workspace-parameter-owner")
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Owner {
    library: u64,
    photo: Option<lightcraft_catalog::PhotoId>,
    mask: Option<u32>,
    mode: super::Mode,
}

pub(crate) fn set_photo(app: &LightcraftApp, ctx: &egui::Context) {
    let owner = super::mode(&app.ui).map(|mode| Owner {
        library: app.session.library_generation(),
        photo: app.session.active(),
        mask: app.session.active_mask,
        mode,
    });
    ctx.data_mut(|d| {
        let prior = d.get_temp::<(Option<Owner>, u64)>(photo_key()).unwrap_or_default();
        if prior.0 != owner {
            d.insert_temp(photo_key(), (owner, prior.1.wrapping_add(1)));
        }
    });
}

pub(crate) fn in_workspace(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<(Option<Owner>, u64)>(photo_key())).is_some_and(|(owner, _)| owner.is_some())
}

/// Use one control implementation for focus, scrubbing, keyboard entry and undo.
/// The owner generation prevents a draft or held drag crossing a photo change.
pub(crate) fn parameter_row(ui: &mut Ui, t: &Tokens, label: &str, control: &str) -> (Rect, Rect, Rect, Rect, Id) {
    let owner = ui.data(|d| d.get_temp::<(Option<Owner>, u64)>(photo_key())).unwrap_or_default();
    let w = ui.available_width();
    let base = ui.scope_id().with(control);
    let id = if owner.0.is_some() { base.with(owner.1) } else { base };
    let label_width = (w * 0.25).clamp(68., 94.);
    let inline = owner.0.is_some()
        && w - label_width - 98.0 >= 76.0
        && ui.painter().layout_no_wrap(label.into(), t.font(12.5), t.text_label).size().x <= label_width;
    let height = if inline {
        if ui.ctx().content_rect().height() >= 860. { 32. } else { 28. }
    } else if owner.0.is_some() {
        t.slider_row_h.max(46.)
    } else {
        t.slider_row_h
    };
    let (row, _) = ui.allocate_exact_size(vec2(w, height), egui::Sense::hover());
    if inline {
        let cy = row.center().y;
        let label = Rect::from_min_size(pos2(row.left() + 12.0, cy - 10.0), vec2(label_width, 20.0));
        let value = Rect::from_min_size(pos2(row.right() - 86.0, cy - 10.0), vec2(58.0, 20.0));
        let track = Rect::from_min_max(pos2(label.right() + 10.0, cy - 12.0), pos2(value.left() - 10.0, cy + 12.0));
        return (row, label, track, value, id);
    }
    let label = Rect::from_min_size(pos2(row.left() + 24.0, row.top() + 4.0), vec2((w - 46.0).max(1.0), 18.0));
    let track = Rect::from_min_max(pos2(label.left(), row.top() + 22.0), pos2(label.right(), row.top() + 40.0));
    let value = Rect::from_min_max(pos2(label.right() - 64.0, label.top()), label.max);
    let label = if owner.0.is_some() { Rect::from_min_max(label.min, pos2((value.left() - 4.).max(label.left()), label.bottom())) } else { label };
    (row, label, track, value, id)
}
