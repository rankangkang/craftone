//! The complete profile browser: SDK groups, independent tile/star owners and scoped intents.
use crate::{
    form,
    icons::{Icon, paint},
    labels::Labels,
    saved::{COLUMNS, ProfileCellIntent},
    theme::Tokens,
};
use craft::ui::contract::{Bind, Props as _, Show as _};
use egui::{Color32, Rect, Sense, Stroke, pos2, vec2};
use lightcraft_workspace_api::saved::{ProfileBrowser, ProfileOperation, ProfileRequest};
use std::collections::{BTreeSet, HashMap};
#[derive(Default)]
pub struct Text {
    pub groups: HashMap<(String, bool), String>,
    pub names: HashMap<String, String>,
    pub tooltips: HashMap<String, String>,
    pub style: String,
    pub labels: Labels,
}
impl Text {
    fn name<'a>(&'a self, id: &str, fallback: &'a str) -> &'a str {
        self.names.get(id).map_or(fallback, String::as_str)
    }
}
pub struct Controls {
    pub tile: egui::Response,
    pub star: egui::Response,
    pub star_focus_visible: bool,
    pub intent: ProfileCellIntent,
}
pub fn cell_controls(ui: &mut egui::Ui, tag: &str, id: &str, label: &str, rects: (Rect, Rect), values: (bool, bool), labels: &Labels) -> Controls {
    let (cell, star) = rects;
    let (applied, fav) = values;
    let tile_key = if tag.is_empty() { format!("profileCell:{id}") } else { format!("profileCell:{tag}:{id}") };
    let star_key = format!("profileStar:{}{}", if tag.is_empty() { "" } else { "fav:" }, id);
    let tile = cell_action::ProfileCellAction::new(ui)
        .id_salt(("profile-tile", tile_key.as_str()))
        .label(label.to_owned())
        .description(labels.text(if applied { "On" } else { "Off" }).to_owned())
        .selected(applied)
        .show_at(ui, cell);
    let star_out = cell_action::ProfileCellAction::new(ui)
        .id_salt(("profile-star", star_key.as_str()))
        .label(format!("{}: {}", labels.text("Favorite"), label))
        .description(labels.text(if fav { "On" } else { "Off" }).to_owned())
        .selected(fav)
        .show_at(ui, star);
    let real = !form::measuring(ui);
    if real {
        crate::registry::register_response(tile_key, cell, &tile.response);
        crate::registry::register_response(star_key, star, &star_out.response);
    }
    let intent =
        crate::saved::profile_intent(real, craft::ui::contract::clicked(&star_out.response), craft::ui::contract::clicked(&tile.response), applied);
    Controls { tile: tile.response, star: star_out.response, star_focus_visible: star_out.focus_visible, intent }
}
pub fn group_header(ui: &mut egui::Ui, title: &str, label: &str, imported: bool, count: usize) -> bool {
    let id = egui::Id::unique(("profile-group", imported, title));
    let open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(true);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::hover());
    let out = group_header::ProfileGroupHeader::new(ui, Bind::given(open), label, count)
        .id_salt(("profile-group-header", imported, title))
        .show_at(ui, rect);
    if !form::measuring(ui) {
        let key = if imported { format!("profileGroup:lut:{title}") } else { format!("profileGroup:{title}") };
        crate::registry::register_response(key, rect, &out.response);
        if let Some(v) = out.value() {
            ui.data_mut(|d| d.insert_temp(id, *v));
        }
    }
    open
}
pub struct Picture {
    pub profile: String,
    pub rect: Rect,
    /// Unrounded pixel need; the host snaps this to its thumbnail buckets.
    pub need: usize,
    painter: egui::Painter,
    slot: egui::layers::ShapeIdx,
    shapes: Vec<egui::Shape>,
    image: usize,
}
impl Picture {
    pub fn resolve(&self, texture: Option<(egui::TextureId, [usize; 2])>) {
        let mut shapes = self.shapes.clone();
        if let Some((id, size)) = texture {
            let image_aspect = size[0].max(1) as f32 / size[1].max(1) as f32;
            let a = self.rect.width().max(1.) / self.rect.height().max(1.);
            let uv = if image_aspect > a {
                let w = a / image_aspect;
                Rect::from_min_max(pos2((1. - w) / 2., 0.), pos2((1. + w) / 2., 1.))
            } else {
                let h = image_aspect / a;
                Rect::from_min_max(pos2(0., (1. - h) / 2.), pos2(1., (1. + h) / 2.))
            };
            let mut mesh = egui::Mesh::with_texture(id);
            mesh.add_rect_with_uv(self.rect, uv, Color32::WHITE);
            if let Some(shape) = shapes.get_mut(self.image) {
                // Capture the new image through the painter once, like the original thumbnail.
                let painted = craft::ui::primitives::PaintSlot::reserve(&self.painter);
                self.painter.add(egui::Shape::mesh(mesh));
                *shape = egui::Shape::Vec(painted.take_after(self.painter.ctx()));
            }
        }
        // The captured face already carries the painter's opacity/fade. Reinsert it without
        // transforming its colours a second time.
        self.painter.ctx().graphics_mut(|g| g.entry(self.painter.layer_id()).set(self.slot, self.painter.clip_rect(), egui::Shape::Vec(shapes)));
    }
}

