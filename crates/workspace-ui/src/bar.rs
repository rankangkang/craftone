//! Window controls and the shared workspace command key.
use crate::{Palette, edges, material};
use egui::{Align, Layout, Rect, Response, Ui, vec2};

pub struct Key {
    pub icon: bool,
    pub selected: Option<bool>,
    pub enabled: bool,
    pub primary: bool,
    pub width: Option<f32>,
}

pub struct Shown {
    pub response: Response,
    pub glyph: Option<(Rect, egui::Color32)>,
}

impl Key {
    pub fn show(self, ui: &mut Ui, t: &Palette, label: &str, compact: Option<&str>, segment: Option<usize>) -> Shown {
        if let (Some(w), Some(active), Some(i)) = (self.width, self.selected, segment)
            && w >= 44.
        {
            let enabled = self.enabled;
            let (_, resp) = ui.allocate_exact_size(vec2(w, 25.), if enabled { egui::Sense::click() } else { egui::Sense::hover() });
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, active, label));
            material::segment(ui, t, &resp, label, active, material::Join::at(i, 2));
            return Shown { response: resp, glyph: None };
        }
        let mut glyph = None;
        let on = self.selected == Some(true);
        let ink = if !self.enabled {
            t.text_disabled
        } else if self.primary {
            material::primary_ink()
        } else if on {
            t.text
        } else {
            t.text_label
        };
        let font = if on || self.primary || self.selected.is_some() { t.semibold(12.) } else { t.font(12.) };
        let limit = self.width.unwrap_or(f32::INFINITY);
        let pad = if self.selected.is_some() && !self.icon && limit < 78. { 24. } else { 8. };
        let fit = |name: &str| crate::one_line(ui.painter(), name, font.clone(), ink, (limit - pad).max(1.));
        let mut galley = fit(label);
        let elided = galley.elided;
        // Use the shorter wording only if the full translation actually overflows.
        // Keep the full action on hover and identify it to screen readers.
        let mut description = None;
        if elided && let Some(short) = compact {
            let alternate = fit(short);
            if !alternate.elided {
                galley = alternate;
                if !label.starts_with(short) {
                    description = Some(format!("{short} · {label}"));
                }
            }
        }
        let spoken = description.as_deref().unwrap_or(label);
        let led = self.selected.is_some() && !self.icon && self.width.is_none_or(|w| w < 78.);
        let natural = galley.size().x
            + if self.icon {
                40.
            } else if led {
                34.
            } else {
                22.
            };
        let width = self.width.unwrap_or(natural.max(46.));
        let (r, response) = ui.allocate_exact_size(vec2(width, 28.), if self.enabled { egui::Sense::click() } else { egui::Sense::hover() });
        response.widget_info(|| match self.selected {
            Some(v) => egui::WidgetInfo::selected(egui::Role::Button, self.enabled, v, spoken),
            None => egui::WidgetInfo::labeled(egui::Role::Button, self.enabled, spoken),
        });
        let down = response.is_pointer_button_down_on();
        let fill = if self.primary {
            material::primary_face()
        } else if on || down {
            t.tool_active
        } else if !self.enabled {
            t.chrome
        } else {
            t.button
        };
        let fill = if response.hovered() && self.enabled { fill.lerp_to_gamma(t.text, 0.055) } else { fill };
        let p = ui.painter();
        p.add(material::key_face(r, fill, t.divider, down || on));
        let mut center = r.center() - vec2(0., if down || on { 0. } else { 0.5 });
        let icon_only = self.icon && width < natural - 10.;
        if self.icon {
            let at = if icon_only { center } else { center - vec2(galley.size().x / 2. + 3., 0.) };
            glyph = Some((Rect::from_center_size(at, vec2(15., 15.)), if on { t.accent } else { ink }));
            center.x += 10.;
        } else if led {
            material::lamp(ui, t, center - vec2(galley.size().x / 2. + 2., 0.), on);
            center.x += 6.;
        }
        if !icon_only {
            p.with_clip_rect(r.shrink(2.)).galley(center - galley.size() / 2., galley, ink);
        }
        material::key_edges(ui, t, &response, on && !led);
        let response = if icon_only || elided { response.on_hover_text(label) } else { response };
        Shown { response, glyph }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Library,
    Develop,
    Export,
    Panels,
    Done,
    Import,
}

