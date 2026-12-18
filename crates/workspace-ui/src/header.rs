//! Edit header, Quick Develop, preview-only notice and profile option rows.
use craft::behavior::Proposal;
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, Props as _, Show as _};
use egui::{Align, Align2, CornerRadius, Layout, RichText, Sense, Ui, pos2, vec2};
use lightcraft_workspace_api::header::{Action, Header, QuickDevelop};

use crate::{
    basic::{self, Placed, Scope},
    form::measuring,
    hit_area::HitArea,
    icons::{Icon, paint},
    labels::Labels,
    registry::{register, register_response},
    text_button::{self, Face},
    theme::Tokens,
};

const PANEL_LEFT: f32 = 24.0;
const PANEL_RIGHT: f32 = 22.0;

pub const KEYS: &[&str] = &[
    "Auto",
    "Auto Sync: edits apply to {n} photos",
    "B&W",
    "Camera local tone mapping",
    "Apply the local tone mapping stored in the raw (Apple ProRAW), as the camera renders it",
    "Color",
    "Decoder: {reason}",
    "Edit",
    "Edit in HDR: highlights above SDR white, for HDR exports and displays",
    "HDR",
    "Preview only",
    "Preview only: editing the camera's embedded JPEG",
    "Quick Develop · {n} photos",
    "Reload from Disk",
    "Reset",
    "Turn Off",
];

fn panel_margin(top: f32, bottom: f32) -> egui::Margin {
    egui::Margin { left: PANEL_LEFT as i8, right: PANEL_RIGHT as i8, top: top as i8, bottom: bottom as i8 }
}

/// Composition-layer text that contains formatted values or decoded facts.
pub struct Text<'a> {
    pub reset_tip: &'a str,
    pub preview_body: &'a str,
    /// Per Quick Develop row and arrow: `[-big, -small, small, big]`.
    pub quick_tips: &'a [[String; 4]; 9],
}

/// Header button activation, independent of the command that will be submitted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clicks {
    pub auto: bool,
    pub bw: bool,
    pub hdr: bool,
    pub reset: bool,
}

/// Draw the camera line (standard LightCraft only) and the complete Edit header.
pub fn show(ui: &mut Ui, model: &Header, text: &Text<'_>, labels: &Labels) -> Vec<Action> {
    let mut actions = Vec::new();
    if !model.workspace_controls {
        camera_line(ui, model.camera.as_deref());
        let t = Tokens::get(ui.ctx());
        let (hr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
        ui.painter().text(pos2(hr.left() + 24.0, hr.bottom() - 10.0), Align2::LEFT_CENTER, labels.text("Edit"), t.semibold(15.0), t.text);
    }
    egui::Frame::NONE.inner_margin(egui::Margin { left: 14, right: 14, top: 6, bottom: 6 }).show(ui, |ui| {
        ui.push_id(("edit-header", model.photo), |ui| {
            if model.workspace_controls {
                let clicks = workspace_buttons(ui, model.photo, model.bw, model.hdr, labels);
                if let Some(bw) = clicks.0
                    && bw != model.bw
                {
                    actions.push(Action::SetTreatment { photo: model.photo, bw });
                }
                if clicks.1 {
                    actions.push(Action::Auto { photo: model.photo, preserve: true });
                }
                if clicks.2 {
                    actions.push(Action::Hdr { photo: model.photo, enabled: !model.hdr });
                }
            } else {
                let clicks = standard_buttons(ui, model.bw, model.hdr, text.reset_tip, labels, model.photo);
                if clicks.auto {
                    actions.push(Action::Auto { photo: model.photo, preserve: false });
                }
                if clicks.bw {
                    actions.push(Action::SetTreatment { photo: model.photo, bw: !model.bw });
                }
                if clicks.hdr {
                    actions.push(Action::Hdr { photo: model.photo, enabled: !model.hdr });
                }
                if clicks.reset {
                    actions.push(Action::Reset { photo: model.photo });
                }
            }
        });
    });
    if measuring(ui) {
        actions.clear();
    }
    actions
}

fn camera_line(ui: &mut Ui, name: Option<&str>) {
    let t = Tokens::get(ui.ctx());
    let font = t.font(12.5);
    let height = ui.ctx().fonts_mut(|f| f.row_height(&font));
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    egui::Frame::NONE.inner_margin(panel_margin(gap.section, 0.0)).show(ui, |ui| {
        ui.set_min_size(vec2(ui.available_width(), height));
        if let Some(name) = name {
            let r = ui.add(egui::Label::new(RichText::new(name).font(font).color(t.text_label)).truncate());
            if !measuring(ui) {
                register(ui, "edit:camera", r.rect);
            }
        }
    });
}

fn workspace_buttons(ui: &mut Ui, photo: lightcraft_workspace_api::PhotoRef, bw: bool, hdr: bool, labels: &Labels) -> (Option<bool>, bool, bool) {
    let auto_label = labels.text("Auto");
    let hdr_label = labels.text("HDR");
    let owner = egui::Id::unique(("edit-header-button", photo));
    let right = text_button::size(ui, auto_label) + text_button::size(ui, hdr_label) + 11.0;
    let remaining = (ui.available_width() - right).max(75.0);
    let mut treatment = None;
    let mut auto = false;
    let mut hdr_clicked = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        ui.allocate_ui_with_layout(vec2(remaining, 28.0), Layout::top_down(Align::Min), |ui| {
            let items = [(labels.text("Color"), "color"), (labels.text("B&W"), "bw")];
            if let Some(index) = segmented(ui, "treatment", &items, Some(usize::from(bw)), 2) {
                treatment = Some(index == 1);
            }
        });
        auto = text_button::show_owned(ui, "auto", auto_label, false, owner).clicked();
        let mut resp = text_button::show_owned(ui, "hdr", hdr_label, hdr, owner);
        if !measuring(ui) {
            resp = resp.on_hover_text(labels.text("Edit in HDR: highlights above SDR white, for HDR exports and displays"));
        }
        hdr_clicked = resp.clicked();
    });
    if measuring(ui) {
        return (None, false, false);
    }
    (treatment, auto, hdr_clicked)
}