/// What keeps a profile cell built while it is out of view (keyboard focus), from one pass to the
/// next: a control that is not built loses its focus and accessibility node.
#[derive(Clone, Default)]
pub struct Held {
    focus: Option<(String, String)>,
    keep: Option<(String, String)>,
}

impl Held {
    fn key() -> egui::Id {
        egui::Id::unique("profile-browser-held")
    }

    /// Record keyboard focus on a cell so virtualization keeps it built.
    pub fn hold_for_test(ctx: &egui::Context, tag: &str, id: &str) {
        let mut h = Self::get(ctx);
        h.focus = Some((tag.to_string(), id.to_string()));
        h.put(ctx);
    }

    fn get(ctx: &egui::Context) -> Held {
        ctx.data(|d| d.get_temp(Self::key())).unwrap_or_default()
    }

    fn put(self, ctx: &egui::Context) {
        ctx.data_mut(|d| d.insert_temp(Self::key(), self));
    }
}

fn need_edge(cw: f32, th: f32, ppp: f32, w: f64, h: f64) -> usize {
    let (w, h) = (w.max(1.0) as f32, h.max(1.0) as f32);
    ((cw * ppp * (h / w).max(1.0)).max(th * ppp * (w / h).max(1.0)).ceil().max(16.0)) as usize
}

