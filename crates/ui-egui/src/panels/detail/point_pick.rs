//! Host adapter for the pickers that choose one point on the photo (White Balance, Channel Mixer
//! Neutral, Point Color, negative Film Base and Gray Point). Coordinate mapping, the keyboard
//! cursor and its intents live in `lightcraft-workspace-ui`; validation and command parameters
//! live in `lightcraft-workspace-runtime`.

use egui::{Id, Pos2, Rect};
use lightcraft_workspace_api::{
    PhotoRef,
    detail::{
        Point,
        point_pick::{Intent, Picker},
    },
};
use lightcraft_workspace_runtime::detail::point_pick as runtime;
use lightcraft_workspace_ui::detail::point_pick::{self as ui, FocusHost, KeyInput, Keys};

use super::geometry::MapProjection;
use super::{CanvasMap, LightcraftApp};
use crate::panels::workspace_text::HostText;

pub(super) use lightcraft_workspace_ui::detail::point_pick::is_picker;

struct HostKeys;

impl Keys for HostKeys {
    fn id(&self, key: &str) -> Id {
        crate::canvas_keys::id(key)
    }

    fn position_text(&self, x: f64, y: f64) -> String {
        crate::canvas_keys::position_text(x, y)
    }

    fn read(&mut self, ui: &egui::Ui, key: &str) -> KeyInput {
        let keys = crate::canvas_keys::read_keys(ui, key);
        KeyInput { delta: keys.delta, activated: keys.activated }
    }

    fn show(&mut self, ui: &mut egui::Ui, key: &str, name: &str, value: String, at: Pos2) {
        crate::canvas_keys::show(ui, key, name, value, at);
    }
}

struct HostFocus<'a>(&'a LightcraftApp);

impl FocusHost for HostFocus<'_> {
    fn button_id(&self, picker: Picker) -> Option<Id> {
        crate::control::widget_hit(self.0, picker.button_id()).map(|hit| hit.id)
    }

    fn request_focus(&self, ctx: &egui::Context, id: Id) {
        crate::text_field::focus_id(ctx, id);
    }
}

fn active_photo(app: &LightcraftApp) -> Option<PhotoRef> {
    Some(PhotoRef { library: app.runtime().library_generation(), id: app.runtime().active_photo_id()?.0 })
}

/// The keyboard cursor of the armed picker on the visible photo.
pub(super) fn cursor(app: &mut LightcraftApp, ui: &mut egui::Ui, map: &CanvasMap, visible: Rect) {
    let Some(picker) = Picker::from_tool(&app.ui.tool) else { return };
    let Some(photo) = active_photo(app) else { return };
    let projection = MapProjection { map };
    let mut keys = HostKeys;
    let Some(intent) = ui::cursor(ui, photo, picker, &projection, visible, &mut keys, &HostText) else {
        return;
    };
    match intent {
        Intent::Confirm { photo, picker, point } => pick_at_point(app, ui, photo, picker, point),
        Intent::Move { .. } => {
            let _ = runtime::commands(app.runtime().session(), &intent);
        }
        Intent::Cancel { .. } => {
            let _ = runtime::commands(app.runtime().session(), &intent);
            app.ui.tool.clear();
        }
    }
}

/// Forget the picker cursor's focus when another tool's overlay takes over the canvas.
pub(super) fn forget_focus(ui: &egui::Ui) {
    ui::forget_focus(ui);
}

/// Put focus back on the button that armed the picker once it ends.
pub(super) fn restore_focus(app: &LightcraftApp, ui: &egui::Ui) {
    ui::restore_focus(ui, &HostFocus(app));
}

/// Pick at the screen point `q` of the photo, as a click there does, and end the tool unless the
/// Channel Mixer picker is to stay armed for another try.
pub(super) fn pick_at(app: &mut LightcraftApp, ui: &egui::Ui, map: &CanvasMap, q: Pos2) {
    let Some(picker) = Picker::from_tool(&app.ui.tool) else { return };
    let Some(photo) = active_photo(app) else { return };
    let projection = MapProjection { map };
    let point = ui::sample_point(picker, &projection, q);
    pick_at_point(app, ui, photo, picker, point);
}

fn pick_at_point(app: &mut LightcraftApp, ui: &egui::Ui, photo: PhotoRef, picker: Picker, point: Point) {
    let intent = Intent::Confirm { photo, picker, point };
    let commands = match runtime::commands(app.runtime().session(), &intent) {
        Ok(commands) => commands,
        Err(error) => {
            app.toast_error(ui.ctx(), error);
            app.ui.tool.clear();
            return;
        }
    };
    if picker == Picker::MixerNeutral {
        let mut pick_again = false;
        for (id, params) in commands {
            match app.run_typed(id, params) {
                Ok(result) => {
                    let darker = runtime::mixer_darker(&result);
                    if darker >= 0.05 {
                        app.toast(
                            ui.ctx(),
                            crate::i18n::tr_format!("Darker by {ev:.1} EV to fit the mix in range: raise Exposure if needed", ev = darker),
                        );
                    }
                }
                Err(error) => {
                    if error.kind == lightcraft_engine::ErrorKind::BadParams {
                        if runtime::mixer_impossible(&error.message) {
                            app.toast_error(
                                ui.ctx(),
                                crate::i18n::tr(
                                    "The Channel Mixer's current mix can't be made neutral at any spot: change or reset the mixer, then pick again",
                                ),
                            );
                        } else {
                            app.toast_error(ui.ctx(), crate::i18n::tr("This spot can't be made neutral: pick a brighter, less saturated area"));
                            pick_again = true;
                        }
                    } else {
                        app.toast_error(ui.ctx(), error.message);
                    }
                }
            }
        }
        if !pick_again {
            app.ui.tool.clear();
        }
        return;
    }
    for (id, params) in commands {
        match app.run(id, params) {
            Ok(result) => {
                if picker == Picker::PointColor {
                    app.ui.point_color = runtime::point_color_index(&result);
                }
            }
            Err(error) => app.toast_error(ui.ctx(), error),
        }
    }
    app.ui.tool.clear();
}
