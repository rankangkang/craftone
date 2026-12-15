//! The second window (Window ▸ Second Window): the active photo, fitted, in its own window —
//! for a second display while the main window shows the grid or the tools.

use egui::Color32;
use lightcraft_workspace_ui::slides;

use crate::LightcraftApp;

/// Show the optional second window: an immediate viewport titled "LightCraft — Second Window"
/// whose body draws the active photo fitted. Closing a real window turns the option off;
/// embedded web and headless hosts get a floating window instead.
pub fn show(app: &mut LightcraftApp, ctx: &egui::Context) {
    if !app.ui.second_window {
        return;
    }
    let vid = egui::ViewportId::from_hash_of("lightcraft-second-window");
    let builder = egui::ViewportBuilder::default().with_title(crate::i18n::tr("Craftone — Second Window")).with_inner_size([960.0, 640.0]);
    ctx.show_viewport_immediate(vid, builder, |ui, class| {
        // 0.37 passes the viewport's root `Ui` (not a `Context`). Do not enter `root_ui` from it.
        // (without native windows — web, headless — egui wraps this in a floating window)
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(Color32::BLACK)).show(ui, |ui| body(app, ui));
        if class != egui::ViewportClass::EmbeddedWindow && ui.ctx().input(|i| i.viewport().close_requested()) {
            app.ui.second_window = false;
        }
    });
}

/// Draw the second window's content: register `view:secondWindow`, request a loupe render sized
/// for the window (each edge clamped to 64 through the texture-side limit) and paint the active
/// photo fitted, or "No photo selected".
fn body(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let area = ui.available_rect_before_wrap();
    crate::widgets::register(ui, "view:secondWindow", area);
    ui.allocate_rect(area, egui::Sense::hover());
    let Some(photo) = app.active_photo_ref() else {
        slides::secondary(ui, area, Some(crate::i18n::tr("No photo selected")), None);
        return;
    };
    let ppp = ui.ctx().pixels_per_point();
    let size = slides::secondary_size(area, ppp, super::detail::texture_side(ui.ctx()));
    let tex = app.secondary_texture(photo, size, [area.width() * ppp, area.height() * ppp]);
    slides::secondary(ui, area, None, tex);
}