/// The standard LightCraft header: Auto, B&W and HDR on the left, Reset on the right.
/// A button that does not fit starts the next row, so long translations never overlap.
pub fn standard_buttons(ui: &mut Ui, bw: bool, hdr: bool, reset_tip: &str, labels: &Labels, photo: lightcraft_workspace_api::PhotoRef) -> Clicks {
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    let between = gap.item;
    let mut clicks = Clicks::default();
    let owner = egui::Id::unique(("edit-header-button", photo));
    let avail = ui.available_width();
    let auto = labels.text("Auto");
    let bw_label = labels.text("B&W");
    let hdr_label = labels.text("HDR");
    let reset_label = labels.text("Reset");
    let left = [("auto", auto, false), ("bw", bw_label, bw), ("hdr", hdr_label, hdr)];
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut row: Vec<usize> = Vec::new();
    let mut used = 0.0;
    for (i, (_, label, _)) in left.iter().enumerate() {
        let w = text_button::size(ui, label);
        if row.is_empty() {
            used = w;
        } else if used + between + w > avail {
            rows.push(std::mem::take(&mut row));
            used = w;
        } else {
            used += between + w;
        }
        row.push(i);
    }
    rows.push(row);
    let reset_on_last = used + between + text_button::size(ui, reset_label) <= avail;
    let reset = |ui: &mut Ui, clicks: &mut Clicks| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let mut resp = text_button::show_owned_face(ui, "reset", reset_label, false, Face::Quiet, owner);
            if !measuring(ui) {
                resp = resp.on_hover_text(reset_tip);
            }
            clicks.reset = resp.clicked();
        });
    };
    let last = rows.len() - 1;
    for (r, row) in rows.iter().enumerate() {
        if r > 0 {
            ui.add_space(gap.row);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = between;
            for &i in row {
                let (id, label, active) = left[i];
                let mut resp = text_button::show_owned(ui, id, label, active, owner);
                if id == "hdr" && !measuring(ui) {
                    resp = resp.on_hover_text(labels.text("Edit in HDR: highlights above SDR white, for HDR exports and displays"));
                }
                let clicked = resp.clicked();
                match id {
                    "auto" => clicks.auto = clicked,
                    "bw" => clicks.bw = clicked,
                    _ => clicks.hdr = clicked,
                }
            }
            if r == last && reset_on_last {
                reset(ui, &mut clicks);
            }
        });
    }
    if !reset_on_last {
        ui.add_space(gap.row);
        ui.horizontal(|ui| reset(ui, &mut clicks));
    }
    if measuring(ui) {
        return Clicks::default();
    }
    clicks
}

