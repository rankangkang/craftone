//! Window ▸ Bursts: Assisted Culling's bursts among the photos in view, as rows of thumbnails.
//!
//! Dragging a photo or a burst and dropping it on a slot, on *New burst* or on *Not in a burst* is
//! resolved by the pure `workspace-api` plan and reported as one typed action. Thumbnails come from
//! the host as `(TextureId, Vec2)`; no renderer or catalog lives here.

use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, TextureId, Ui, Vec2, pos2, vec2};
use lightcraft_workspace_api::bursts::{self as api, Action, All, Drag, Flag, LAST, PhotoInfo, Selection, Shown, Target};

use crate::{
    form,
    icons::{Icon, paint},
    labels::Labels,
    panel,
    theme::Tokens,
};

/// Thumbnail cells: side, gap, row inset.
pub const CELL: f32 = 68.0;
pub const GAP: f32 = 6.0;
pub const INSET: f32 = 20.0;
/// A burst's title row.
pub const TITLE_H: f32 = 30.0;

/// The display strings painted by the Bursts panel.
pub const KEYS: &[&str] = &[
    "Bursts",
    "Photo → Assisted Culling… groups look-alike shots into bursts. They show here to put right by hand.",
    "Drag a photo to its place: the first of a burst is its pick. Drag one into another burst, or a burst by its title onto another to merge them.",
    "Burst",
    "{n} photo{}",
    "Pick",
    "Focus",
    "New burst",
    "Not in a burst",
    "Run Assisted Culling on it first",
    "Run Assisted Culling on these photos first",
    "Merge into this burst",
    "Make it the pick",
    "Put first: the first is the pick",
    "Move here",
    "Move to this burst",
    "Take out of its burst",
];

/// One Bursts panel pass: the cached grouping and the photos currently dragged.
pub struct Model {
    pub shown: Shown,
    pub all: All,
    pub drag: Option<Drag>,
}

/// Host slots for the cached grouping, thumbnail textures and drag feedback.
pub trait Host {
    fn auto_scroll(&mut self, _ui: &Ui) {}
    fn photo(&mut self, id: u64) -> Option<PhotoInfo>;
    fn thumbnail(&mut self, id: u64, cell_px: usize) -> Option<(TextureId, Vec2)>;
    fn drag_hint(&mut self, ctx: &egui::Context, text: String);
}

/// Typed actions emitted by this pass.
#[derive(Default)]
pub struct Output {
    pub actions: Vec<Action>,
}

type Drop = Option<(Target, Option<Rect>)>;

fn fit_texture_rect(area: Rect, size: Vec2) -> Rect {
    let (w, h) = (size.x.max(1.0), size.y.max(1.0));
    let scale = (area.width() / w).min(area.height() / h);
    Rect::from_center_size(area.center(), vec2(w * scale, h * scale))
}

struct View<'a> {
    ui: &'a mut Ui,
    t: &'a Tokens,
    text: &'a Labels,
    host: &'a mut dyn Host,
    output: &'a mut Output,
}

/// Draw the Bursts panel and return the typed actions for this pass.
pub fn panel(ui: &mut Ui, model: &Model, host: &mut dyn Host, text: &Labels) -> Output {
    let t = Tokens::get(ui.ctx());
    let mut output = Output::default();
    egui::ScrollArea::vertical().id_salt("bursts-scroll").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if !form::measuring(ui) {
            host.auto_scroll(ui);
        }
        panel::header(ui, text.text("Bursts"));
        let dragging = model.drag.is_some();
        let pointer = ui.input(|i| i.pointer.latest_pos()).filter(|p| ui.clip_rect().contains(*p));
        let mut target: Drop = None;
        let width = ui.available_width();
        let explain = if model.shown.is_empty() {
            "Photo → Assisted Culling… groups look-alike shots into bursts. They show here to put right by hand."
        } else {
            "Drag a photo to its place: the first of a burst is its pick. Drag one into another burst, or a burst by its title onto another to merge them."
        };
        egui::Frame::NONE.inner_margin(egui::Margin { left: INSET as i8, right: INSET as i8, top: 0, bottom: 10 }).show(ui, |ui| {
            ui.set_width(width - 2.0 * INSET);
            ui.label(egui::RichText::new(text.text(explain)).color(t.text_dim).size(12.0));
        });
        let mut view = View { ui, t: &t, text, host, output: &mut output };
        for (k, (g, photos)) in model.shown.iter().enumerate() {
            view.burst_rows(model, (k, *g, photos), pointer, dragging, &mut target);
        }
        if !model.shown.is_empty() || dragging {
            view.drop_zones(pointer, dragging, &mut target);
        }
        if let Some(drag) = &model.drag
            && let Some((tgt, mark)) = target
        {
            view.drop_on(model, drag, tgt, mark);
        }
        view.ui.add_space(12.0);
    });
    output
}