fn visible_rows(top: f32, row_h: f32, n: usize, visible: Rect) -> (usize, usize) {
    if row_h <= 0.0 || n == 0 {
        return (0, 0);
    }
    let first = (((visible.top() - top) / row_h).floor()).clamp(0.0, n as f32) as usize;
    let end = (((visible.bottom() - top) / row_h).ceil()).clamp(0.0, n as f32) as usize;
    (first, end.max(first))
}
#[derive(Default)]
pub struct Shown {
    pub requests: Vec<ProfileRequest>,
    pub pictures: Vec<Picture>,
    pub hover: Option<String>,
    pub pointer_inside: bool,
    pub close: bool,
}
pub fn browser(ui: &mut egui::Ui, m: &ProfileBrowser, text: &Text) -> Shown {
    let t = Tokens::get(ui.ctx());
    let mut shown = Shown::default();
    ui.spacing_mut().item_spacing.y = 0.;
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(text.labels.text("Profiles")).font(t.semibold(13.)).color(t.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let done = crate::text_button::show(ui, "profilesDone", text.labels.text("Done"), false);
                if !form::measuring(ui) {
                    crate::registry::register_response("icon:profilesBack", done.rect, &done);
                }
                if done.clicked() {
                    shown.close = true
                }
            });
        });
    });
    crate::panel::divider(ui);
    egui::ScrollArea::vertical().id_salt("profiles").auto_shrink([false, false]).show(ui, |ui| groups(ui, m, text, true, &mut shown));
    shown
}
pub fn groups(ui: &mut egui::Ui, m: &ProfileBrowser, text: &Text, side: bool, shown: &mut Shown) {
    ui.push_id(("profile-owner", m.stamp.photo.library, m.stamp.photo.id), |ui| groups_owned(ui, m, text, side, shown));
}
fn groups_owned(ui: &mut egui::Ui, m: &ProfileBrowser, text: &Text, side: bool, shown: &mut Shown) {
    if let Some((id, _)) = &m.style {
        ui.label(&text.style);
        if m.applied != *id && ui.button(text.labels.text("Apply approximate style")).clicked() && !form::measuring(ui) {
            shown.requests.push(ProfileRequest { stamp: m.stamp, operation: ProfileOperation::Apply(id.clone()) });
        }
    }
    let visible = ui.clip_rect().expand(48.0);
    let ppp = ui.ctx().pixels_per_point();
    let held = Held::get(ui.ctx());
    let mut next_held = Held::default();
    let gap = 8.0;
    let ncols = COLUMNS as f32;
    let margin = if side { 10.0 } else { 22.0 };
    let cw = ((ui.available_width() - margin * 2.0 - gap * (ncols - 1.0)) / ncols).max(40.0);
    let th = (cw * 0.75).round();
    let row_h = th + 30.0;
    let (pw, ph) = m.shown_size;
    let need = need_edge(cw, th, ppp, pw, ph);
    for g in &m.groups {
        let title = text.groups.get(&(g.title.clone(), g.imported)).map_or(g.title.as_str(), String::as_str);
        if !group_header(ui, &g.title, title, g.imported, g.entries.len()) {
            continue;
        }
        let nrows = g.entries.len().div_ceil(COLUMNS);
        let top = ui.cursor().top();
        let (first, end) = visible_rows(top, row_h, nrows, visible);
        let mut built: BTreeSet<usize> = (first..end).collect();
        for focus in [held.focus.as_ref(), held.keep.as_ref()].into_iter().flatten() {
            if focus.0 == g.tag
                && let Some(i) = g.entries.iter().position(|(pid, _, _)| pid == &focus.1)
            {
                let row_i = i / COLUMNS;
                built.extend(row_i.saturating_sub(1)..=row_i.saturating_add(1).min(nrows.saturating_sub(1)));
            }
        }
        let mut after = 0usize;
        for &row_i in &built {
            if row_i >= nrows {
                continue;
            }
            if row_i > after {
                ui.allocate_space(vec2(ui.available_width(), (row_i - after) as f32 * row_h));
            }
            let start = row_i * COLUMNS;
            let row = &g.entries[start..g.entries.len().min(start + COLUMNS)];
            let (rr, _) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::hover());
            for (i, p) in row.iter().enumerate() {
                let cell = Rect::from_min_size(pos2(rr.left() + margin + i as f32 * (cw + gap), rr.top()), vec2(cw, th + 24.0));
                cell_ui(ui, m, text, CellInput { tag: g.tag, entry: p, cell, th, need }, shown, &mut next_held);
            }
            after = row_i + 1;
        }
        if after < nrows {
            ui.allocate_space(vec2(ui.available_width(), (nrows - after) as f32 * row_h));
        }
        ui.add_space(6.);
    }
    if next_held.focus.is_none() {
        next_held.focus = held.focus.clone().or_else(|| held.keep.clone());
    }
    next_held.keep = held.focus.clone().or_else(|| held.keep.clone());
    next_held.put(ui.ctx());
    ui.add_space(30.);
    shown.pointer_inside = ui.ctx().input(|i| i.pointer.hover_pos()).is_some_and(|p| ui.max_rect().contains(p));
}
struct CellInput<'a> {
    tag: &'a str,
    entry: &'a (String, String, String),
    cell: Rect,
    th: f32,
    need: usize,
}

