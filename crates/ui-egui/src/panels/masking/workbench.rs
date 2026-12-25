//! Host adapters for the Craftone mask browser: matte textures, action dispatch and P15a
//! adjustment surfaces.
use egui::Rect;
use lightcraft_catalog::PhotoId;
use lightcraft_develop::{Mask, MaskShape};
use lightcraft_workspace_api::masking::RangeUi;
use lightcraft_workspace_ui::masking::{self as view, ComponentHost, MaskingHost};

use super::adapter;
use crate::LightcraftApp;

use lightcraft_pipeline::geometry::Frame;

#[derive(Clone)]
struct Preview {
    frame: Frame,
    mask: Mask,
    texture: egui::TextureHandle,
}

fn preview(
    session: &lightcraft_engine::Session,
    photo: PhotoId,
    frame: &Frame,
    ui: &egui::Ui,
    r: Rect,
    mask_id: u32,
) -> Option<(egui::TextureId, egui::Vec2)> {
    if !ui.is_rect_visible(r) {
        return None;
    }
    let settings = session.develop_of(photo)?;
    let m = settings.masks.iter().find(|mask| mask.id == mask_id)?;
    if m.components.is_empty()
        || m.refine > 0.
        || m.feather > 0.
        || m.edge != 0.
        || !m.components.iter().all(|component| match &component.shape {
            MaskShape::Linear { .. } | MaskShape::Radial { .. } => true,
            MaskShape::Brush { strokes } => !strokes.is_empty() && strokes.iter().all(|stroke| !stroke.auto_mask),
            _ => false,
        })
    {
        return None;
    }
    let id = ui.make_persistent_id("matte");
    let cached = ui.data(|data| data.get_temp::<std::sync::Arc<Preview>>(id));
    let preview = if let Some(cached) = cached.filter(|cached| {
        cached.frame == *frame && cached.mask.invert == m.invert && cached.mask.on_photo == m.on_photo && cached.mask.components == m.components
    }) {
        cached
    } else {
        use lightcraft_raster::{Plane, Rgb32f};
        let (w, h) = frame.fit(88, 62);
        let plane = lightcraft_pipeline::masks::evaluate_one(m, frame, w, h, &Rgb32f::new(w, h), &Plane::new(w, h), 0., None);
        let pixels = plane.data.iter().map(|a| (a * 255.).round() as u8).collect::<Vec<_>>();
        let texture = ui.ctx().load_texture("mask-matte", egui::ColorImage::from_gray([w, h], &pixels), egui::TextureOptions::LINEAR);
        let preview = std::sync::Arc::new(Preview { frame: frame.clone(), mask: m.clone(), texture });
        ui.data_mut(|data| data.insert_temp(id, preview.clone()));
        preview
    };
    Some((preview.texture.id(), preview.texture.size_vec2()))
}

struct HostAdapter<'a> {
    app: &'a mut LightcraftApp,
    photo: PhotoId,
    frame: Option<Frame>,
}

impl ComponentHost for HostAdapter<'_> {
    fn preview_component(&mut self, mask: u32, index: usize, name: &str) {
        self.app.ui.component_preview = self.app.runtime().active_photo_id().map(|photo| (photo, mask, index, name.to_owned()));
    }

    fn hover_mask(&mut self, mask: u32) {
        self.app.ui.mask_hover = self.app.runtime().active_photo_id().map(|photo| (photo, mask));
    }
}

impl MaskingHost for HostAdapter<'_> {
    fn matte_preview(&mut self, ui: &mut egui::Ui, rect: Rect, mask: u32) -> Option<(egui::TextureId, egui::Vec2)> {
        let frame = self.frame.as_ref()?;
        preview(self.app.runtime().session(), self.photo, frame, ui, rect, mask)
    }

    fn pins_extra(&mut self, ui: &mut egui::Ui) {
        crate::panels::right::tool_overlay_options(self.app, ui);
    }
}

