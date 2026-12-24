//! Conversions between engine-free layout rectangles and egui rectangles.

pub(crate) fn to_egui(rect: lightcraft_workspace_api::geometry::Rect) -> egui::Rect {
    egui::Rect::from_min_max(egui::pos2(rect.min_x, rect.min_y), egui::pos2(rect.max_x, rect.max_y))
}

pub(crate) fn from_egui(rect: egui::Rect) -> lightcraft_workspace_api::geometry::Rect {
    lightcraft_workspace_api::geometry::Rect::new(rect.min.x, rect.min.y, rect.max.x, rect.max.y)
}
