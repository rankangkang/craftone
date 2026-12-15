//! File review, keyed by the row in the current import dialog. Only visible
//! rows (and an explicit focus jump) need text, textures or accessibility nodes.
use crate::Palette;
use egui::{Color32, Rect, Sense, Stroke, StrokeKind, Vec2, pos2, vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Navigation {
    All,
    Focus(usize),
}

fn import_cell(i: usize) -> egui::Id {
    egui::Id::unique(("import-cell", i))
}

// Read the last focused index, but only act if the tile still owns real focus.
// In particular Cmd+A in a destination or keyword field must stay a text edit.
pub fn grid_keys(ui: &mut egui::Ui, count: usize, cols: usize) -> Option<Navigation> {
    use egui::{Key, Modifiers};
    let i = ui.data(|data| data.get_temp::<usize>(egui::Id::unique("import-grid-focus")))?;
    if !ui.is_enabled() || i >= count || !ui.memory(|m| m.has_focus(import_cell(i))) {
        return None;
    }
    let end = count - 1;
    let cols = cols.max(1);
    if ui.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::A)) {
        return Some(Navigation::All);
    }
    let target = ui.input_mut(|input| {
        let mut pressed = |key| input.consume_key(Modifiers::NONE, key);
        if pressed(Key::ArrowLeft) {
            Some(i.saturating_sub(1))
        } else if pressed(Key::ArrowRight) {
            Some((i + 1).min(end))
        } else if pressed(Key::ArrowUp) {
            Some(i.checked_sub(cols).unwrap_or(i))
        } else if pressed(Key::ArrowDown) {
            Some(if i / cols < end / cols { (i + cols).min(end) } else { i })
        } else if pressed(Key::Home) {
            Some(0)
        } else if pressed(Key::End) {
            Some(end)
        } else {
            None
        }
    })?;
    ui.memory_mut(|m| {
        m.move_focus(egui::FocusDirection::None);
        m.request_focus(import_cell(target));
    });
    Some(Navigation::Focus(target))
}

pub struct Candidate<'a> {
    pub index: usize,
    pub name: &'a str,
    pub label: &'a str,
    pub tip: &'a str,
    pub badge: Option<&'a str>,
    pub enabled: bool,
    pub checked: bool,
    pub texture: Option<(egui::TextureId, [usize; 2])>,
}
/// A click returns whether to extend the range. Measuring never consumes input.
pub fn candidate(ui: &mut egui::Ui, t: &Palette, c: Candidate<'_>, rect: Rect, workspace: bool, measuring: bool) -> Option<bool> {
    let i = c.index;
    let ok = c.enabled;
    let on = c.checked && ok;
    let img = Rect::from_min_size(rect.min, vec2(rect.width(), rect.width()));
    let clicked = if measuring {
        None
    } else {
        let resp = ui.interact(img, import_cell(i), Sense::click());
        if resp.clicked() {
            resp.request_focus();
        }
        if resp.has_focus() {
            ui.data_mut(|data| data.insert_temp(egui::Id::unique("import-grid-focus"), i));
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(resp.id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() })
            });
        }
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, ok, on, c.label));
        resp.on_hover_text(c.tip).clicked().then(|| ui.input(|input| input.modifiers.shift))
    };
    let p = ui.painter();

    p.rect_filled(img, if workspace { 0. } else { 3. }, if workspace && on { t.button } else { t.skeleton });
    if let Some((texture, [tw, th])) = c.texture {
        let s = ((img.width() - 8.0) / tw as f32).min((img.height() - 8.0) / th as f32);
        let fit = Rect::from_center_size(img.center(), vec2(tw as f32 * s, th as f32 * s));
        let tint = if ok { Color32::WHITE } else { Color32::from_gray(110) };
        p.image(texture, fit, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
    }
    if on {
        p.rect_stroke(img, 3.0, Stroke::new(2.0, t.accent), StrokeKind::Inside);
    }
    // checkbox
    let cb = Rect::from_min_size(img.min + vec2(6.0, 6.0), vec2(16.0, 16.0));
    let mark = if workspace { crate::material::primary_ink() } else { Color32::WHITE };
    let fill = if workspace { crate::material::primary_face() } else { t.accent };
    p.rect(
        cb,
        2.0,
        if on { fill } else { Color32::from_black_alpha(150) },
        Stroke::new(1.0, if workspace && on { mark } else { Color32::from_gray(200) }),
        StrokeKind::Inside,
    );
    if on {
        p.line_segment([cb.left_center() + vec2(3.5, 0.5), cb.center_bottom() + vec2(-1.0, -4.0)], Stroke::new(2.0, mark));
        p.line_segment([cb.center_bottom() + vec2(-1.0, -4.0), cb.right_top() + vec2(-3.5, 4.0)], Stroke::new(2.0, mark));
    }
    if let Some(b) = c.badge {
        let mut label = egui::text::LayoutJob::simple_singleline(b.to_string(), t.semibold(10.0), Color32::WHITE);
        label.wrap.max_width = (img.width() - 16.0).max(1.0);
        label.wrap.max_rows = 1;
        let g = p.layout_job(label);
        let br = badge_rect(img, cb, g.size());
        p.rect_filled(br, 3.0, Color32::from_rgba_unmultiplied(170, 60, 50, 220));
        p.galley(br.min + vec2(4.0, 2.0), g, Color32::WHITE);
    }
    let color = if ok { t.text_label } else { t.text_dim };
    let mut name = egui::text::LayoutJob::simple_singleline(c.name.to_string(), t.font(10.5), color);
    name.wrap.max_width = (rect.width() - 4.0).max(1.0);
    name.wrap.max_rows = 1;
    let name = p.layout_job(name);
    p.galley(pos2(rect.left() + 2.0, img.bottom() + 2.0), name, color);
    clicked.filter(|_| ok)
}

