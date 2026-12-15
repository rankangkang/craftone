//! Fixed-column layout. Floating docks and panel contents stay with the SDK.
use super::Palette;
use egui::{Rect, Sense, Stroke, Ui, pos2, vec2};

#[derive(Clone, Copy)]
pub struct Width {
    pub min: f32,
    pub max: f32,
    pub default: f32,
}
impl Width {
    fn clamp(self, w: f32) -> f32 {
        if w.is_finite() { w.clamp(self.min, self.max) } else { self.default }
    }
}

pub struct Columns {
    pub left: Option<Rect>,
    pub right: Option<Rect>,
    pub browser: Option<Rect>,
    pub canvas: Rect,
}

// Leave the same space for the photo when deciding whether to split and
// when actually sizing both inspectors. The ordinary docking minimum is
// for a single column and makes the photo too small beside two of them.
const PHOTO_WITH_BROWSER: f32 = 480.;
const BROWSER_MIN: f32 = 200.;
const BROWSER_WIDTH: f32 = 234.;
const AUXILIARY_WIDTH: f32 = 334.;

pub fn fits_browser(width: f32, auxiliary: bool, left: bool, right_width: f32, limits: [Width; 2]) -> bool {
    let browser = if auxiliary {
        AUXILIARY_WIDTH
    } else if left {
        BROWSER_WIDTH
    } else {
        BROWSER_MIN
    };
    let panels = if left { limits[0].min + limits[1].clamp(right_width) + 9. } else { limits[1].min + 6. };
    width >= PHOTO_WITH_BROWSER + browser + panels
}

