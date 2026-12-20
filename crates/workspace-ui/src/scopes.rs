//! Standalone scope surfaces: tab strip, shared header and colour-space rows, and dispatch to the
//! vectorscope and waveform views.
use std::borrow::Cow;

use craft::behavior::{Proposal, SelectionChange, keyed};
use craft::ui::contract::{CollectionEvent, Show as _, ShowCollection as _};
use craft::ui::menu::MenuItem;
use craft::ui::tabs::{Tab, TabKind, TabStrip};
use egui::{Align2, Pos2, Rect, Ui, pos2, vec2};
use lightcraft_workspace_api::{
    PhotoRef,
    scopes::{
        ScopeAction, ScopeKind, ScopeSpace, ScopeSpaceId, ScopeStack, TABS_BOTTOM, TABS_INSET, TABS_TOP, VectorscopeData, VectorscopeSettings,
        WaveformData, WaveformSettings, row_of,
    },
};

use crate::{labels::Labels, registry, target::live, theme::Tokens};

pub mod vectorscope;
pub mod waveform;

pub use lightcraft_workspace_api::scopes::{EDGE, SCOPES};
pub use vectorscope::{Look as VectorscopeLook, density_image as vectorscope_density_image};
pub use waveform::{Look as WaveformLook, density_image as waveform_density_image};

pub const KEYS: &[&str] = &[
    "Adobe RGB (1998) compatible",
    "Adobe RGB (1998)",
    "Color Space",
    "Display P3",
    "Rec. 2020",
    "Scopes",
    "Scopes measure in {space}",
    "Vectorscope",
    "Vectorscope in front",
    "Vectorscope shown",
    "Vectorscope hidden",
    "Waveform",
    "Waveform in front",
    "Waveform shown",
    "Waveform hidden",
    "sRGB",
];

/// The room between a scope header's labels, and before the settings button at its right end.
const LABEL_GAP: f32 = 6.0;
/// What a scope header grows by when its colour space's name takes a line of its own.
pub const SPACE_LINE: f32 = 16.0;

/// A space's short name for a scope's header.
pub fn space_short(space: ScopeSpaceId) -> &'static str {
    space.short_label()
}

/// Whether the colour space's name goes on a line of its own under a scope header `width` points
/// wide whose other labels are `labels` (its name first).
pub fn space_wraps(ui: &Ui, t: &Tokens, width: f32, labels: &[String], space: ScopeSpaceId, text: &Labels) -> bool {
    if space == ScopeSpaceId::Srgb {
        return false;
    }
    let wide = |value: &str| ui.painter().layout_no_wrap(value.to_owned(), t.font(12.5), t.text_dim).size().x;
    let used: f32 = labels.iter().map(|label| wide(label) + LABEL_GAP).sum();
    // (12 in from the left; the settings button takes the 30 at the right end, and a gap stays before it)
    12.0 + used + wide(text.text(space_short(space))) > width - 30.0 - LABEL_GAP
}

/// Paint a scope header's labels along its first line from `at`; the colour space's name follows
/// them or, when it wraps, takes the line under them.
pub fn paint_header_labels(p: &egui::Painter, at: Pos2, t: &Tokens, labels: &[String], space: ScopeSpaceId, wraps: bool, text: &Labels) {
    let mut right = at.x - LABEL_GAP;
    for (i, label) in labels.iter().enumerate() {
        let color = if i == 0 { t.text_label } else { t.text_dim };
        right = p.text(egui::pos2(right + LABEL_GAP, at.y), Align2::LEFT_CENTER, label, t.font(12.5), color).right();
    }
    if space != ScopeSpaceId::Srgb {
        let to = if wraps { egui::pos2(at.x, at.y + SPACE_LINE) } else { egui::pos2(right + LABEL_GAP, at.y) };
        p.text(to, Align2::LEFT_CENTER, text.text(space_short(space)), t.font(12.5), t.text_dim);
    }
}

