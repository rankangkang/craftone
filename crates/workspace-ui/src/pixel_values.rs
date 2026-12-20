//! Standalone pixel-value strip: format menu, swatch, readout and colour-space line.
use craft::ui::buttons::Button;
use craft::ui::contract::{Props as _, Show as _, ShowContainer as _, Trigger};
use craft::ui::controls::disclosure::DisclosureGlyph;
use craft::ui::menu::{Menu, MenuItem};
use egui::{Align2, Color32, Rect, Sense, Stroke, pos2, vec2};
use lightcraft_workspace_api::{
    PhotoRef,
    pixel_values::{PixelFormat, Readout},
    scopes::ScopeSpaceId,
};

use crate::{
    labels::Labels,
    registry,
    target::{self, Target},
    theme::Tokens,
};

pub const KEYS: &[&str] =
    &["Pixel value format", "Point at the photo", "RGB", "RGB %", "HSL", "HSB", "Lab", "sRGB", "Display P3", "Adobe RGB (1998)", "Rec. 2020"];

pub const HEIGHT: f32 = 30.0;
/// The line under the values that names their colour space when it isn't sRGB.
pub const SPACE_LINE: f32 = 16.0;

pub struct Model<'a> {
    pub photo: PhotoRef,
    pub format: PixelFormat,
    pub chosen_space: ScopeSpaceId,
    pub readout: Option<&'a Readout>,
}

#[derive(Default)]
pub struct Output {
    pub format: Option<PixelFormat>,
}

/// Draw the strip. Sizing and measuring passes paint the same geometry but publish no controls, do
/// not open menus and emit no actions.
pub fn show(ui: &mut egui::Ui, model: &Model<'_>, text: &Labels) -> Output {
    let t = Tokens::get(ui.ctx());
    let w = ui.available_width();
    let named = model.chosen_space != ScopeSpaceId::Srgb || model.readout.is_some_and(|readout| readout.space != ScopeSpaceId::Srgb);
    let (r, _) = ui.allocate_exact_size(vec2(w, HEIGHT + if named { SPACE_LINE } else { 0.0 }), Sense::hover());
    let line = r.top() + HEIGHT / 2.0;
    let p = ui.painter().clone();
    p.rect_filled(r, 0.0, t.field);
    p.line_segment([r.left_top(), r.right_top()], Stroke::new(1.0, t.divider));
    let live = target::live(ui);
    let format = model.format;
    let width = craft::ui::runtime::measure::run(ui.ctx(), || {
        let mut face = Button::new(text.text("Pixel value format").to_owned())
            .painted(text.text(format.label()).to_owned())
            .trailing_icon(DisclosureGlyph::dropdown())
            .id_salt("pixel-format");
        face.measure_in(ui, craft::behavior::Proposal::Ideal).x
    });
    let face_rect = Rect::from_min_size(pos2(r.left() + 8.0, line - 11.0), vec2(width, 22.0));
    let shown = Button::new(text.text("Pixel value format").to_owned())
        .painted(text.text(format.label()).to_owned())
        .trailing_icon(DisclosureGlyph::dropdown())
        .id_salt("pixel-format")
        .show_at(ui, face_rect);
    if live {
        registry::register_response("dropdown:pixelFormat", face_rect, &shown.response);
    }
    let mut output = Output::default();
    if live {
        let mut picked = None;
        Menu::new(text.text("Pixel value format").to_owned()).id_salt("pixel-format-menu").values().opened_by(&shown.response, Trigger::Click).show(
            ui,
            |ui, _| {
                for f in PixelFormat::ALL {
                    let row =
                        MenuItem::new(text.text(f.label()).to_owned()).id_salt(("pixel-format-item", f.label())).entry_checked(f == format).show(ui);
                    if row.ran {
                        picked = Some(f);
                    }
                }
            },
        );
        output.format = picked;
    }
    let x = face_rect.right() + 12.0;
    let spoken = match model.readout {
        Some(readout) => {
            let swatch = Rect::from_center_size(pos2(x + 6.0, line), vec2(12.0, 12.0));
            let [sr, sg, sb] = readout.swatch;
            p.rect_filled(swatch, 2.0, Color32::from_rgb(sr, sg, sb));
            p.rect_stroke(swatch, 2.0, Stroke::new(1.0, t.text_dim), egui::StrokeKind::Outside);
            p.text(pos2(swatch.right() + 8.0, line), Align2::LEFT_CENTER, &readout.values, t.font(12.5), t.text);
            if readout.space != ScopeSpaceId::Srgb {
                let short = text.text(crate::scopes::space_short(readout.space));
                p.text(pos2(x, line + SPACE_LINE), Align2::LEFT_CENTER, short, t.font(12.5), t.text_dim);
            }
            readout.accessible.clone()
        }
        None => {
            let hint = text.text("Point at the photo");
            p.text(pos2(x, line), Align2::LEFT_CENTER, hint, t.font(12.5), t.text_dim);
            hint.to_owned()
        }
    };
    if live {
        let values_rect = Rect::from_min_max(pos2(x, r.top()), r.max);
        let _ = target::target(ui, ("pixelValues", model.photo), values_rect, Target::new(spoken).hover_only());
        registry::register(ui, "pixelValues", values_rect);
    }
    output
}