pub fn columns(mut mat: Rect, left: bool, right: bool, widths: [f32; 2], limits: [Width; 2], secondary: bool, auxiliary: bool) -> Columns {
    let extra = if secondary && auxiliary {
        AUXILIARY_WIDTH
    } else if secondary {
        (mat.width() - PHOTO_WITH_BROWSER - limits[1].clamp(widths[1]) - 6.).clamp(BROWSER_MIN, BROWSER_WIDTH)
    } else {
        0.
    };
    let available = (mat.width() - 160.).max(0.);
    let rw = if secondary {
        limits[1].clamp(widths[1]).min((mat.width() - extra - PHOTO_WITH_BROWSER - 6.).max(limits[1].min))
    } else if right {
        limits[1].clamp(widths[1]).min((available - if left { limits[0].min } else { 0. }).max(limits[1].min)).min(mat.width() * 0.72)
    } else {
        0.
    };
    let lw = if secondary && left {
        let room = mat.width() - rw - extra - PHOTO_WITH_BROWSER - 9.;
        limits[0].clamp(widths[0]).min(room.max(limits[0].min))
    } else if left {
        limits[0].clamp(widths[0]).min((available - rw).max(0.))
    } else {
        0.
    };

    let mut panes = Columns { left: None, right: None, browser: None, canvas: mat };
    if lw > 0. {
        let mut rect = mat;
        rect.max.x = rect.left() + lw;
        panes.left = Some(rect);
        mat.min.x = rect.right() + 3.;
    }
    if rw > 0. {
        let mut rect = mat;
        rect.min.x = rect.right() - rw;
        mat.max.x = rect.left() - 3.;
        if secondary {
            let mut browser = mat;
            browser.min.x = browser.right() - extra;
            panes.browser = Some(browser);
            mat.max.x = browser.left() - 2.;
        }
        panes.right = Some(rect);
    }

    panes.canvas = mat;
    panes
}
impl Columns {
    pub fn seam(&self, left: bool) -> Option<Rect> {
        let side = if left { self.left? } else { self.right? };
        let x = if left { side.right() + 1.5 } else { side.left() - 1.5 };
        Some(Rect::from_center_size(pos2(x, side.center().y), vec2(7., side.height())))
    }
}
pub fn resize(ui: &mut Ui, t: &Palette, r: Rect, left: bool, limits: Width, width: f32, label: &str) -> (egui::Response, Option<f32>) {
    let x = r.center().x;
    let mat = r;
    let id = if left { "leftWidth" } else { "rightWidth" };
    let grip = ui.interact(r, ui.make_persistent_id(id), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
    grip.widget_info(|| egui::WidgetInfo::slider(true, width.into(), label));
    let active = grip.hovered() || grip.dragged() || grip.has_focus();
    ui.painter().vline(x, mat.y_range(), Stroke::new(2., if active { t.accent } else { t.divider }));
    let direction = if left { 1. } else { -1. };
    ui.painter().vline(x - direction, mat.y_range(), Stroke::new(1., t.button));
    let (inc, dec) = accessibility_nudge(ui, &grip);
    let keys = if grip.has_focus() {
        ui.input_mut(|i| {
            let axis = |i: &mut egui::InputState, key| if i.consume_key(egui::Modifiers::NONE, key) { 10. } else { 0. };
            axis(i, egui::Key::ArrowRight) - axis(i, egui::Key::ArrowLeft)
        })
    } else {
        0.
    };
    let delta = if inc {
        10.
    } else if dec {
        -10.
    } else {
        (grip.drag_delta().x + keys) * direction
    };
    if delta != 0. || grip.double_clicked() {
        let new = if grip.double_clicked() { limits.default } else { limits.clamp(width + delta) };
        (grip, Some(new))
    } else {
        (grip, None)
    }
}
pub(crate) fn accessibility_nudge(ui: &Ui, resp: &egui::Response) -> (bool, bool) {
    ui.input(|i| {
        i.events.iter().fold((false, false), |(inc, dec), e| match e {
            egui::Event::AccessKitActionRequest(r) if r.target_node == resp.id.accesskit_id() => {
                (inc || r.action == egui::accesskit::Action::Increment, dec || r.action == egui::accesskit::Action::Decrement)
            }
            _ => (inc, dec),
        })
    })
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Folding {
    pub compact: bool,
    pub shelf_was_open: bool,
    pub folded_info: bool,
    pub room_for_pair: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Inspector {
    Info,
    Hidden,
    Other,
}

pub struct Fit {
    pub width: f32,
    pub browser: bool,
    pub library: bool,
    pub arranging: bool,
    pub wide_view: bool,
    pub empty: bool,
    pub hidden: bool,
    pub standard: bool,
}
impl Folding {
    pub fn adapt(&mut self, fit: Fit, mut left: bool, mut right: Inspector) -> (bool, Inspector) {
        let narrow = fit.width <= 1000. || fit.browser;
        let fold_info = fit.library && !fit.arranging && (fit.wide_view || fit.width < 1100. || fit.empty);
        let can_fold = right == Inspector::Info && !self.room_for_pair && fit.standard;
        if !fit.hidden && (fold_info != self.room_for_pair || (!fold_info && self.folded_info)) {
            self.room_for_pair = fold_info;
            if fold_info && can_fold {
                self.folded_info = true;
                right = Inspector::Hidden;
            } else if !fold_info && std::mem::take(&mut self.folded_info) && right == Inspector::Hidden {
                right = Inspector::Info;
            }
        }
        // Defer automatic shelf changes until the saved layout is visible again.
        if !fit.hidden {
            if narrow && !self.compact {
                self.shelf_was_open |= left;
                left = false;
            } else if !narrow && std::mem::take(&mut self.shelf_was_open) {
                left = true;
            } else if narrow && left {
                // Opening the sidebar explicitly at this width returns it to the user's control.
                self.shelf_was_open = false;
            }
            self.compact = narrow;
        }
        (left, right)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Grid,
    Loupe,
    Compare(Option<u64>),
    Other,
}

pub fn restore_focus(ctx: &egui::Context, surface: Surface, id: u64) {
    let target = match surface {
        Surface::Grid => Some(egui::Id::unique(("cell", id))),
        Surface::Loupe => Some(egui::Id::unique("loupe")),
        Surface::Compare(left) => left.map(|a| egui::Id::unique(("cull-tile", u8::from(a != id), id))),
        Surface::Other => None,
    };
    if let Some(target) = target {
        ctx.memory_mut(|m| m.request_focus(target));
    }
}

/// State which must never be serialized with the two panel arrangements.
#[derive(Default, Clone, Debug)]
pub struct Navigation {
    pub strip: crate::film::Strip,
    pub focus_photo: bool,
    pub compact: bool,
    pub room_for_pair: bool,
    pub arrange: bool,
    grid_return: Option<(lightcraft_workspace_api::PhotoRef, f32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Library,
    Develop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Switch {
    pub exchange: bool,
    pub finish_edit: bool,
    pub close_auxiliary: bool,
    pub restore_panels: bool,
    pub remember_grid: bool,
}

impl Switch {
    pub fn plan(current: Mode, target: Mode, active: bool, grid: bool, editing: bool, hidden: bool) -> Option<Self> {
        if target == Mode::Develop && !active {
            return None;
        }
        let exchange = current != target;
        Some(Self {
            exchange,
            finish_edit: exchange && editing,
            close_auxiliary: exchange && target == Mode::Library,
            restore_panels: exchange && hidden,
            remember_grid: exchange && grid && target == Mode::Develop,
        })
    }
}

impl Navigation {
    pub fn switch(&mut self, plan: Switch, active: Option<lightcraft_workspace_api::PhotoRef>, scroll: Option<f32>) {
        if !plan.exchange {
            return;
        }
        self.arrange = false;
        self.focus_photo = true;
        self.compact = false;
        self.room_for_pair = false;
        self.strip = Default::default();
        if plan.remember_grid {
            self.grid_return = active.zip(scroll);
        }
    }
    pub fn restore(&mut self, active: Option<lightcraft_workspace_api::PhotoRef>, same_source: bool) -> Option<f32> {
        let (old, offset) = self.grid_return.take()?;
        (same_source && Some(old) == active).then_some(offset)
    }
}

/// Per-surface settings shared by the original shell and the photo workspace.
#[derive(Clone, Copy)]
pub struct Presentation {
    pub contact_sheet: bool,
    pub workspace_controls: bool,
    pub standard_shelves: bool,
    pub active_priority: u32,
    pub visible_priority: u32,
    pub header_size: f32,
}
impl Presentation {
    pub fn new(workspace: bool, arranging: bool) -> Self {
        Self {
            contact_sheet: workspace,
            workspace_controls: workspace,
            standard_shelves: workspace && !arranging,
            active_priority: if workspace { 10 } else { 0 },
            visible_priority: if workspace { 8 } else { 10 },
            header_size: if workspace { 12. } else { 15. },
        }
    }
}

/// Leave the narrow comparison header to navigation until the field is requested.
pub fn search_field(r: Rect, library: bool, comparing: bool, editing: bool) -> Option<Rect> {
    let visible = editing || (library && (!comparing || r.width() > 760.));
    if !visible || r.width() <= 490. {
        return None;
    }
    let width = (r.width() * 0.26).clamp(120., 260.);
    Some(Rect::from_center_size(egui::pos2(r.right() - width / 2. - 32., r.center().y), egui::vec2(width, 26.)))
}
pub fn grid_search_field(r: Rect) -> Rect {
    Rect::from_center_size(egui::pos2(r.center().x - 16., r.top() + 49.), egui::vec2((r.width() - 36.).clamp(32., 440.), 25.))
}
pub fn search_change<'a>(library: u64, before: &str, after: &'a str) -> Option<lightcraft_workspace_api::Search<'a>> {
    (before != after).then_some(lightcraft_workspace_api::Search { library, text: after })
}
