//! Section disclosure, eye and Solo menu. Only typed presentation intents leave this module.
use crate::{
    hit_area::{HitArea, HitAreaOutput},
    icons::{Icon, paint},
    theme::Tokens,
};
use egui::{Align2, Rect, Sense, Stroke, Ui, pos2, vec2};

/// A full-width flyout/disclosure row, preserving the host's workspace and standard faces.
pub fn flyout_row(ui: &mut Ui, id: &str, title: &str, icon: Icon, open: bool, workspace: bool) -> HitAreaOutput {
    let t = Tokens::get(ui.ctx());
    let measuring = crate::form::measuring(ui);
    let w = ui.available_width();
    if workspace {
        let (_, r) = ui.allocate_space(vec2(w, 29.));
        let resp = HitArea::new(title.to_owned(), ui.scope_id().with(("flyout", id))).widget(format!("flyout:{id}")).expanded(open).show_at(ui, r);
        let p = ui.painter();
        if (!measuring && resp.hovered()) || open {
            p.rect_filled(r, 0., t.inset);
        }
        let at = |x| Rect::from_center_size(pos2(x, r.center().y), vec2(16., 16.));
        paint(p, at(r.left() + 21.), icon, t.text_dim);
        p.text(pos2(r.left() + 36., r.center().y), Align2::LEFT_CENTER, title, t.font(12.), t.text_label);
        paint(p, at(r.right() - 23.), if open { Icon::ChevronDown } else { Icon::ChevronRight }, t.text_dim);
        crate::material::key_edges(ui, &crate::theme::palette(ui, &t), &resp, false);
        resp.face_under_ring();
        return resp;
    }
    let (outer, _) = ui.allocate_exact_size(vec2(w, 40.0), Sense::hover());
    let r = Rect::from_min_max(pos2(outer.left() + 16.0, outer.top() + 4.0), pos2(outer.right() - 16.0, outer.bottom() - 4.0));
    let resp = HitArea::new(title.to_owned(), ui.scope_id().with(("flyout", id))).widget(format!("flyout:{id}")).expanded(open).show_at(ui, r);
    let p = ui.painter();
    p.rect_filled(r, 4.0, if !measuring && resp.hovered() { t.hover.gamma_multiply(0.8) } else { t.inset });
    let tile = Rect::from_min_size(pos2(r.left() + 4.0, r.top() + 4.0), vec2(r.height() - 8.0, r.height() - 8.0));
    p.rect_filled(tile, 3.0, t.chrome.gamma_multiply(1.15));
    paint(p, tile.shrink(3.0), icon, t.text_label);
    p.text(pos2(tile.right() + 10.0, r.center().y), Align2::LEFT_CENTER, title, t.semibold(13.0), t.text_label);
    paint(
        p,
        Rect::from_center_size(pos2(r.right() - 14.0, r.center().y), vec2(16.0, 16.0)),
        if open { Icon::ChevronDown } else { Icon::ChevronLeft },
        t.text_label,
    );
    resp.face_under_ring();
    resp
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Toggle { solo: bool },
    Enabled(bool),
    Solo(bool),
}
pub struct State<'a> {
    pub owner: Option<lightcraft_workspace_api::PhotoRef>,
    pub id: &'a str,
    pub open: bool,
    pub enabled: Option<bool>,
    pub single: bool,
    pub workspace: bool,
}
pub struct Text<'a> {
    pub title: &'a str,
    pub eye: &'a str,
    pub solo: &'a str,
}
pub fn section(ui: &mut Ui, state: State<'_>, text: Text<'_>) -> Vec<Action> {
    let State { id, single, .. } = state;
    let Text { title, solo: solo_label, .. } = text;
    use craft::ui::contract::{Props as _, ShowContainer as _};
    use craft::ui::menu::Menu;
    let (resp, toggled) = header(ui, &state, &text);
    if crate::form::measuring(ui) {
        return Vec::new();
    }
    let mut actions = Vec::new();
    if let Some(on) = toggled {
        actions.push(Action::Enabled(on));
    } else if resp.clicked() {
        actions.push(Action::Toggle { solo: ui.input(|i| i.modifiers.alt) });
    }
    Menu::context(title.to_owned(), &resp).id_salt(("develop-section-menu", id)).show(ui, |ui, menu| {
        use craft::behavior::Proposal;
        use craft::ui::choice::Checkbox;
        use craft::ui::contract::{Bind, Show as _, Sizing};
        use craft::ui::layout_components::Row;

        let current = single;
        let item = || Checkbox::new(Bind::given(current)).id_salt(("section-solo-mode", id)).label(solo_label.to_owned()).sizing(Sizing::FillWidth);
        if ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx()) {
            // The Checkbox leaf measures only its box. Measure the full labelled flow in a public content-sized layout.
            // Container measurement is an invisible sizing run; it applies no action and publishes no live target here.
            let child = ui.new_child(egui::UiBuilder::new().max_rect(ui.available_rect_before_wrap()).sizing_pass().invisible());
            let size = Row::new().measure_in(&child, Proposal::Ideal, |ui, _| item().show(ui));
            ui.allocate_exact_size(size, Sense::hover());
            return;
        }
        let shown = item().show(ui);
        crate::registry::register_response("sectionMenu:solo", shown.response.interact_rect, &shown.response);
        if let Some(solo) = shown.events.committed().copied().filter(|on| ui.is_enabled() && *on != current) {
            actions.push(Action::Solo(solo));
            menu.request_close();
        }
    });
    actions
}
pub fn header(ui: &mut Ui, state: &State<'_>, text: &Text<'_>) -> (HitAreaOutput, Option<bool>) {
    let id = state.id;
    let open = state.open;
    let enabled = state.enabled;
    let workspace = state.workspace;
    let title = text.title;
    let eye_name = text.eye;
    let t = Tokens::get(ui.ctx());
    let w = ui.available_width();
    let (_, r) = ui.allocate_space(vec2(w, if workspace { t.section_h + 4. } else { 52.0 }));
    let resp = HitArea::new(title.to_string(), ui.scope_id().with(("section", id))).widget(format!("section:{id}")).expanded(open).show_at(ui, r);
    let p = ui.painter();
    if workspace {
        p.rect_filled(r, 0., if !crate::form::measuring(ui) && resp.hovered() { t.hover } else { t.chrome });
        crate::material::key_edges(ui, &crate::theme::palette(ui, &t), &resp, false);
    } else if !crate::form::measuring(ui) && ui.rect_contains_pointer(r) {
        p.rect_filled(r, 0.0, t.chrome.gamma_multiply(1.06));
    }
    let chev = Rect::from_center_size(pos2(r.left() + if workspace { 18. } else { 30. }, r.center().y), vec2(16.0, 16.0));
    paint(p, chev, if open { Icon::ChevronDown } else { Icon::ChevronRight }, t.text_label);
    p.text(pos2(r.left() + 44.0, r.center().y), Align2::LEFT_CENTER, title, t.semibold(14.0), t.text);
    // the face fills the leaf's focus ring: it goes under it, not over it
    resp.face_under_ring();
    let mut toggled = None;
    // shown while the pointer is anywhere on the header: `resp.hovered()` turns false as soon as the
    // pointer is over the eye itself (the eye is on top), which hid the eye before it could be
    // clicked (issue #316)
    if let Some(on) = enabled
        && (workspace || ui.rect_contains_pointer(r) || !on)
    {
        let eye = Rect::from_center_size(pos2(r.right() - 34.0, r.center().y), vec2(18.0, 18.0));
        let er =
            HitArea::new(eye_name.to_string(), state.owner.map_or_else(|| ui.scope_id().with(("eye", id)), |p| ui.scope_id().with(("eye", id, p))))
                .widget(format!("sectionEye:{id}"))
                .selected(on)
                .show_at(ui, eye);
        paint(ui.painter(), eye, Icon::Eye, if on { t.icon } else { t.text_disabled });
        if !on {
            ui.painter().line_segment([eye.left_bottom(), eye.right_top()], Stroke::new(1.5, t.text_disabled));
        }
        er.face_under_ring();
        if !crate::form::measuring(ui) && er.clicked() {
            toggled = Some(!on);
        }
    }
    (resp, toggled)
}
