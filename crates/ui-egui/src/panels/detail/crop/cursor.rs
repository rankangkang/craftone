//! Request the crop rotation pointer from the runtime that owns the window cursor.

pub(super) fn request(ctx: &egui::Context, turn: f32) -> Option<egui::CursorIcon> {
    lightcraft_workspace_ui::detail::crop::cursor::request(ctx, turn)
}

#[cfg(test)]
mod tests {
    use super::*;
    use craft::host::target::{Backend, Os, Runtime, ShellInfo};
    use egui::{Context, CursorIcon, ViewportId};
    use std::sync::Arc;

    fn context(shell: ShellInfo) -> Context {
        let ctx = Context::default();
        let spec = craft::ui::InstallSpec::new(shell, Arc::new(craft::window::system::NoWindows));
        assert!(craft::ui::install(&ctx, spec).is_ok());
        ctx
    }

    fn frame(ctx: &Context, scale: f32, turn: Option<f32>) -> egui::PlatformOutput {
        let mut input = egui::RawInput::default();
        input.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(scale);
        input.events.push(egui::Event::PointerMoved(egui::pos2(120.0, 80.0)));
        let mut out = ctx.run_ui(input, |ui| {
            let icon = turn.map_or(CursorIcon::Move, |t| request(ui.ctx(), t).unwrap_or(CursorIcon::None));
            ui.ctx().set_cursor_icon(icon);
        });
        out.textures_delta.clear();
        out.platform_output
    }

    #[test]
    fn rotation_uses_one_bitmap_across_the_angle_wrap() {
        let ctx = context(ShellInfo::default().runtime(Runtime::Native).backend(Backend::X11));
        let pi = std::f32::consts::PI;
        let a = frame(&ctx, 1.0, Some(1.5 * pi - 0.001));
        let b = frame(&ctx, 1.0, Some(-0.5 * pi + 0.001));
        assert!(a.cursor_image.zip(b.cursor_image).is_some_and(|(a, b)| Arc::ptr_eq(&a.rgba, &b.rgba)));
        let moved = frame(&ctx, 1.0, None);
        assert!(moved.cursor_image.is_none());
        assert_eq!(moved.cursor_icon, CursorIcon::Move);
    }

    #[test]
    fn rotation_leaves_the_arrow_to_the_frame_when_the_window_cannot_place_a_bitmap() {
        let native = ShellInfo::default().os(Os::Linux).runtime(Runtime::Native);
        let ctx = context(native.clone().backend(Backend::Wayland));
        assert!(frame(&ctx, 1.0, Some(0.0)).cursor_image.is_some());
        for scale in [1.25, 2.0] {
            let fallback = frame(&ctx, scale, Some(0.0));
            assert!(fallback.cursor_image.is_none());
            assert_eq!(fallback.cursor_icon, CursorIcon::None);
        }
        assert!(frame(&ctx, 1.0, Some(0.0)).cursor_image.is_some());
        let web = frame(&context(native.runtime(Runtime::Web)), 1.0, Some(0.0));
        assert!(web.cursor_image.is_none());
        assert_eq!(web.cursor_icon, CursorIcon::None);
    }
}
