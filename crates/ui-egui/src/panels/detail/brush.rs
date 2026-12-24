//! Host adapter for brush-wheel resizing and Alt+Ctrl brush-drag controls.
//!
//! Wheel and drag policy lives in `lightcraft-workspace-ui`; snapshot reads and registered
//! command adaptation live in `lightcraft-workspace-runtime`.

use lightcraft_workspace_api::detail::brush::{BrushKind, Intent};
use lightcraft_workspace_runtime::detail::brush as runtime;
use lightcraft_workspace_ui::detail::brush::{self as ui, Applied, DragView, Host, WheelView};

use super::geometry::{CanvasMap, MapProjection};
use super::host;
use super::{LightcraftApp, RightPanel};
use crate::panels::workspace_text::HostText;
use crate::state::ViewMode;

/// The brush the pointer paints with on the photo: the Remove tool's, or the Masking brush.
fn brush_in_use(app: &LightcraftApp, right: RightPanel) -> bool {
    right == RightPanel::Remove || (right == RightPanel::Masking && app.ui.tool == "brush")
}

fn brush_kind(app: &LightcraftApp, right: RightPanel) -> Option<BrushKind> {
    brush_in_use(app, right).then_some(if right == RightPanel::Remove { BrushKind::Remove } else { BrushKind::Mask })
}

struct WheelHost<'a> {
    app: &'a mut LightcraftApp,
}

impl Host for WheelHost<'_> {
    fn apply(&mut self, intent: &Intent) -> Result<Applied, String> {
        let commands = runtime::commands(self.app.runtime().session(), intent)?;
        let result = host::run_commands(self.app, commands)?;
        Ok(match intent {
            Intent::BeginSpotEdit { .. } => Applied::Interaction(host::interaction_owner(self.app, intent.photo(), &result)),
            Intent::ResizeBrush { kind, size, feather, .. } => {
                self.resize_brush(*kind, *size, *feather);
                Applied::Done
            }
            _ => Applied::Done,
        })
    }
}

impl WheelHost<'_> {
    fn resize_brush(&mut self, kind: BrushKind, size: f64, feather: f64) {
        match kind {
            BrushKind::Remove => {
                self.app.ui.remove_size = size as f32;
                self.app.ui.remove_feather = feather as f32;
            }
            BrushKind::Mask => {
                self.app.ui.brush_size = size as f32;
                self.app.ui.brush_feather = feather as f32;
            }
        }
    }
}

fn brush_settings(app: &LightcraftApp, right: RightPanel) -> (f64, f64) {
    if right == RightPanel::Remove {
        (f64::from(app.ui.remove_size), f64::from(app.ui.remove_feather))
    } else {
        (f64::from(app.ui.brush_size), f64::from(app.ui.brush_feather))
    }
}

/// The mouse wheel over the photo resizes the brush in use for the next stroke and, over a Remove
/// spot, that spot instead.
pub(super) fn brush_wheel(app: &mut LightcraftApp, ui: &mut egui::Ui, resp: &egui::Response, right: RightPanel) {
    let Some(photo) = host::active_photo(app) else { return };
    let Some(id) = app.runtime().active_photo_id() else { return };
    let d = app.runtime().session().develop_of(id).unwrap_or_default();
    let snapshot = runtime::read_from(app.runtime().session(), photo, &d);
    let kind = brush_kind(app, right);
    let (brush_size, brush_feather) = brush_settings(app, right);
    let view = WheelView { snapshot: &snapshot, kind, remove: right == RightPanel::Remove, brush_size, brush_feather };
    let mut host = WheelHost { app };
    ui::brush_wheel(ui, resp, &view, &mut host);
}

/// Every frame, whatever is drawn: end a wheel edit whose loupe is gone or that has paused.
pub(crate) fn settle_wheel_edit(app: &mut LightcraftApp, ctx: &egui::Context) {
    let drawn = app.ui.view == ViewMode::Detail && app.ui.right == RightPanel::Remove && !app.ui.fullscreen;
    let mut host = WheelHost { app };
    ui::settle_wheel_edit(ctx, drawn, &mut host);
}

/// ⌃⌥-drag (or ⌥-right-drag) on the photo resizes and feathers the brush in use.
pub(super) fn brush_drag(app: &mut LightcraftApp, ui: &mut egui::Ui, resp: &egui::Response, right: RightPanel, map: &CanvasMap) -> bool {
    let Some(photo) = host::active_photo(app) else { return false };
    let kind = brush_kind(app, right);
    let remove = right == RightPanel::Remove;
    let (brush_size, brush_feather) = brush_settings(app, right);
    let projection = MapProjection { map };
    let view = DragView {
        photo,
        kind,
        remove,
        fill: app.ui.tool == "fill",
        brush_size,
        brush_feather,
        canvas: app.canvas_rect.unwrap_or(map.rect),
        projection: &projection,
    };
    let mut host = WheelHost { app };
    ui::brush_drag(ui, resp, &view, &mut host, &HostText)
}