fn cell_ui(ui: &mut egui::Ui, m: &ProfileBrowser, text: &Text, input: CellInput<'_>, shown: &mut Shown, held: &mut Held) {
    let CellInput { tag, entry: p, cell, th, need } = input;
    let t = Tokens::get(ui.ctx());
    let thumb = Rect::from_min_size(cell.min, vec2(cell.width(), th));
    let star = Rect::from_center_size(pos2(thumb.right() - 13., thumb.top() + 13.), vec2(20., 20.));
    let applied = m.applied == p.0;
    let fav = m.favorites.contains(&p.0);
    let slot = ui.painter().add(egui::Shape::Noop);
    let controls = cell_controls(ui, tag, &p.0, text.name(&p.0, &p.1), (cell, star), (applied, fav), &text.labels);
    let real = !form::measuring(ui);
    if real && (controls.tile.has_focus() || controls.star.has_focus()) {
        held.focus = Some((tag.to_string(), p.0.clone()));
    }
    let painted = craft::ui::primitives::PaintSlot::reserve(ui.painter());
    let hovered = controls.tile.hovered() || controls.star.hovered();
    let over_star = controls.star.hovered();
    let painter = ui.painter();
    let start = painter.rect_filled(thumb, 3., t.canvas);
    let image = painter.add(egui::Shape::Noop);
    if applied {
        painter.rect_stroke(thumb.expand(1.), 4., Stroke::new(2., t.pick), egui::StrokeKind::Outside);
    } else if hovered {
        painter.rect_stroke(thumb, 3., Stroke::new(1., t.text_dim), egui::StrokeKind::Outside);
    }
    if controls.tile.has_focus() {
        painter.rect_stroke(cell, 4., Stroke::new(2., t.accent), egui::StrokeKind::Inside);
    }
    let mark = if applied { 15. } else { 0. };
    if applied {
        paint(painter, Rect::from_center_size(pos2(cell.left() + 7., thumb.bottom() + 12.), vec2(13., 13.)), Icon::Check, t.text);
    }
    let color = if applied { t.text } else { t.text_label };
    let g = crate::one_line(painter, text.name(&p.0, &p.1), t.font(12.), color, cell.width() - 2. - mark);
    painter.galley(pos2(cell.left() + 2. + mark, thumb.bottom() + 12. - g.size().y / 2.), g, color);
    if fav || hovered || controls.star_focus_visible {
        painter.circle_filled(star.center(), 10., Color32::from_black_alpha(110));
        paint(painter, star.shrink(4.), if fav { Icon::StarFilled } else { Icon::Star }, if fav || over_star { t.star } else { Color32::WHITE });
    }
    let shapes = painted.take_after(ui.ctx());
    let picture = Picture { profile: p.0.clone(), rect: thumb, need, painter: painter.clone(), slot, shapes, image: image.0 - start.0 };
    picture.resolve(None);
    shown.pictures.push(picture);
    if let Some(tip) = text.tooltips.get(&p.0) {
        let _ = controls.tile.clone().on_hover_text(tip);
        let _ = controls.star.clone().on_hover_text(tip);
    }
    if !form::measuring(ui) {
        if hovered && !over_star {
            shown.hover = Some(p.0.clone());
        }
        match controls.intent {
            ProfileCellIntent::Favorite => shown.requests.push(ProfileRequest { stamp: m.stamp, operation: ProfileOperation::Favorite(p.0.clone()) }),
            ProfileCellIntent::Apply => shown.requests.push(ProfileRequest { stamp: m.stamp, operation: ProfileOperation::Apply(p.0.clone()) }),
            ProfileCellIntent::None => {}
        }
    }
}
pub const KEYS: &[&str] = &[
    "Browse Profiles",
    "Favorites",
    "Recent",
    "Browse…",
    "Back to Edit",
    "Profile",
    "Add “{}” to Favorites",
    "Remove “{}” from Favorites",
    "Profiles",
    "Done",
    "Apply approximate style",
    "On",
    "Off",
    "Favorite",
];
mod group_header {
    use crate::theme::Tokens;
    use craft::behavior::{Metrics, Sense};
    use craft::ui::contract::{Bind, BindMut, Common, Component, Cx, Edit as _, EditResponse, MeasureCx, PaintUi, Pointer as _, Props as _, Role};
    use craft::ui::style::{ComponentStyle, FocusLook, StyleCx};
    use egui::{Color32, Galley, Stroke, Vec2, pos2, vec2};
    use std::sync::Arc;

    #[derive(Clone, Debug, PartialEq, ComponentStyle)]
    pub(super) struct HeaderStyle {
        #[style(metrics)]
        metrics: Metrics,
        #[style(focus)]
        focus: FocusLook,
    }