/// Where a cell's badge goes: top right, or under the checkbox when the text is too wide to sit
/// beside it — drawn over the checkbox it hid it (issue #1285).
pub fn badge_rect(img: Rect, cb: Rect, text: Vec2) -> Rect {
    let size = text + vec2(8.0, 4.0);
    let left = img.right() - size.x - 4.0;
    let top = if left < cb.right() + 4.0 { cb.bottom() + 4.0 } else { img.top() + 6.0 };
    Rect::from_min_size(pos2(left, top), size)
}

use lightcraft_workspace_api::files::{CheckedFile, NameExample, OutputLine, Placement};
pub fn example(ui: &mut egui::Ui, ink: Color32, name: &NameExample) -> egui::Response {
    let caption = format!("{} → {}", name.source, name.destination);
    ui.add(egui::Label::new(egui::RichText::new(&caption).color(ink)).truncate()).on_hover_text(caption)
}
pub fn output(ui: &mut egui::Ui, line: OutputLine<'_>, fallback: &str) -> egui::Response {
    match line {
        OutputLine::Failure(name, message) => ui.add(egui::Label::new(format!("{} — {message}", name.unwrap_or(fallback))).wrap()),
        OutputLine::Path(path) => ui.add(egui::Label::new(path).wrap()),
    }
}
pub fn checked_row(ui: &mut egui::Ui, t: &Palette, row: &CheckedFile, labels: [&str; 5], error: Option<&str>) -> egui::Response {
    let (label, ink) = match row.action {
        Placement::Write => (0, t.text_label),
        Placement::Skip => (1, t.text_dim),
        Placement::Replace => (2, t.caution),
        Placement::Renumber => (3, t.accent),
        Placement::Error(_) => (4, t.caution),
    };
    let value = if let Placement::Error(e) = &row.action {
        error.unwrap_or(e).to_string()
    } else {
        std::path::Path::new(&row.path).file_name().map_or_else(|| row.path.clone(), |s| s.to_string_lossy().into_owned())
    };
    let caption = format!("{} → {value}", row.source_name);
    ui.horizontal(|ui| {
        ui.spacing_mut().interact_size.y = 28.;
        ui.add_sized([94., 28.], egui::Label::new(egui::RichText::new(labels[label]).color(ink)).truncate());
        let hint = if matches!(row.action, Placement::Error(_)) { format!("{caption}\n{}", row.path) } else { row.path.clone() };
        ui.add(egui::Label::new(caption).truncate().selectable(true)).on_hover_text(hint)
    })
    .inner
}

/// Return the range and new check state. The host applies the change
/// only to eligible rows, leaving duplicates and unavailable files alone.
pub fn check_range(checked: &[bool], anchor: Option<usize>, item: usize, shift: bool) -> Option<(std::ops::RangeInclusive<usize>, bool)> {
    let on = !*checked.get(item)?;
    let from = anchor.filter(|a| shift && *a < checked.len()).unwrap_or(item);
    Some((from.min(item)..=from.max(item), on))
}