fn segmented(ui: &mut Ui, id: &str, items: &[(&str, &str)], active: Option<usize>, per_row: usize) -> Option<usize> {
    let t = Tokens::get(ui.ctx());
    let per_row = per_row.max(1);
    let w = ui.available_width();
    let seg_w = (w / per_row as f32).max(24.0);
    let mut clicked = None;
    for (row_i, row) in items.chunks(per_row).enumerate() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for (j, (label, key)) in row.iter().enumerate() {
                let i = row_i * per_row + j;
                let (_, r) = ui.allocate_space(vec2(seg_w, 24.0));
                if measuring(ui) {
                    let fill = if active == Some(i) { t.pressed } else { t.button };
                    ui.painter().rect_filled(r, CornerRadius::same(4), fill);
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, *label, t.semibold(11.5), t.text);
                    continue;
                }
                let resp = HitArea::new((*label).to_owned(), ui.scope_id().with(("segment", id, *key)))
                    .widget(format!("button:{id}-{key}"))
                    .selected(active == Some(i))
                    .show_at(ui, r);
                let fill = if active == Some(i) {
                    t.pressed
                } else if resp.hovered() {
                    t.hover
                } else {
                    t.button
                };
                let p = ui.painter();
                p.rect_filled(r, CornerRadius::same(4), fill);
                p.text(r.center(), Align2::CENTER_CENTER, *label, t.semibold(11.5), t.text);
                resp.face_under_ring();
                if resp.clicked() {
                    clicked = Some(i);
                }
            }
        });
    }
    clicked
}

/// Preview-only notice and Reload from Disk trigger.
pub fn preview_only(ui: &mut Ui, model: &Header, text: &Text<'_>, labels: &Labels) -> Option<Action> {
    let reason = model.preview_only.as_deref()?;
    let t = Tokens::get(ui.ctx());
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    let mut clicked = false;
    egui::Frame::NONE.inner_margin(panel_margin(0.0, gap.section)).show(ui, |ui| {
        let r = egui::Frame::NONE
            .fill(t.canvas)
            .stroke(egui::Stroke::new(1.0, t.caution.gamma_multiply(0.45)))
            .corner_radius(6.0)
            .inner_margin(egui::Margin { left: 10, right: 10, top: 8, bottom: 9 })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (_, ir) = ui.allocate_space(vec2(16.0, 16.0));
                    paint(ui.painter(), ir, Icon::Info, t.caution);
                    ui.label(RichText::new(labels.text("Preview only")).font(t.semibold(12.5)).color(t.text));
                });
                ui.add_space(2.0);
                ui.label(RichText::new(text.preview_body).size(11.5).color(t.text_label));
                ui.add_space(6.0);
                clicked = text_button::show_owned_face(
                    ui,
                    "reloadPreviewOnly:edit",
                    labels.text("Reload from Disk"),
                    false,
                    Face::Outlined,
                    egui::Id::unique(("reload-preview", model.photo)),
                )
                .clicked();
            })
            .response;
        let r = if measuring(ui) {
            r
        } else {
            let hover = labels.format("Decoder: {reason}", &[("reason", reason.to_owned())]);
            let r = r.on_hover_text(hover);
            r.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Label, true, labels.text("Preview only: editing the camera's embedded JPEG").to_owned())
            });
            r
        };
        if !measuring(ui) {
            register(ui, "notice:previewOnly:edit", r.rect);
        }
    });
    (clicked && ui.is_enabled() && !measuring(ui)).then_some(Action::Reload { photo: model.photo })
}

/// Auto Sync notice with the Turn Off action.
pub fn auto_sync(ui: &mut Ui, model: &Header, labels: &Labels) -> Option<Action> {
    let n = model.auto_sync?;
    let t = Tokens::get(ui.ctx());
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    let mut clicked = false;
    egui::Frame::NONE.inner_margin(panel_margin(0.0, gap.section)).show(ui, |ui| {
        ui.horizontal(|ui| {
            let text = labels.format("Auto Sync: edits apply to {n} photos", &[("n", n.to_string())]);
            ui.label(RichText::new(text).color(t.accent).size(12.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                clicked = text_button::show_owned_face(
                    ui,
                    "autoSyncOff",
                    labels.text("Turn Off"),
                    false,
                    Face::Quiet,
                    egui::Id::unique(("auto-sync", model.photo)),
                )
                .clicked();
            });
        });
    });
    (clicked && ui.is_enabled() && !measuring(ui)).then_some(Action::AutoSync { photo: model.photo, on: false })
}