impl View<'_> {
    fn burst_rows(&mut self, model: &Model, (k, g, photos): (usize, u32, &[u64]), pointer: Option<egui::Pos2>, dragging: bool, target: &mut Drop) {
        let width = self.ui.available_width();
        let cols = (((width - 2.0 * INSET + GAP) / (CELL + GAP)).floor() as usize).max(1);
        let title = self.burst_title(model, (k, g, photos.len()), pointer, dragging, target);
        let n = photos.len();
        let rows = n.div_ceil(cols);
        let (area, _) = self.ui.allocate_exact_size(vec2(width, rows as f32 * (CELL + GAP) + GAP), Sense::hover());
        let cell_at = |i: usize| {
            let (r, c) = (i / cols, i % cols);
            Rect::from_min_size(pos2(area.left() + INSET + c as f32 * (CELL + GAP), area.top() + r as f32 * (CELL + GAP)), vec2(CELL, CELL))
        };
        for (i, id) in photos.iter().enumerate() {
            let r = cell_at(i);
            if let Some(badge) = self.photo_cell(*id, r) {
                form::register(self.ui, format!("burstPick:{g}"), badge);
            }
            if let Some(p) = pointer
                && r.expand(GAP / 2.0).contains(p)
            {
                let slot = if p.x < r.center().x { i } else { i + 1 };
                let edge = if slot == i { r.left() - GAP / 2.0 } else { r.right() + GAP / 2.0 };
                *target = Some((
                    Target::Burst { group: g, slot, before: slot == i },
                    Some(Rect::from_min_max(pos2(edge - 1.5, r.top()), pos2(edge + 1.5, r.bottom()))),
                ));
            }
        }
        if target.is_none()
            && let Some(p) = pointer
            && area.contains(p)
        {
            let last = cell_at(n.saturating_sub(1));
            *target = Some((
                Target::Burst { group: g, slot: LAST, before: false },
                Some(Rect::from_min_max(pos2(last.right() + GAP / 2.0 - 1.5, last.top()), pos2(last.right() + GAP / 2.0 + 1.5, last.bottom()))),
            ));
        }
        if dragging && matches!(target, Some((Target::Burst { group, .. }, _)) if *group == g) {
            self.ui.painter().rect_stroke(
                title.union(area).shrink2(vec2(8.0, 1.0)),
                4.0,
                Stroke::new(1.0, self.t.accent.gamma_multiply(0.6)),
                StrokeKind::Inside,
            );
        }
    }

    fn burst_title(&mut self, model: &Model, (k, g, n): (usize, u32, usize), pointer: Option<egui::Pos2>, dragging: bool, target: &mut Drop) -> Rect {
        let width = self.ui.available_width();
        let sense = if form::measuring(self.ui) { Sense::hover() } else { Sense::click_and_drag() };
        let (title, resp) = self.ui.allocate_exact_size(vec2(width, TITLE_H), sense);
        form::register(self.ui, format!("burst:{g}"), title);
        let p = self.ui.painter();
        let name = format!("{} {}", self.text.text("Burst"), k + 1);
        p.text(pos2(title.left() + INSET, title.center().y), Align2::LEFT_CENTER, name, self.t.semibold(12.5), self.t.text);
        let count = self.text.format("{n} photo{}", &[("n", n.to_string()), ("", if n == 1 { String::new() } else { "s".to_owned() })]);
        p.text(pos2(title.right() - INSET, title.center().y), Align2::RIGHT_CENTER, count, self.t.font(11.5), self.t.text_dim);
        if !form::measuring(self.ui) {
            if resp.hovered() && !dragging {
                self.ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }
            if resp.drag_started() {
                self.output.actions.push(Action::StartDrag(model.all.get(&g).cloned().unwrap_or_default()));
            }
        }
        if pointer.is_some_and(|p| title.contains(p)) {
            *target = Some((Target::Burst { group: g, slot: LAST, before: false }, None));
        }
        title
    }

    fn drop_zones(&mut self, pointer: Option<egui::Pos2>, dragging: bool, target: &mut Drop) {
        let width = self.ui.available_width();
        self.ui.add_space(8.0);
        for (key, label, tgt) in [("burst:new", "New burst", Target::New), ("burst:none", "Not in a burst", Target::Nowhere)] {
            let (row, _) = self.ui.allocate_exact_size(vec2(width, 40.0), Sense::hover());
            let zone = row.shrink2(vec2(INSET, 4.0));
            form::register(self.ui, key, zone);
            let over = dragging && pointer.is_some_and(|p| zone.contains(p));
            let stroke = if over { Stroke::new(1.5, self.t.accent) } else { Stroke::new(1.0, self.t.divider) };
            self.ui.painter().rect_stroke(zone, 6.0, stroke, StrokeKind::Inside);
            self.ui.painter().text(
                zone.center(),
                Align2::CENTER_CENTER,
                self.text.text(label),
                self.t.font(12.0),
                if over { self.t.text } else { self.t.text_dim },
            );
            if over {
                *target = Some((tgt, None));
            }
        }
    }

    fn photo_cell(&mut self, id: u64, r: Rect) -> Option<Rect> {
        if form::measuring(self.ui) {
            return None;
        }
        let photo = self.host.photo(id)?;
        let pick = photo.pick;
        let resp = self.ui.interact(r, egui::Id::unique(("burst-photo", id)), Sense::click_and_drag());
        form::register(self.ui, format!("burstPhoto:{id}"), r);
        let cell_px = (CELL * self.ui.ctx().pixels_per_point()).ceil() as usize;
        let texture = self.host.thumbnail(id, cell_px);
        let p = self.ui.painter();
        p.rect_filled(r, 3.0, Color32::from_gray(30));
        let shown = match texture {
            Some((tex, size)) => {
                let fit = fit_texture_rect(r, size);
                p.image(tex, fit, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                fit
            }
            None => r,
        };
        if photo.flag == Flag::Reject {
            p.rect_filled(shown, 0.0, Color32::from_black_alpha(110));
        }
        match photo.selection {
            Selection::Active => {
                p.rect_stroke(shown, 0.0, Stroke::new(2.0, Color32::WHITE), StrokeKind::Outside);
            }
            Selection::Selected => {
                p.rect_stroke(shown, 0.0, Stroke::new(2.0, Color32::from_gray(170)), StrokeKind::Outside);
            }
            Selection::None => {}
        }
        let badge = pick.then(|| {
            let g = p.layout_no_wrap(self.text.text("Pick").to_owned(), self.t.semibold(9.5), Color32::WHITE);
            let badge = Rect::from_min_size(r.min + vec2(3.0, 3.0), vec2(g.size().x + 10.0, 14.0));
            p.rect_filled(badge, 7.0, self.t.accent);
            p.galley(pos2(badge.left() + 5.0, badge.center().y - g.size().y / 2.0), g, Color32::WHITE);
            badge
        });
        if photo.flag == Flag::Pick {
            paint(p, Rect::from_min_size(pos2(r.right() - 16.0, r.bottom() - 16.0), vec2(13.0, 13.0)), Icon::FlagPick, self.t.pick);
        }
        let resp = resp.on_hover_text(format!("{} · {} {}", photo.file_name, self.text.text("Focus"), photo.focus));
        if resp.clicked() {
            self.output.actions.push(Action::Select(id));
        }
        if resp.drag_started() {
            self.output.actions.push(Action::StartDrag(vec![id]));
        }
        badge
    }

    fn drop_on(&mut self, model: &Model, drag: &Drag, target: Target, mark: Option<Rect>) {
        let real = !form::measuring(self.ui);
        let plan = api::plan(&model.all, &model.shown, &drag.ids, drag.from_group, drag.scored, target);
        let released = real && self.ui.input(|i| i.pointer.any_released());
        if plan.refused {
            if real {
                self.ui.ctx().set_cursor_icon(egui::CursorIcon::NotAllowed);
                self.host.drag_hint(self.ui.ctx(), self.text.text(plan.hint.text()).to_owned());
                if released {
                    self.output.actions.push(Action::Drop { ids: drag.ids.clone(), target });
                }
            }
            return;
        }
        if let Some(mark) = mark {
            self.ui.painter().rect_filled(mark, 1.5, self.t.accent);
        }
        if real {
            self.host.drag_hint(self.ui.ctx(), self.text.text(plan.hint.text()).to_owned());
            if released {
                self.output.actions.push(Action::Drop { ids: drag.ids.clone(), target });
            }
        }
    }
}