    #[derive(Component)]
    pub(super) struct ProfileGroupHeader<'a> {
        #[common]
        common: Common,
        open: Bind<'a, bool>,
        #[style_key]
        focus: Color32,
        label: Arc<Galley>,
        count: Arc<Galley>,
        ink: Color32,
        dim: Color32,
        opacity: f32,
    }

    impl<'a> ProfileGroupHeader<'a> {
        pub(super) fn new(ui: &egui::Ui, open: Bind<'a, bool>, label: &str, count: usize) -> Self {
            let t = Tokens::get(ui.ctx());
            Self {
                common: Common::new(),
                open,
                focus: t.accent,
                label: ui.painter().layout_no_wrap(label.to_string(), t.semibold(13.0), t.text_label),
                count: ui.painter().layout_no_wrap(count.to_string(), t.font(12.0), t.text_dim),
                ink: t.text_label,
                dim: t.text_dim,
                opacity: ui.opacity(),
            }
            .label(label.to_string())
        }
    }

    impl Component for ProfileGroupHeader<'_> {
        const ROLE: Role = Role::BUTTON;
        const PARTS: bool = false;
        const OVERLAYS: bool = false;
        type Style = HeaderStyle;
        type Output = EditResponse<bool>;

        fn style(_: &StyleCx<'_>, key: ProfileGroupHeaderStyleKey) -> HeaderStyle {
            HeaderStyle { metrics: Metrics::new(), focus: FocusLook::new(Stroke::new(2.0, key.focus), -2.0) }
        }
        fn measure(&mut self, _: &MeasureCx<'_, Self>) -> Vec2 {
            vec2(0.0, 32.0)
        }
        fn sense(&self) -> Sense {
            Sense::CLICK | Sense::FOCUS
        }
        fn bind(&mut self) -> Option<BindMut<'_, bool>> {
            Some(self.open.reborrow())
        }
        fn update(&mut self, cx: &mut Cx<'_, Self>) {
            if cx.activation().is_some() {
                cx.set(!cx.value().copied().unwrap_or(true));
            }
        }
        fn access(&self, access: &mut craft::ui::contract::Access, cx: &Cx<'_, Self>) {
            access.expanded(cx.value().copied().unwrap_or(true));
        }
        fn paint(&mut self, ui: &mut PaintUi<'_>, cx: &Cx<'_, Self>) {
            let r = cx.rect;
            let center = pos2(r.left() + 22.0, r.center().y);
            // Same 16pt chevron path and 1.2pt stroke as icons::paint, without a second widget.
            let offsets = if cx.value().copied().unwrap_or(true) {
                [vec2(-4.0, -2.0), vec2(0.0, 2.0), vec2(4.0, -2.0)]
            } else {
                [vec2(-2.0, -4.0), vec2(2.0, 0.0), vec2(-2.0, 4.0)]
            };
            let label_at = pos2(r.left() + 36.0, r.center().y - self.label.size().y / 2.0);
            let count_at = pos2(r.right() - 22.0 - self.count.size().x, r.center().y - self.count.size().y / 2.0);
            let text = |at, galley, color| egui::epaint::TextShape::new(at, galley, color).with_opacity_factor(self.opacity).into();
            ui.reserve_slot(cx.visible).extend(
                &cx.response.ctx,
                vec![
                    egui::Shape::line(offsets.map(|offset| center + offset).to_vec(), Stroke::new(1.2, self.ink.gamma_multiply(self.opacity))),
                    text(label_at, Arc::clone(&self.label), self.ink),
                    text(count_at, Arc::clone(&self.count), self.dim),
                ],
            );
        }
        fn finish(self, cx: Cx<'_, Self>) -> EditResponse<bool> {
            cx.edit_response()
        }
    }
}