/// Quick Develop's relative step grid, including its rectangular arrow buttons.
pub fn quick_develop(ui: &mut Ui, quick: &QuickDevelop, text: &Text<'_>, labels: &Labels) -> Vec<Action> {
    let t = Tokens::get(ui.ctx());
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    let mut actions = Vec::new();
    egui::Frame::NONE.inner_margin(panel_margin(0.0, gap.section)).show(ui, |ui| {
        let title = labels.format("Quick Develop · {n} photos", &[("n", quick.selected.to_string())]);
        ui.label(RichText::new(title).color(t.text_label).size(12.5));
        ui.add_space(gap.row);
        egui::Grid::new("quick-develop").num_columns(5).spacing([gap.inline, gap.row]).show(ui, |ui| {
            for (row_index, row) in quick.rows.iter().enumerate() {
                ui.label(RichText::new(labels.text(row.label)).size(11.5).color(t.text_dim));
                for (dir_index, (txt, icon, d)) in [
                    ("◀◀", Icon::ChevronDoubleLeft, -row.big),
                    ("◀", Icon::ChevronLeft, -row.small),
                    ("▶", Icon::ChevronRight, row.small),
                    ("▶▶", Icon::ChevronDoubleRight, row.big),
                ]
                .into_iter()
                .enumerate()
                {
                    let tip = text
                        .quick_tips
                        .get(row_index)
                        .and_then(|tips| tips.get(dir_index))
                        .filter(|tip| !tip.is_empty())
                        .cloned()
                        .unwrap_or_else(|| format!("{} {:+} on every selected photo", labels.text(row.label), d));
                    let clicked = quick_arrow::show(ui, quick.owner, row.control, txt, icon, tip);
                    if clicked && !measuring(ui) {
                        actions.push(Action::QuickAdjust {
                            photo: quick.photo,
                            owner: quick.owner,
                            view: quick.view,
                            control: row.control,
                            delta: d,
                        });
                    }
                }
                ui.end_row();
            }
        });
    });
    if measuring(ui) {
        actions.clear();
    }
    actions
}

/// Profile Amount slider and camera local tone mapping checkbox.
pub fn profile(ui: &mut Ui, model: &Header, scope: Scope, labels: &Labels, options: crate::text_field::Options<'_>) -> (Option<Placed>, Vec<Action>) {
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    let row = model.profile_amount.as_ref().map(|scalar| basic::scalar(ui, scalar, 0, scope, labels, options));
    if row.is_some() {
        ui.add_space(if model.camera_local_tone.is_some() { gap.row } else { gap.section });
    }
    let mut actions = Vec::new();
    if let Some(current) = model.camera_local_tone {
        egui::Frame::NONE.inner_margin(panel_margin(0.0, gap.section)).show(ui, |ui| {
            let label = labels.text("Camera local tone mapping");
            let help = labels.text("Apply the local tone mapping stored in the raw (Apple ProRAW), as the camera renders it");
            let checkbox = || {
                Checkbox::new(Bind::given(current))
                    .id_salt(("camera-local-tone", model.photo))
                    .label(label.to_owned())
                    .tooltip(help.to_owned())
                    .sizing(craft::ui::contract::Sizing::FillWidth)
            };
            if measuring(ui) {
                let child = ui.new_child(egui::UiBuilder::new().max_rect(ui.available_rect_before_wrap()).sizing_pass().invisible());
                let size = checkbox().measure_in(&child, Proposal::Ideal);
                ui.allocate_exact_size(size, Sense::hover());
                return;
            }
            let shown = checkbox().show(ui);
            register_response("check:profile.cameraLocalTone", shown.response.interact_rect, &shown.response);
            if let Some(on) = shown.events.committed().copied().filter(|on| ui.is_enabled() && *on != current) {
                actions.push(Action::CameraLocalTone { photo: model.photo, on });
            }
        });
    }
    if measuring(ui) {
        actions.clear();
    }
    (row, actions)
}

mod quick_arrow {
    use craft::behavior::Metrics;
    use craft::theme::{State, Stateful, States};
    use craft::ui::contract::{Common, Component, Cx, MeasureCx, PaintUi, Props as _, Role, Show as _, Styled as _};
    use craft::ui::primitives::{Glyph, IconSpec};
    use craft::ui::style::{ComponentStyle, FocusLook, StyleColor, StyleCx, UiTokens};
    use egui::{Color32, Painter, Rect, Response, Stroke, Ui, Vec2, vec2};

    use crate::icons::{Icon, paint};
    use crate::theme::Tokens;

    #[derive(Clone, Debug, PartialEq, ComponentStyle)]
    struct ArrowStyle {
        #[style(focus)]
        focus: FocusLook,
        #[style(metrics)]
        metrics: Metrics,
        glyph: Stateful<StyleColor>,
    }