pub struct Title<'a> {
    pub library: bool,
    pub has_photo: bool,
    pub arranging: bool,
    pub library_label: &'a str,
    pub develop_label: &'a str,
    pub export_label: &'a str,
    pub panels_label: &'a str,
    pub done_label: &'a str,
}
pub fn title(ui: &mut Ui, t: &Palette, model: Title<'_>) -> (Ui, Vec<(Action, Shown)>) {
    let rect = ui.max_rect();
    let mut end = ui.new_child(egui::UiBuilder::new().id_salt("workspace-actions").max_rect(rect).layout(Layout::right_to_left(Align::Center)));
    end.spacing_mut().item_spacing.x = 0.;
    let center = ui.ctx().content_rect().center().x;
    let mut size = [model.library_label, model.develop_label]
        .into_iter()
        .map(|text| ui.painter().layout_no_wrap(text.to_string(), t.semibold(12.), t.text).size().x.ceil() + 28.)
        .fold(64f32, f32::max);
    let mut export = (ui.painter().layout_no_wrap(model.export_label.to_string(), t.semibold(12.), t.text).size().x + 44.).max(74.);
    let available = rect.right() - center - 36.;
    if 2. * size + export + 50. > available {
        size = 34.;
        export = 34.;
    }
    let mut outputs = Vec::with_capacity(5);
    let key = Key { icon: true, selected: None, enabled: model.has_photo, primary: model.has_photo, width: Some(export) };
    outputs.push((Action::Export, key.show(&mut end, t, model.export_label, None, None)));
    end.add_space(10.);
    for (i, action, label, active, enabled) in
        [(1, Action::Develop, model.develop_label, !model.library, model.has_photo), (0, Action::Library, model.library_label, model.library, true)]
    {
        let key = Key { icon: size < 44., selected: Some(active), enabled, primary: false, width: Some(size) };
        outputs.push((action, key.show(&mut end, t, label, None, Some(i))));
    }
    end.add_space(10.);
    let (_, focus) = end.allocate_space(vec2(30., 28.));
    let response = edges::focus(&mut end, t, focus, false, model.panels_label);
    outputs.push((Action::Panels, Shown { response, glyph: None }));
    if model.arranging && end.available_rect_before_wrap().right() - center > 132. {
        let key = Key { icon: false, selected: None, enabled: true, primary: false, width: None };
        outputs.push((Action::Done, key.show(&mut end, t, model.done_label, None, None)));
    }
    let left = egui::Rect::from_min_max(rect.min, egui::pos2(center - 36., rect.bottom()));
    let mut ui = ui.new_child(egui::UiBuilder::new().id_salt("workspace-identity").max_rect(left).layout(Layout::left_to_right(Align::Center)));
    ui.set_clip_rect(ui.clip_rect().intersect(left));
    ui.spacing_mut().item_spacing.x = 8.;
    (ui, outputs)
}

pub struct Identity<'a> {
    pub library_name: Option<&'a str>,
    pub left: bool,
    pub import_enabled: bool,
    pub import_label: &'a str,
    pub unsaved: Option<(&'a str, &'a str)>,
    pub preview: Option<(&'a str, &'a str)>,
}

pub fn identity(ui: &mut Ui, t: &Palette, model: Identity<'_>) -> Option<Shown> {
    let mut import = None;
    if model.library_name.is_some() {
        let (divider, _) = ui.allocate_exact_size(vec2(1., 15.), egui::Sense::hover());
        ui.painter().vline(divider.center().x, divider.y_range(), egui::Stroke::new(1., t.button));
        if !model.left && ui.available_width() > 45. {
            let key = Key {
                icon: true,
                selected: None,
                enabled: model.import_enabled,
                primary: false,
                width: (ui.available_width() < 152.).then_some(34.),
            };
            import = Some(key.show(ui, t, model.import_label, None, None));
        }
    }
    for (label, reason) in [model.unsaved, model.preview].into_iter().flatten() {
        ui.colored_label(t.caution, label).on_hover_text(reason);
    }
    if ui.available_width() > 70.
        && let Some(name) = model.library_name
    {
        ui.add(egui::Label::new(egui::RichText::new(name).font(t.semibold(13.)).color(t.text)).truncate()).on_hover_text(name);
    }
    import
}
