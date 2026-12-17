//! The second window (Window ▸ Second Window): a selected, previewed or locked photo, fitted, in its own window —
//! for a second display while the main window shows the grid or the tools.

use lightcraft_workspace_ui::slides;

use crate::LightcraftApp;
use crate::i18n::tr;
use crate::state::SecondFollow;
use lightcraft_catalog::PhotoId;
use serde_json::{Value, json};

/// Prefer a pointed-at cell over a keyboard-focused one, independent of paint order.
pub(crate) fn thumbnail(app: &mut LightcraftApp, id: PhotoId, response: &egui::Response) {
    if app.ui.second_window
        && app.ui.second_follow == SecondFollow::Live
        && (response.hovered() || (response.has_focus() && app.ui.second_hover.is_none()))
    {
        app.ui.second_hover = Some(id);
    }
}

fn target(app: &LightcraftApp) -> Option<PhotoId> {
    match app.ui.second_follow {
        SecondFollow::Normal => app.active_photo_id(),
        SecondFollow::Live => app.ui.second_hover.or_else(|| app.active_photo_id()),
        SecondFollow::Locked(id) => super::compare::live(app, id).then_some(id),
    }
    .filter(|&id| app.photo_exists(id))
}

const MODES: [(&str, &str); 3] = [("Normal", "normal"), ("Live", "live"), ("Locked", "locked")];

fn choice(mode: SecondFollow) -> usize {
    match mode {
        SecondFollow::Normal => 0,
        SecondFollow::Live => 1,
        SecondFollow::Locked(_) => 2,
    }
}

pub(crate) fn inspect(app: &LightcraftApp) -> Value {
    json!({"show": app.ui.second_window, "mode": MODES[choice(app.ui.second_follow)].1, "id": target(app)})
}

pub(crate) fn configure(app: &mut LightcraftApp, p: &Value, show: Option<bool>) -> Result<Value, String> {
    let mode = p.get("mode").filter(|v| !v.is_null());
    let reference = p.get("id").filter(|v| !v.is_null());
    if reference.is_some() && mode.and_then(Value::as_str) != Some("locked") {
        return Err("view.secondWindow: id requires locked mode".into());
    }
    if let Some(mode) = mode {
        app.ui.second_follow = match mode.as_str() {
            Some("normal") => SecondFollow::Normal,
            Some("live") => SecondFollow::Live,
            Some("locked") => {
                let id = match reference {
                    Some(value) => value.as_u64().map(PhotoId),
                    None => app.active_photo_id(),
                };
                let Some(id) = id.filter(|&id| super::compare::live(app, id)) else {
                    return Err(tr("Select a photo to lock in the second window").to_string());
                };
                SecondFollow::Locked(id)
            }
            _ => return Err("view.secondWindow: mode must be normal, live or locked".into()),
        };
    }
    app.ui.second_window = show.unwrap_or(mode.is_some() || !app.ui.second_window);
    Ok(inspect(app))
}

/// Show the optional second window: an immediate viewport titled "LightCraft — Second Window"
/// whose body draws the chosen photo fitted. Closing a real window turns the option off;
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
        let t = crate::theme::Tokens::get(ui.ctx());
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(t.chrome)).show(ui, |ui| body(app, ui));
        if class != egui::ViewportClass::EmbeddedWindow && ui.ctx().input(|i| i.viewport().close_requested()) {
            app.ui.second_window = false;
        }
    });
}

/// Draw the second window's content: register `view:secondWindow`, request a loupe render sized
/// for the window and fit the chosen photo to it.
fn body(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let t = crate::theme::Tokens::get(ui.ctx());
    let width = ui.available_width() / MODES.len() as f32;
    let fits = MODES.iter().all(|(label, _)| {
        let text = ui.painter().layout_no_wrap(tr(label).to_string(), t.semibold(11.5), t.text);
        text.size().x + ui.spacing().button_padding.x * 2.0 <= width
    });
    let per_row = if fits { MODES.len() } else { 1 };
    if let Some(i) = crate::widgets::segmented(ui, "secondFollow", &MODES, Some(choice(app.ui.second_follow)), per_row)
        && let Err(e) = app.run("view.secondWindow", json!({"mode":MODES[i].1}))
    {
        app.toast(ui.ctx(), e);
    }
    let photo = target(app);
    let status = match (app.ui.second_follow, photo.and_then(|id| app.photo_file_name(id))) {
        (SecondFollow::Normal, Some(name)) => crate::i18n::tr_format!("Selected photo · {}", name),
        (SecondFollow::Live, Some(name)) => crate::i18n::tr_format!("Live preview · {}", name),
        (SecondFollow::Locked(_), Some(name)) => crate::i18n::tr_format!("Locked photo · {}", name),
        (SecondFollow::Locked(_), None) => tr("Locked photo unavailable").to_string(),
        _ => tr("No photo selected").to_string(),
    };
    let label = ui.add(egui::Label::new(&status).truncate());
    crate::widgets::announce_live(&label);
    let area = ui.available_rect_before_wrap();
    if !area.is_positive() {
        return;
    }
    crate::widgets::register(ui, "view:secondWindow", area);
    let response = ui.allocate_rect(area, egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &status));
    ui.painter().rect_filled(area, 0.0, t.canvas);
    let Some(id) = photo else {
        slides::secondary(ui, area, Some(tr("No photo selected")), None);
        return;
    };
    let photo = app.photo_ref(id);
    let ppp = ui.ctx().pixels_per_point();
    let size = slides::secondary_size(area, ppp, super::detail::texture_side(ui.ctx()));
    let tex = app.secondary_texture(photo, size, [area.width() * ppp, area.height() * ppp]);
    slides::secondary(ui, area, None, tex);
}