mod cell_action {
    use craft::behavior::{Metrics, Sense};
    use craft::ui::contract::{Common, Component, Cx, Focus as _, NoValue, Outcome, PaintUi, Role};
    use craft::ui::style::{ComponentStyle, FocusLook, StyleCx};
    use egui::{Color32, Stroke};
    #[derive(Clone, Debug, PartialEq, ComponentStyle)]
    pub(super) struct ActionStyle {
        #[style(metrics)]
        metrics: Metrics,
        #[style(focus)]
        focus: FocusLook,
    }
    #[derive(Component)]
    pub(super) struct ProfileCellAction {
        #[common]
        common: Common,
        #[style_key]
        accent: Color32,
    }
    impl ProfileCellAction {
        pub(super) fn new(ui: &egui::Ui) -> Self {
            Self { common: Common::new(), accent: crate::theme::Tokens::get(ui.ctx()).accent }
        }
    }
    pub(super) struct ActionOutput {
        pub(super) response: egui::Response,
        pub(super) focus_visible: bool,
    }
    impl Outcome for ActionOutput {
        type Value = NoValue;
        fn response(&self) -> &egui::Response {
            &self.response
        }
    }
    impl Component for ProfileCellAction {
        const ROLE: Role = Role::BUTTON;
        const PARTS: bool = false;
        const OVERLAYS: bool = false;
        type Style = ActionStyle;
        type Output = ActionOutput;
        fn style(_: &StyleCx<'_>, key: ProfileCellActionStyleKey) -> ActionStyle {
            ActionStyle { metrics: Metrics::new(), focus: FocusLook::new(Stroke::new(2.0, key.accent), -2.0) }
        }
        fn sense(&self) -> Sense {
            Sense::CLICK | Sense::FOCUS
        }
        fn paint(&mut self, _: &mut PaintUi<'_>, _: &Cx<'_, Self>) {}
        fn finish(self, cx: Cx<'_, Self>) -> ActionOutput {
            ActionOutput { response: cx.response.clone(), focus_visible: cx.focus_visible() }
        }
    }
}

pub struct MenuShown {
    pub shown: Shown,
    pub browse: bool,
}
pub fn menu(ui: &mut egui::Ui, m: &ProfileBrowser, text: &Text) -> MenuShown {
    use craft::ui::contract::{Props as _, Show as _};
    use craft::ui::menu::{Menu, MenuItem};
    let mut out = MenuShown { shown: Shown::default(), browse: false };
    let real = !form::measuring(ui);
    let cur = m.applied.as_str();
    let mut pick: (Option<String>, Option<String>) = (None, None);
    let info = |id: &str| m.groups.iter().flat_map(|g| &g.entries).find(|p| p.0 == id);
    let item = |ui: &mut egui::Ui, key: &str, id: &str, name: &str, pick: &mut (Option<String>, Option<String>)| {
        let row = MenuItem::new(text.name(id, name).to_string()).id_salt(("profile-row", m.stamp.photo, key, id)).entry_checked(id == cur).show(ui);
        if !form::measuring(ui) {
            crate::registry::register_response(format!("profileMenu:{key}:{id}"), row.response.rect, &row.response);
            if row.ran {
                pick.0 = Some(id.into());
            }
            if row.response.hovered() {
                pick.1 = Some(id.into());
            }
        }
    };
    let favorites: Vec<_> = m.favorites.iter().filter_map(|id| info(id)).map(|p| (p.0.as_str(), p.1.as_str())).collect();
    let recent: Vec<_> = m.recent.iter().map(|p| (p.0.as_str(), p.1.as_str())).collect();
    for (title, key, list) in [("Favorites", "fav", favorites), ("Recent", "recent", recent)] {
        if list.is_empty() {
            continue;
        }
        let _ = MenuItem::heading(text.labels.text(title).to_owned()).id_salt(("profile-heading", key)).show(ui);
        for (id, name) in list {
            item(ui, key, id, name, &mut pick);
        }
        craft::ui::display::Divider::horizontal().show(ui);
    }
    for g in m.groups.iter().filter(|g| g.tag != "fav") {
        let group = text.groups.get(&(g.title.clone(), g.imported)).map_or(g.title.as_str(), String::as_str);
        let row = ui.push_id((if g.imported { "profile-lut-group" } else { "profile-group" }, g.title.as_str()), |ui| {
            Menu::submenu_row(ui, group.to_owned(), |ui, _| {
                for p in &g.entries {
                    item(ui, "group", &p.0, &p.1, &mut pick);
                }
                publish_level(ui, 2);
            })
        });
        if real {
            crate::registry::register_response(
                format!("profileMenu:{}:{}", if g.imported { "lutGroupMenu" } else { "groupMenu" }, g.title),
                row.inner.response.rect,
                &row.inner.response,
            );
        }
    }
    craft::ui::display::Divider::horizontal().show(ui);
    if let Some(name) = m.applied_name.as_deref() {
        let key = if m.favorites.iter().any(|p| p == cur) { "Remove “{}” from Favorites" } else { "Add “{}” to Favorites" };
        let label = text.labels.format(key, &[("", text.name(cur, name).into())]);
        if crate::menus::menu_row(ui, ("profile-toggle-favorite", m.stamp.photo), Some("profileMenu:toggleFavorite"), &label, None, false, true) {
            out.shown.requests.push(ProfileRequest { stamp: m.stamp, operation: ProfileOperation::Favorite(cur.into()) });
        }
    }
    if crate::menus::menu_row(ui, ("profile-browse", m.stamp.photo), Some("profileMenu:browse"), text.labels.text("Browse…"), None, false, true) {
        out.browse = true;
    }
    if !real {
        return MenuShown { shown: Shown::default(), browse: false };
    }
    publish_level(ui, 1);
    out.shown.hover = pick.1;
    out.shown.pointer_inside = true;
    if let Some(id) = pick.0 {
        out.shown.requests.push(ProfileRequest { stamp: m.stamp, operation: ProfileOperation::Choose(id) });
    }
    out
}
fn publish_level(ui: &egui::Ui, depth: usize) {
    if !form::measuring(ui) {
        crate::registry::register(ui, format!("menu-level:{depth}"), ui.min_rect().intersect(ui.clip_rect().expand2(vec2(0., 16.))));
    }
}