/// The settings menus' "Color Space" group: one radio row per supported space.
pub fn space_rows(ui: &mut Ui, widget: &str, setting: &'static str, current: ScopeSpaceId, text: &Labels) -> Option<ScopeSpaceId> {
    use craft::ui::contract::{Props as _, Show as _};

    MenuItem::heading(text.text("Color Space").to_owned()).show(ui);
    let real = live(ui);
    let mut picked = None;
    for space in ScopeSpaceId::ALL {
        let shown =
            MenuItem::new(text.text(space.label()).to_owned()).id_salt((setting, space.id())).radio_mark(current == space).keep_open(true).show(ui);
        if real {
            registry::register_response(format!("{widget}:{}", space.id()), shown.response.rect, &shown.response);
        }
        if real && shown.ran {
            picked = Some(space);
        }
    }
    picked
}

/// The tab strip of the scopes that are on, `front` shown. One Tab stop: arrows move focus along
/// the tabs and a click, Space or Enter brings one forward.
pub fn tabs(ui: &mut Ui, stack: &ScopeStack, front: ScopeKind, text: &Labels) -> Option<ScopeKind> {
    if stack.on().len() <= 1 {
        return None;
    }
    let names: Vec<(ScopeKind, String)> = stack.on().iter().map(|&s| (s, text.text(row_of(s).label).to_owned())).collect();
    let t = Tokens::get(ui.ctx());
    let width = ui.available_width();
    let real = live(ui);
    let mut picked = None;
    let framed = egui::Frame::new()
        .fill(t.field)
        .inner_margin(egui::Margin { left: TABS_INSET, right: TABS_INSET, top: TABS_TOP, bottom: TABS_BOTTOM })
        .show(ui, |ui| {
            ui.set_width(width - f32::from(TABS_INSET) * 2.0);
            if real {
                let source = keyed(&names[..], |t: &(ScopeKind, String)| t.0).with_text(|t| Cow::Borrowed(t.1.as_str()));
                let out = TabStrip::new(text.text("Scopes").to_owned()).kind(TabKind::Text).shown(front).natural_height(true).show_items(
                    ui,
                    &source,
                    &mut |key, _| Tab::new(names.iter().find(|t| t.0 == *key).map_or_else(String::new, |t| t.1.clone())),
                );
                for (scope, rect) in &out.tab_rects {
                    registry::register_response(row_of(*scope).tab_widget, *rect, &out.response.response);
                }
                for event in &out.response.events {
                    if let CollectionEvent::Selection { change: SelectionChange::Set(keys), .. } = event
                        && let Some(scope) = keys.last()
                    {
                        picked = Some(*scope);
                    }
                }
            } else {
                // Craft's TabStrip joins member arenas, which a measuring pass must not do. Measure the
                // same tabs and paint the row with the same height and hit-free geometry.
                let measured: Vec<(egui::Vec2, &(ScopeKind, String))> = names
                    .iter()
                    .map(|entry| {
                        let mut tab = Tab::new(entry.1.clone()).kind(TabKind::Text);
                        (tab.measure_in(ui, Proposal::Ideal), entry)
                    })
                    .collect();
                let height = measured.iter().map(|(size, _)| size.y).fold(0.0f32, f32::max);
                let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::hover());
                let p = ui.painter().clone();
                let mut x = row.left();
                for (size, (scope, name)) in measured {
                    let rect = Rect::from_min_size(pos2(x, row.top()), vec2(size.x, height));
                    let color = if *scope == front { t.text } else { t.text_dim };
                    p.with_clip_rect(rect).text(pos2(rect.left(), rect.top()), Align2::LEFT_TOP, name, t.font(12.5), color);
                    x += size.x;
                }
            }
        });
    let card = framed.response.rect;
    ui.painter().line_segment([card.left_top(), card.right_top()], egui::Stroke::new(1.0, t.divider));
    if !real {
        return None;
    }
    picked.filter(|s| *s != front)
}