    #[derive(craft::ui::contract::MemoProps)]
    struct ArrowGlyph(Icon);

    impl Glyph for ArrowGlyph {
        fn paint(&self, painter: &Painter, _: &UiTokens, rect: Rect, color: Color32, _: bool) {
            paint(painter, rect, self.0, color);
        }
    }

    #[derive(Component)]
    struct QuickArrow {
        #[common]
        common: Common,
        #[style_key]
        focus: Color32,
        #[style_key]
        ink: [Color32; 4],
        widgets: egui::style::Widgets,
        padding: egui::Margin,
        framed: bool,
        gap: f32,
        size: Vec2,
        opacity: f32,
        glyph: ArrowGlyph,
    }

    impl Component for QuickArrow {
        const ROLE: Role = Role::BUTTON;
        const OVERLAYS: bool = false;
        const PARTS: bool = false;
        const SHOWS_LABEL: bool = false;
        type Style = ArrowStyle;
        type Output = Response;

        fn style(cx: &StyleCx<'_>, key: QuickArrowStyleKey) -> ArrowStyle {
            let [rest, hover, pressed, disabled] = key.ink.map(|c| cx.color(craft::theme::Rgba::from(c)));
            ArrowStyle {
                focus: FocusLook::new(Stroke::new(2.0, key.focus), -2.0),
                metrics: Metrics::new(),
                glyph: Stateful::new(rest).off(States::new(rest, hover, pressed, disabled)),
            }
        }
        fn measure(&mut self, _: &MeasureCx<'_, Self>) -> Vec2 {
            self.size
        }
        fn paint(&mut self, ui: &mut PaintUi<'_>, cx: &Cx<'_, Self>) {
            let visual = match cx.state().state {
                State::Rest => &self.widgets.inactive,
                State::Hover => &self.widgets.hovered,
                State::Pressed => &self.widgets.active,
                State::Disabled => &self.widgets.noninteractive,
            };
            if self.framed {
                let mut frame =
                    egui::Frame { fill: visual.weak_bg_fill, corner_radius: visual.corner_radius, inner_margin: self.padding, ..Default::default() }
                        .apply_stroke_and_expansion_without_layout_shift(visual.bg_stroke, visual.expansion);
                frame.fill = frame.fill.gamma_multiply(self.opacity);
                frame.stroke.color = frame.stroke.color.gamma_multiply(self.opacity);
                ui.reserve_slot(cx.visible).extend(&cx.response.ctx, vec![frame.paint(cx.rect - frame.total_margin())]);
            }
            let icon_rect = Rect::from_center_size(cx.rect.center() + vec2(self.gap / 2.0, 0.0), Vec2::splat(16.0));
            ui.draw().icon(icon_rect, &IconSpec::glyph(&self.glyph).color(cx.resolve(&cx.style.glyph)));
        }
        fn finish(self, cx: Cx<'_, Self>) -> Response {
            cx.response.clone()
        }
    }

    pub(super) fn show(ui: &mut Ui, owner: u64, control: &str, direction: &str, icon: Icon, label: String) -> bool {
        let widgets = ui.visuals().widgets.clone();
        let ink = [
            widgets.inactive.fg_stroke.color,
            widgets.hovered.fg_stroke.color,
            widgets.active.fg_stroke.color,
            widgets.noninteractive.fg_stroke.color,
        ];
        let framed = ui.visuals().button_frame;
        let padding = if framed { ui.spacing().button_padding.into() } else { egui::Margin::ZERO };
        let gap = ui.spacing().icon_spacing;
        let font = ui.style().override_font_id.clone().unwrap_or_else(|| egui::TextStyle::Body.resolve(ui.style()));
        let empty_text = ui.painter().layout_no_wrap(String::new(), font, ui.visuals().text_color()).size();
        let size = (vec2(empty_text.x + gap + 16.0, empty_text.y.max(16.0)) + padding.sum()).max(vec2(0.0, ui.spacing().interact_size.y));
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        if crate::form::measuring(ui) {
            return false;
        }
        let response = QuickArrow {
            common: Common::new(),
            focus: Tokens::get(ui.ctx()).focus,
            ink,
            widgets,
            padding,
            framed,
            gap,
            size,
            opacity: ui.opacity(),
            glyph: ArrowGlyph(icon),
        }
        .id_salt(("quick-develop-arrow", owner, control, direction))
        .label(label.clone())
        .tooltip(label)
        .show_at(ui, rect);
        crate::registry::register_response(format!("button:quick-{control}-{direction}"), rect, &response);
        craft::ui::contract::clicked(&response)
    }
}
