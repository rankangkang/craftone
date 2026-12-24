//! Paired preview geometry, linked gestures, decisions and review controls.
use crate::{Palette, bar::Key};
use egui::{Rect, Response, Stroke, Ui, pos2, vec2};
use lightcraft_workspace_api::{Flag, Photo, PhotoRef, ReviewAction as Action};

pub fn stack_controls(ui: &mut Ui, labels: [&str; 3], previous: bool, next: bool) -> Option<Action> {
    let mut action = None;
    ui.horizontal_wrapped(|ui| {
        for (label, (cmd, enabled)) in
            labels.into_iter().zip([(Action::PreviousStack, previous), (Action::NextStack, next), (Action::FinishStack, true)])
        {
            if ui.add_enabled(enabled, egui::Button::new(label)).clicked() && !ui.is_sizing_pass() {
                action = Some(cmd);
            }
        }
    });
    action
}

pub struct Toolbar<'a> {
    pub labels: [&'a str; 4],
    pub scoped: bool,
    pub linked: bool,
    pub fit: bool,
    pub actual: bool,
    pub position: Option<String>,
    pub name: Option<&'a str>,
}
pub fn toolbar(ui: &mut Ui, t: &Palette, m: Toolbar<'_>) -> (Vec<(Action, Response)>, Option<Response>) {
    let mut buttons = Vec::with_capacity(4);
    ui.spacing_mut().item_spacing.x = 4.;
    let narrow = ui.available_width() < 510.;
    let mut key = |ui: &mut Ui, i: usize, cmd, selected, width| {
        let key = Key { icon: false, selected: Some(selected), enabled: true, primary: false, width: narrow.then_some(width) };
        buttons.push((cmd, key.show(ui, t, m.labels[i], None, None).response));
    };
    key(ui, 0, Action::Scope, m.scoped, 112.);
    if let Some(position) = m.position
        && ui.available_width() > 390.
    {
        let r = ui.label(position);
        ui.ctx().accesskit_node_builder(r.id, |node| node.set_live(egui::accesskit::Live::Polite));
    }
    let title = ui
        .with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            key(ui, 1, Action::ActualSize, m.actual, 60.);
            key(ui, 2, Action::Fit, m.fit, 52.);
            key(ui, 3, Action::Link, m.linked, 96.);
            let name = m.name.filter(|_| ui.available_width() > 130.)?;
            let label = crate::one_line(ui.painter(), name, t.semibold(12.), t.ink, ui.available_width() - 12.);
            Some(ui.label(label).on_hover_text(name))
        })
        .inner;
    (buttons, title)
}

pub fn panes(canvas: Rect, top_bottom: bool) -> [Rect; 2] {
    let area = canvas.shrink(18.);
    if top_bottom {
        let half = ((area.height() - 16.) / 2.).max(0.);
        [
            Rect::from_min_size(area.min, vec2(area.width(), half)),
            Rect::from_min_size(pos2(area.left(), area.bottom() - half), vec2(area.width(), half)),
        ]
    } else {
        let half = ((area.width() - 16.) / 2.).max(0.);
        [
            Rect::from_min_size(area.min, vec2(half, area.height())),
            Rect::from_min_size(pos2(area.right() - half, area.top()), vec2(half, area.height())),
        ]
    }
}
pub fn divider(ui: &Ui, canvas: Rect, color: egui::Color32, top_bottom: bool) {
    let area = canvas.shrink(18.);
    let (a, b) = if top_bottom {
        (pos2(area.left(), area.center().y), pos2(area.right(), area.center().y))
    } else {
        (pos2(area.center().x, area.top()), pos2(area.center().x, area.bottom()))
    };
    ui.painter().line_segment([a, b], Stroke::new(1., color));
}

pub fn activate(clicked: bool, photo: PhotoRef) -> Option<Action> {
    clicked.then_some(Action::Activate(photo))
}

/// A pane can be panned independently. A linked gesture preserves each
/// pane's existing offset and updates only the shared centre.
#[derive(Clone, Copy)]
pub struct Transform<Z> {
    pub pan: (f32, f32),
    pub zoom: Z,
}
impl<Z: Copy + PartialEq> Transform<Z> {
    pub fn pane(self, offset: (f32, f32), zoom: Option<Z>) -> Self {
        Self { pan: (self.pan.0 + offset.0, self.pan.1 + offset.1), zoom: zoom.unwrap_or(self.zoom) }
    }
    pub fn finish(self, mut current: Self, offset: &mut (f32, f32), zoom: &mut Option<Z>, unlocked: bool) -> Self {
        if unlocked {
            *offset = (current.pan.0 - self.pan.0, current.pan.1 - self.pan.1);
            if current.zoom != zoom.unwrap_or(self.zoom) {
                *zoom = Some(current.zoom);
            }
            self
        } else {
            current.pan = (current.pan.0 - offset.0, current.pan.1 - offset.1);
            current
        }
    }
}

pub struct Caption {
    pub stars: [Option<(Rect, bool)>; 5],
    pub flag: Option<(Rect, Flag)>,
    pub label: Option<Rect>,
}
pub fn caption(ui: &Ui, t: &Palette, photo: Photo<'_>, label: &str, area: Rect, img: Rect, display: Rect) -> Caption {
    let active = photo.active;
    let caption_h = crate::survey::CAPTION_H;
    let img_area = Rect::from_min_max(area.min, pos2(area.right(), area.bottom() - caption_h));
    // caption: label · file name · stars · flag · colour label
    // caption right under the image (at the bottom when zoomed in)
    let cap_top = (display.bottom() + 2.0).min(img_area.bottom());
    let cap = Rect::from_min_max(pos2(img.left().max(area.left()), cap_top), pos2(area.right(), cap_top + caption_h));
    let pt = ui.painter();
    let mut x = cap.left() + 4.0;
    if !label.is_empty() {
        let g = pt.layout_no_wrap(label.to_string(), t.semibold(12.0), if active { t.text } else { t.text_label });
        pt.galley(pos2(x, cap.center().y - g.size().y / 2.0), g.clone(), t.text);
        x += g.size().x + 10.0;
    }
    let name = photo.copy.map(|c| format!("{} ({c})", photo.name)).unwrap_or_else(|| photo.name.to_owned());
    let g = pt.layout_no_wrap(name, t.font(11.5), t.text_dim);
    let name_w = g.size().x;
    if x + name_w + 110.0 < cap.right() {
        pt.galley(pos2(x, cap.center().y - g.size().y / 2.0), g, t.text_dim);
        x += name_w + 10.0;
    }
    let stars = std::array::from_fn(|i| {
        let r = Rect::from_min_size(pos2(x + i as f32 * 13., cap.center().y - 6.), vec2(12., 12.));
        (r.right() < cap.right()).then_some((r, i < usize::from(photo.marks.rating)))
    });
    x += 5.0 * 13.0 + 4.0;
    let fr = Rect::from_min_size(pos2(x, cap.center().y - 7.0), vec2(14.0, 14.0));
    let lr = Rect::from_min_size(pos2(fr.right() + 6.0, cap.center().y - 5.0), vec2(10.0, 10.0));
    let flag = (photo.marks.flag != Flag::None && fr.right() < cap.right()).then_some((fr, photo.marks.flag));
    let label = (photo.marks.label.is_some() && lr.right() < cap.right()).then_some(lr);
    Caption { stars, flag, label }
}