/// Polite live regions naming the scope in front and the colour space the scopes measure in.
pub fn announce(ui: &mut Ui, front: ScopeKind, space: ScopeSpaceId, text: &Labels) {
    let says = ui.allocate_response(egui::Vec2::ZERO, egui::Sense::hover());
    says.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text.text(row_of(front).front_message)));
    ui.ctx().accesskit_node_builder(says.id, |node| node.set_live(egui::accesskit::Live::Polite));
    announce_space(ui, space, text);
}

/// Polite live region naming the colour space the scopes measure in.
pub fn announce_space(ui: &mut Ui, space: ScopeSpaceId, text: &Labels) {
    let message = text.format("Scopes measure in {space}", &[("space", text.text(space.label()).to_owned())]);
    let space_says = ui.allocate_response(egui::Vec2::ZERO, egui::Sense::hover());
    space_says.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, message.clone()));
    ui.ctx().accesskit_node_builder(space_says.id, |node| node.set_live(egui::accesskit::Live::Polite));
}

/// A measured vectorscope or waveform, borrowed from the host.
pub enum Data<'a> {
    Vectorscope(VectorscopeData<'a>),
    Waveform(Box<WaveformData<'a>>),
}

/// A host-uploaded trace texture and its pixel size.
#[derive(Clone, Copy, Debug)]
pub struct TraceTexture {
    pub id: egui::TextureId,
    pub size: egui::Vec2,
}

/// What the front scope can draw this pass.
pub enum Measurement<'a> {
    Measured { data: Data<'a>, trace: Option<TraceTexture> },
    Measuring,
    Unavailable,
}

/// The colour under the pointer on the photo, in the space it was sampled in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hover {
    pub rgb: [u8; 3],
    pub space: ScopeSpaceId,
}

/// One pass's scope models.
pub struct Model<'a> {
    pub photo: PhotoRef,
    pub stack: &'a ScopeStack,
    pub vectorscope: VectorscopeSettings,
    pub waveform: WaveformSettings,
    pub space: ScopeSpaceId,
    pub metrics: &'a ScopeSpace,
    pub measurement: Measurement<'a>,
    pub hover: Option<Hover>,
    pub hover_point: Option<[f32; 2]>,
}

#[derive(Default)]
pub struct Output {
    pub actions: Vec<ScopeAction>,
}

/// Draw the scope in front, with the tab strip when two or more are on.
pub fn show(ui: &mut Ui, model: &Model<'_>, text: &Labels) -> Output {
    let mut output = Output::default();
    let Some(front) = model.stack.front() else { return output };
    if let Some(picked) = tabs(ui, model.stack, front, text) {
        output.actions.push(ScopeAction::Front(picked));
    }
    let Some(front) = model.stack.front() else { return output };
    if live(ui) {
        announce(ui, front, model.space, text);
    } else {
        // The two live regions take one zero-sized row each in a real pass; keep the same layout
        // without publishing nodes while measuring.
        for _ in 0..2 {
            let at = ui.cursor().left_top();
            ui.advance_cursor_after_rect(Rect::from_min_size(at, egui::Vec2::ZERO));
        }
    }
    match front {
        ScopeKind::Vectorscope => vectorscope::show(ui, model, text, &mut output.actions),
        ScopeKind::Waveform => waveform::show(ui, model, text, &mut output.actions),
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn space_short_keeps_adobe_whole() {
        assert_eq!(space_short(ScopeSpaceId::Srgb), "sRGB");
        assert_eq!(space_short(ScopeSpaceId::DisplayP3), "Display P3");
        assert_eq!(space_short(ScopeSpaceId::AdobeRgb), "Adobe RGB (1998)");
        assert_eq!(space_short(ScopeSpaceId::Rec2020), "Rec. 2020");
    }
}