/// The workspace mask browser (side pane or full panel), drawn by the independent workspace view.
pub(super) fn browser(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId, side: bool) {
    let Some(stack) = adapter::stack(app, id) else { return };
    let Some(creation) = adapter::creation(app, id, true) else { return };
    let overlay = adapter::overlay(app, id);
    let active_mask = (app.runtime().active_photo_id() == Some(id)).then_some(app.runtime().session().active_mask).flatten();
    let adjustments = active_mask.and_then(|mask| adapter::adjustments(app, id, Some(mask)));
    let radial = adjustments.clone();
    let brush_active = app.ui.tool == "brush";
    let brush = brush_active.then(|| adapter::brush(app, id)).flatten();
    let focused = super::focused(app);
    let workspace = app.ui.presentation().workspace_controls;
    let range = RangeUi {
        color_picking: app.ui.tool == "colorRange",
        luminance_map: app.ui.mask_overlay && app.ui.mask_overlay_mode == "colorOnBw",
        depth_map: false,
        workspace,
    };
    let parts = lightcraft_workspace_runtime::masking::person_parts();
    let text = adapter::words(ui.ctx());
    let frame =
        app.runtime().session().develop_of(id).and_then(|develop| {
            app.runtime().session().catalog.photo(id).map(|photo| {
                Frame::with_lens(photo.width.max(1) as usize, photo.height.max(1) as usize, &develop, true, photo.embedded_lens.as_deref())
            })
        });
    let people_model = {
        let (runtime, caches) = app.split_runtime_caches();
        caches.masking.read_people(runtime.session())
    };
    let people_textures = super::people::texture_ids(app, ui);
    let highlight_data = super::highlights::data(app, ui);
    let highlight_view = highlight_data.as_ref().map(super::highlights::view);
    let mut describe = super::take_draft(app);
    let mut renaming_mask = app.ui.renaming_mask.take();
    let mut renaming_component = app.ui.renaming_component.take();
    let mut host = HostAdapter { app, photo: id, frame };
    let out = view::workbench_browser(
        ui,
        view::WorkbenchBrowser {
            stack: &stack,
            creation: &creation,
            adjustments: adjustments.as_deref(),
            radial: radial.as_deref(),
            overlay: overlay.as_deref(),
            brush: brush.as_deref(),
            parts: &parts,
            side,
            workspace,
            range,
            focused,
            brush_active,
            renaming_mask: &mut renaming_mask,
            renaming_component: &mut renaming_component,
            describe: &mut describe,
            people: people_model.as_deref().map(|model| (model, people_textures.as_slice())),
            highlight: highlight_view,
            host: &mut host,
        },
        &text,
    );
    super::put_draft(app, describe);
    app.ui.renaming_mask = renaming_mask;
    app.ui.renaming_component = renaming_component;
    super::highlights::finish_view(ui.ctx(), out.highlight);
    adapter::note_focus(ui.ctx(), out.focus);
    adapter::apply_stack(app, ui.ctx(), out.stack);
    adapter::apply_create(app, ui.ctx(), out.create);
    adapter::apply_overlay(app, ui.ctx(), out.overlay);
    adapter::apply_adjustments(app, ui.ctx(), out.adjustments);
    adapter::apply_brush(app, ui.ctx(), out.brush);
}

/// The P15a workbench title: mask header or the disabled grouped preview when no mask is selected.
pub(super) fn title(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId) {
    let active_mask = (app.runtime().active_photo_id() == Some(id)).then_some(app.runtime().session().active_mask).flatten();
    let Some(model) = adapter::adjustments(app, id, active_mask) else { return };
    let text = adapter::words(ui.ctx());
    let header = view::workbench_header(ui, &model.header, &text);
    super::show_adjustments(app, ui, view::Emitted { actions: header.actions, focus: Vec::new() });
    if !header.empty {
        return;
    }
    let Some(empty) = adapter::adjustments(app, id, None) else { return };
    ui.add_enabled_ui(false, |ui| {
        let text = adapter::words(ui.ctx());
        let ctx = ui.ctx().clone();
        let options = crate::widgets::text_field::options(&ctx);
        let workspace = app.ui.presentation().workspace_controls;
        let mut nudge = |ui: &mut egui::Ui, control: &str, enabled: bool, input: &mut lightcraft_workspace_api::edit::Input| {
            crate::widgets::take_workspace_nudge(ui, control, enabled, input);
        };
        let empty_mask = Mask::default();
        let shown = {
            let mut light = |ui: &mut egui::Ui| crate::panels::edit::mask_light(app, ui, &empty_mask);
            view::workbench_sections(ui, &empty, &text, options, workspace, &mut nudge, &mut light)
        };
        super::show_adjustments(app, ui, shown);
    });
}