/// Classic header and selected-profile name use the same independent chrome and text.
pub fn classic_header(ui: &mut egui::Ui, name: &str, text: &Text) -> bool {
    use egui::Align2;
    let t = Tokens::get(ui.ctx());
    let (hr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.), Sense::hover());
    let mut back = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(hr.min + vec2(12., 9.), vec2(28., 28.))));
    let clicked =
        crate::icon_button::show(&mut back, "profilesBack", Icon::ChevronLeft, vec2(28., 28.), false, true, text.labels.text("Back to Edit"))
            .clicked();
    ui.painter().text(pos2(hr.left() + 46., hr.center().y + 2.), Align2::LEFT_CENTER, text.labels.text("Profiles"), t.semibold(15.), t.text);
    crate::panel::divider(ui);
    let (cr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
    ui.painter().text(pos2(cr.left() + 24., cr.center().y), Align2::LEFT_CENTER, text.labels.text("Profile"), t.font(13.), t.text_dim);
    let g = crate::one_line(ui.painter(), name, t.font(14.), t.text_label, cr.width() - 108.);
    ui.painter().galley(pos2(cr.left() + 84., cr.center().y - g.size().y / 2.), g, t.text_label);
    clicked && !form::measuring(ui)
}

/// Profile opener, inline browser toggle, and the complete SDK menu share one photo model.
pub struct PickerShown {
    pub menu: Option<MenuShown>,
    pub browse: bool,
}
pub fn picker(ui: &mut egui::Ui, m: &ProfileBrowser, text: &Text, workspace: bool, browsing: bool) -> PickerShown {
    use craft::ui::contract::ShowContainer as _;
    use craft::ui::contract::overlay::Trigger;
    let t = Tokens::get(ui.ctx());
    let mut out = PickerShown { menu: None, browse: false };
    egui::Frame::NONE.inner_margin(egui::Margin { left: 14, right: 14, top: 3, bottom: 3 }).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(text.labels.text("Profile")).font(t.font(13.)).color(t.text_dim));
            let name = text.names.get(&m.applied).map_or("Color", String::as_str);
            let max = ui.available_width() - 28. - ui.spacing().item_spacing.x;
            let response = crate::value_menu::dropdown_within(ui, "profile", name, t.font(if workspace { 12.5 } else { 15. }), t.text_label, max);
            if !form::measuring(ui) {
                craft::ui::menu::Menu::new(text.labels.text("Profile").to_owned())
                    .id_salt(("profile-menu", Some(m.stamp.photo.id)))
                    .opened_by(&response, Trigger::Click)
                    .show(ui, |ui, _| {
                        out.menu = Some(menu(ui, m, text));
                    });
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::icon_button::show(
                    ui,
                    "profileBrowser",
                    Icon::ProfileGrid,
                    vec2(28., 28.),
                    browsing,
                    true,
                    text.labels.text("Browse Profiles"),
                )
                .clicked()
                    && !form::measuring(ui)
                {
                    out.browse = true;
                }
            });
        });
    });
    out
}
