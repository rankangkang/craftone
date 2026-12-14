//! The workspace mask stack. Choosing a component isolates its editing handles,
//! while the photo overlay and the adjustments still belong to the whole mask.
use super::{
    ControlSpec, DevelopSettings, Icon, LightcraftApp, Mask, MaskShape, PhotoId, Rect, Sense, Stroke, TILES, Tokens, Track, apply_slider_out,
    component_menu, create, delete_mask, describe_field, divider, focus, focused, icon_button, intersect_mark, json, kind_label, local_controls,
    mask_menu, menu_label, one_line, overlay_options, paint, pos2, range_controls, register, slider, spec, text_button, vec2,
    workspace_component_row_menu,
};
use crate::i18n::tr;
use crate::widgets::{announce_selected, instrument_key, register_response};
use crate::workspace::material::{self, Join};
use lightcraft_develop::MaskOp;
use lightcraft_pipeline::geometry::Frame;

fn run(app: &mut LightcraftApp, ui: &egui::Ui, cmd: &str, p: serde_json::Value) {
    if let Err(e) = app.run(cmd, p) {
        app.toast_error(ui.ctx(), e);
    }
}

fn picker(app: &mut LightcraftApp, ui: &mut egui::Ui, count: usize) {
    let t = Tokens::get(ui.ctx());
    if app.session.people_candidates().is_some() {
        super::creation_status(app, ui);
        return;
    }
    if super::reviewing_highlights(ui.ctx()) {
        super::highlights::show(app, ui);
        return;
    }
    let restore = ui.data_mut(|d| d.remove_temp::<bool>(ui.make_persistent_id("return-to-mask-picker"))).unwrap_or(false);
    let id = ui.make_persistent_id("create-mask");
    let mut open = count == 0 || ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    ui.horizontal(|ui| {
        let name = if count == 0 { tr("Create New Mask").to_owned() } else { format!("{}  ·  {count}", tr("Masks")) };
        ui.label(egui::RichText::new(name).font(t.semibold(13.)).color(t.text));
        if count > 0 {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let new = instrument_key(ui, "newMask", Icon::Plus, vec2(30., 24.), open, true, "Create New Mask");
                register_response("button:maskCreate", new.rect, &new);
                if restore {
                    new.request_focus();
                }
                if new.clicked() {
                    open = !open;
                    ui.data_mut(|d| d.insert_temp(id, open));
                }
            });
        }
    });
    if !open {
        ui.add_space(6.);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            let shortcuts = TILES[5..].iter().copied().chain(std::iter::once(("findPeople", "Find People", Icon::Subject)));
            let slots = TILES[5..].len() + 1;
            let w = ui.available_width() / slots as f32;
            for (i, (kind, name, icon)) in shortcuts.enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(w, 27.), Sense::click());
                let center = material::bank_key(ui, &t, &resp, Join::at(i, slots), false);
                paint(ui.painter(), Rect::from_center_size(center, vec2(16., 16.)), icon, t.text_label);
                let label = format!("{} · {}", tr("Create New Mask"), tr(name));
                crate::widgets::announce(&resp, &label);
                register_response(format!("maskNew:{kind}"), r, &resp);
                if kind == "findPeople" {
                    register_response("button:findPeople", r, &resp);
                }
                if resp.on_hover_text(label).clicked() {
                    create(app, ui, kind);
                }
            }
        });
    } else {
        ui.add_space(6.);
        if let Some(kind) = choices(ui, "maskNew", if count == 0 { 33. } else { 27. }, restore && count == 0) {
            ui.data_mut(|d| d.insert_temp(id, false));
            create(app, ui, kind);
        }
    }
    super::creation_status(app, ui);
}

pub(super) fn component_picker(app: &mut LightcraftApp, ui: &mut egui::Ui, op: &str) {
    let title = match op {
        "subtract" => "Subtract",
        "intersect" => "Intersect",
        _ => "Add",
    };
    ui.set_width(288.);
    ui.label(egui::RichText::new(tr(title)).font(Tokens::get(ui.ctx()).semibold(12.)));
    ui.spacing_mut().item_spacing.y = 0.;
    ui.add_space(4.);
    if let Some(kind) = choices(ui, &format!("maskComp:{op}"), 30., false) {
        super::add_component(app, ui, op, kind);
        ui.close();
    }
}

fn choices(ui: &mut egui::Ui, prefix: &str, height: f32, restore_highlights: bool) -> Option<&'static str> {
    let t = Tokens::get(ui.ctx());
    // The empty state has room for names. Keep the creation tools aligned
    // even with wider translations (the compact shortcuts never move the stack).
    let cols = if ui.available_width() >= 250. { 2 } else { 1 };
    let width = ((ui.available_width() - 5. * (cols - 1) as f32) / cols as f32).floor();
    let mut picked = None;
    // Choosing individuals creates new masks. Component menus offer only the group.
    let order = if cols == 2 { [5, 2, 6, 3, 7, 4, 8, 0, 9, 1, 10, 11, 12] } else { [5, 6, 7, 8, 9, 10, 2, 3, 4, 0, 1, 11, 12] };
    let order = if prefix == "maskNew" { &order[..] } else { &order[..order.len() - 1] };
    let height = if cols == 1 { height.min(30.) } else { height };
    for (row, pair) in order.chunks(cols).enumerate() {
        if cols == 1 && row == 6 {
            ui.add_space(4.);
            divider(ui);
            ui.add_space(8.);
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(5., 4.);
            for &index in pair {
                let (kind, label, icon) = match index {
                    10 => ("highlights", "Select Highlights", Icon::Sun),
                    11 => ("people", "All people", Icon::Subject),
                    12 => ("findPeople", "Find People", Icon::Target),
                    _ => TILES[index],
                };
                let width = if pair.len() == 1 { ui.available_width() } else { width };
                let (r, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
                let name = tr(match (cols, kind) {
                    (1, "linear") => "Linear Gradient",
                    (1, "radial") => "Radial Gradient",
                    (1, "luminanceRange") => "Luminance Range",
                    (1, "colorRange") => "Color Range",
                    _ => label,
                });
                crate::widgets::announce(&resp, name);
                register_response(format!("{prefix}:{kind}"), r, &resp);
                if kind == "findPeople" {
                    register_response("button:findPeople", r, &resp);
                }
                if restore_highlights && kind == "highlights" {
                    resp.request_focus();
                    resp.scroll_to_me(None);
                }
                let center = material::bank_key(ui, &t, &resp, Join::at(0, 1), false);
                paint(ui.painter(), Rect::from_center_size(pos2(r.left() + 19., center.y), vec2(17., 17.)), icon, t.text_label);
                let g = one_line(ui.painter(), name, t.font(12.), t.text_label, width - 39.);
                let at = pos2(r.left() + 34., center.y - g.size().y / 2.);
                if prefix == "maskNew" {
                    register(ui, format!("maskNewLabel:{kind}"), Rect::from_min_size(at, g.size()));
                }
                ui.painter().galley(at, g, t.text_label);
                if resp.on_hover_text(name).clicked() {
                    picked = Some(kind);
                }
            }
        });
        ui.add_space(4.);
    }
    picked
}

#[derive(Clone)]
struct Preview {
    frame: Frame,
    mask: Mask,
    texture: egui::TextureHandle,
}

// Reuse the renderer for geometric and ordinary brush mattes only. Colour,
// luminance, edge-aware brushes and AI selections need the source or a matte.
// Those get a tool glyph, never a thumbnail evaluated against a made-up photo.
fn preview(ui: &egui::Ui, r: Rect, m: &Mask, frame: &Frame) -> bool {
    if !ui.is_rect_visible(r) {
        return true;
    }
    if m.components.is_empty()
        || m.refine > 0.
        || !m.components.iter().all(|c| match &c.shape {
            MaskShape::Linear { .. } | MaskShape::Radial { .. } => true,
            MaskShape::Brush { strokes } => !strokes.is_empty() && strokes.iter().all(|s| !s.auto_mask),
            _ => false,
        })
    {
        return false;
    }
    let id = ui.make_persistent_id("matte");
    let cached = ui.data(|d| d.get_temp::<std::sync::Arc<Preview>>(id));
    let preview = if let Some(c) =
        cached.filter(|c| c.frame == *frame && c.mask.invert == m.invert && c.mask.on_photo == m.on_photo && c.mask.components == m.components)
    {
        c
    } else {
        use lightcraft_raster::{Plane, Rgb32f};
        let (w, h) = frame.fit(88, 62);
        let plane = lightcraft_pipeline::masks::evaluate_one(m, frame, w, h, &Rgb32f::new(w, h), &Plane::new(w, h), 0., None);
        let pixels = plane.data.iter().map(|a| (a * 255.).round() as u8).collect::<Vec<_>>();
        let texture = ui.ctx().load_texture("mask-matte", egui::ColorImage::from_gray([w, h], &pixels), egui::TextureOptions::LINEAR);
        let c = std::sync::Arc::new(Preview { frame: frame.clone(), mask: m.clone(), texture });
        ui.data_mut(|d| d.insert_temp(id, c.clone()));
        c
    };
    let size = preview.texture.size_vec2();
    let dest = Rect::from_center_size(r.center(), size * (r.width() / size.x).min(r.height() / size.y));
    ui.painter().image(preview.texture.id(), dest, Rect::from_min_max(egui::Pos2::ZERO, pos2(1., 1.)), egui::Color32::WHITE);
    true
}

fn rename(ui: &mut egui::Ui, id: &str, name: &mut String) -> Option<bool> {
    let out = crate::text_field::TextField::singleline(id, name).width(ui.available_width()).label(tr("Rename…")).select_on_focus(true).show(ui);
    if out.cancelled() {
        return Some(false);
    }
    if out.committed() {
        return Some(true);
    }
    if !out.response.has_focus() {
        out.response.request_focus();
    }
    None
}

fn mask_title(m: &Mask) -> String {
    if m.name == format!("Mask {}", m.id) {
        let label = if tr("Masking") == tr("Masks") { tr("Masks") } else { tr("Mask") };
        format!("{label} {}", m.id)
    } else {
        m.name.clone()
    }
}

fn layer(app: &mut LightcraftApp, ui: &mut egui::Ui, m: &Mask, frame: &Frame, index: usize, count: usize) -> egui::Rect {
    let t = Tokens::get(ui.ctx());
    let sel = Some(m.id) == app.session.active_mask;
    if let Some((_, name)) = app.ui.renaming_mask.as_mut().filter(|(id, _)| *id == m.id) {
        let r = ui.available_rect_before_wrap();
        if let Some(save) = rename(ui, &format!("maskRename:{}", m.id), name) {
            let value = name.trim().to_owned();
            app.ui.renaming_mask = None;
            if save && !value.is_empty() && value != m.name {
                run(app, ui, "mask.rename", json!({"id":m.id,"name":value}));
            }
        }
        return Rect::from_min_size(r.min, vec2(r.width(), 24.));
    }
    let width = ui.available_width();
    let full = Rect::from_min_size(ui.cursor().min, vec2(width, 42.));
    ui.painter().rect_filled(
        full,
        0.,
        if sel {
            t.tool_active
        } else if ui.rect_contains_pointer(full) {
            t.hover
        } else {
            t.inset
        },
    );
    if sel {
        ui.painter().rect_filled(Rect::from_min_size(full.min, vec2(2., 42.)), 0., t.accent);
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.;
        let (r, resp) = ui.allocate_exact_size(vec2(width - 56., 42.), Sense::click());
        let title = mask_title(m);
        announce_selected(&resp, title.clone(), sel);
        register_response(format!("mask:{}", m.id), r, &resp);
        let well = Rect::from_center_size(pos2(r.left() + 30., r.center().y), vec2(44., 31.));
        ui.painter().rect_filled(well, 2., egui::Color32::BLACK);
        if !preview(ui, well, m, frame) {
            let icon = m.components.first().map_or(Icon::Mask, |c| kind_label(&c.shape).1);
            paint(ui.painter(), Rect::from_center_size(well.center(), vec2(18., 18.)), icon, egui::Color32::LIGHT_GRAY);
        }
        ui.painter().rect_stroke(well, 2., Stroke::new(1., if sel { t.text_label } else { t.text_disabled }), egui::StrokeKind::Outside);
        let ink = if !m.visible {
            t.text_dim
        } else if sel {
            t.text
        } else {
            t.text_label
        };
        let g = one_line(ui.painter(), &title, t.semibold(12.5), ink, (r.width() - 85.).max(1.));
        let at = pos2(r.left() + 62., r.center().y - g.size().y / 2. - 7.);
        register(ui, format!("maskName:{}", m.id), Rect::from_min_size(at, g.size()));
        ui.painter().galley(at, g, ink);
        if let Some(first) = m.components.first() {
            let kind = compact_kind(&first.shape);
            let detail = if m.components.len() > 1 { format!("{kind} +{}", m.components.len() - 1) } else { kind.to_owned() };
            let g = one_line(ui.painter(), &detail, t.font(11.), t.text_dim, (r.width() - 64.).max(1.));
            ui.painter().galley(pos2(at.x, r.center().y + 1.), g, t.text_dim);
        }
        if m.invert {
            paint(ui.painter(), Rect::from_center_size(r.right_center() - vec2(12., 0.), vec2(14., 14.)), Icon::Invert, ink);
        }
        if resp.has_focus() {
            crate::widgets::focus_ring(ui.painter(), r, &t);
        }
        if resp.clicked() {
            if !sel {
                run(app, ui, "mask.select", json!({"id":m.id}));
            }
            app.ui.mask_focus = None;
            app.ui.tool.clear();
        }
        if resp.double_clicked() {
            app.ui.renaming_mask = Some((m.id, m.name.clone()));
        }
        crate::widgets::context_menu(&resp, |ui| mask_menu(app, ui, m.id, &m.name, m.visible, index, count));
        resp.on_hover_text(&title);
        let eye = icon_button(
            ui,
            &format!("layerEye:{}", m.id),
            if m.visible { Icon::Eye } else { Icon::EyeOff },
            vec2(27., 26.),
            false,
            true,
            if m.visible { "Hide mask" } else { "Show mask" },
        );
        register_response(format!("maskVisible:{}", m.id), eye.rect, &eye);
        if eye.clicked() {
            run(app, ui, "mask.visible", json!({"id":m.id}));
        }
        let more = icon_button(ui, &format!("maskMenu:{}", m.id), Icon::More, vec2(27., 26.), false, true, "Mask options");
        egui::Popup::menu(&more).show(|ui| mask_menu(app, ui, m.id, &m.name, m.visible, index, count));
    });
    full
}

fn compact_kind(shape: &MaskShape) -> &str {
    tr(match shape {
        MaskShape::Linear { .. } => "Linear",
        MaskShape::Radial { .. } => "Radial",
        MaskShape::ColorRange { .. } => "Color",
        MaskShape::LuminanceRange { .. } => "Luminance",
        _ => kind_label(shape).0,
    })
}

fn component(app: &mut LightcraftApp, ui: &mut egui::Ui, m: &Mask, i: usize, width: f32) {
    let t = Tokens::get(ui.ctx());
    let c = &m.components[i];
    let (kind, icon) = kind_label(&c.shape);
    let label = c.name.clone().unwrap_or_else(|| match &c.shape {
        MaskShape::Prompt { text, .. } => format!("“{text}”"),
        _ => menu_label(kind).to_string(),
    });
    let selected = focused(app).map_or_else(
        || app.ui.tool == "brush" && m.components.iter().rposition(|c| matches!(c.shape, MaskShape::Brush { .. })) == Some(i),
        |index| index == i,
    );
    let op = match c.op {
        MaskOp::Add => "Add",
        MaskOp::Subtract => "Subtract",
        MaskOp::Intersect => "Intersect",
    };
    let mut name = label.clone();
    let mut caption = if m.components.len() == 1 || c.name.is_some() { label.clone() } else { compact_kind(&c.shape).to_owned() };
    if c.name.is_none() && m.components.iter().filter(|item| kind_label(&item.shape).0 == kind).count() > 1 {
        let ordinal = m.components[..=i].iter().filter(|item| kind_label(&item.shape).0 == kind).count();
        name = format!("{label} {ordinal}");
        caption = format!("{caption} {ordinal}");
    }
    if i > 0 {
        name = format!("{name} · {}", tr(op));
    }
    let name = if c.invert { format!("{name}{}", tr(" (inverted)")) } else { name };
    let (r, resp) = ui.allocate_exact_size(vec2(width, 27.), Sense::click());
    register_response(format!("component:{i}"), r, &resp);
    let spoken = if name.starts_with(&caption) { name.clone() } else { format!("{caption} · {name}") };
    announce_selected(&resp, &spoken, selected);
    let center = material::bank_key(ui, &t, &resp, Join::at(0, 1), selected);
    let ink = if selected { t.text } else { t.text_label };
    if i != 0 {
        let mark = Rect::from_center_size(pos2(r.left() + 8., center.y), vec2(9., 14.));
        match c.op {
            MaskOp::Add => paint(ui.painter(), mark, Icon::Plus, ink),
            MaskOp::Subtract => {
                ui.painter().line_segment([mark.left_center(), mark.right_center()], Stroke::new(1.3, ink));
            }
            MaskOp::Intersect => intersect_mark(ui.painter(), mark, ink),
        }
    }
    let mut icon_at = Some(center + vec2(if i == 0 { 0. } else { 5. }, 0.));
    if width >= 62. {
        let x = r.left() + if i == 0 { 14. } else { 23. };
        let mut left = x + 11.;
        let mut g = one_line(ui.painter(), &caption, t.font(12.), ink, r.right() - left - 7.);
        if g.elided && m.components.len() > 1 {
            // Keep the operation and readable text in languages with longer tool names.
            icon_at = None;
            left = r.left() + if i == 0 { 7. } else { 16. };
            g = one_line(ui.painter(), &caption, t.font(12.), ink, r.right() - left - 7.);
        } else {
            icon_at = Some(pos2(x, center.y));
        }
        ui.painter().galley(pos2(left, center.y - g.size().y / 2.), g, ink);
    }
    if let Some(at) = icon_at {
        paint(ui.painter(), Rect::from_center_size(at, vec2(16., 16.)), icon, ink);
    }
    if selected {
        material::lamp(ui, &t, pos2(r.right() - 5., r.bottom() - 5.), true);
    }
    let keyboard_id = resp.id.with("keyboard-preview");
    if resp.gained_focus() {
        ui.data_mut(|m| m.insert_temp(keyboard_id, !resp.hovered()));
    }
    if resp.hovered() || (resp.has_focus() && ui.data(|m| m.get_temp::<bool>(keyboard_id)).unwrap_or(false)) {
        if m.components.len() > 1 {
            app.ui.component_preview = app.session.active().map(|photo| (photo, m.id, i, name.clone()));
        }
        app.ui.mask_hover = app.session.active().map(|photo| (photo, m.id));
    }
    if resp.clicked() {
        if selected {
            app.ui.mask_focus = None;
            app.ui.tool.clear();
        } else {
            focus(app, m.id, i, &c.shape);
        }
    }
    if resp.double_clicked() {
        app.ui.renaming_component = Some((m.id, i, label.clone()));
    }
    crate::widgets::context_menu(&resp, |ui| workspace_component_row_menu(app, ui, m.id, i, &label, m.components.len()));
    resp.on_hover_text(name);
}

fn component_bar(app: &mut LightcraftApp, ui: &mut egui::Ui, m: &Mask) {
    if let Some((_, i, name)) = app.ui.renaming_component.as_mut().filter(|(mid, i, _)| *mid == m.id && *i < m.components.len()) {
        let i = *i;
        if let Some(save) = rename(ui, &format!("componentRename:{i}"), name) {
            let value = name.trim().to_owned();
            app.ui.renaming_component = None;
            if save && Some(&value) != m.components[i].name.as_ref() {
                run(app, ui, "mask.component", json!({"id":m.id,"component":i,"action":"rename","name":value}));
            }
        }
        return;
    }
    let active = focused(app)
        .or_else(|| if app.ui.tool == "brush" { m.components.iter().rposition(|c| matches!(c.shape, MaskShape::Brush { .. })) } else { None });
    let n = m.components.len();
    let wide = n > 2 || (n == 2 && ui.available_width() < 204.);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(3., 3.);
        ui.spacing_mut().interact_size.y = 27.;
        if n > 1 && text_button(ui, "maskWhole", tr("All"), active.is_none()).clicked() {
            app.ui.mask_focus = None;
            app.ui.tool.clear();
        }
        // Keep a stable menu position even when no component is selected.
        if wide {
            let t = Tokens::get(ui.ctx());
            let room = (ui.available_width() - 32.).max(1.);
            let name = active.and_then(|i| m.components.get(i)).map_or_else(
                || crate::i18n::tr_format!("{n} components", n = n),
                |c| c.name.clone().unwrap_or_else(|| menu_label(kind_label(&c.shape).0).to_string()),
            );
            ui.add_sized(vec2(room, 27.), egui::Label::new(egui::RichText::new(&name).font(t.font(11.5)).color(t.text_label)).truncate())
                .on_hover_text(name);
        } else {
            let remaining = ui.available_width() - 30.;
            let width = if n == 2 { ((remaining - 3.) / 2.).floor() } else { remaining.max(39.) };
            for i in 0..n {
                ui.push_id((m.id, i), |ui| component(app, ui, m, i, width));
            }
        }
        if let Some(i) = active.or_else(|| (n == 1).then_some(0))
            && let Some(c) = m.components.get(i)
        {
            let label = c.name.as_deref().unwrap_or_else(|| tr(kind_label(&c.shape).0));
            let more = icon_button(ui, "componentOpts", Icon::More, vec2(26., 24.), false, true, "Component options");
            register_response(format!("button:componentMenu{i}"), more.rect, &more);
            egui::Popup::menu(&more).show(|ui| workspace_component_row_menu(app, ui, m.id, i, label, n));
        }
    });
    if wide {
        // Keep shape names and the order of repeated operations legible without a nested tree.
        let columns = if ui.available_width() < 162. { 1 } else { 2 };
        let width = ((ui.available_width() + 3.) / columns as f32).floor() - 3.;
        for start in (0..n).step_by(columns) {
            ui.add_space(3.);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.;
                for i in start..(start + columns).min(n) {
                    ui.push_id((m.id, i), |ui| component(app, ui, m, i, width));
                }
            });
        }
    }
}

fn actions(app: &mut LightcraftApp, ui: &mut egui::Ui, m: &Mask) {
    let t = Tokens::get(ui.ctx());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.;
        let w = (ui.available_width() / 3.).floor();
        for (i, (op, key, label)) in
            [("add", "maskAddComp", "Add"), ("subtract", "maskSubComp", "Subtract"), ("intersect", "maskIntComp", "Intersect")]
                .into_iter()
                .enumerate()
        {
            let (rect, resp) = ui.allocate_exact_size(vec2(w, 26.), Sense::click());
            crate::widgets::announce(&resp, tr(label));
            register_response(format!("button:{key}"), rect, &resp);
            if i < 2 {
                register_response(format!("button:{}:{}", if i == 0 { "maskPlus" } else { "maskMinus" }, m.id), rect, &resp);
            }
            let center = material::bank_key(ui, &t, &resp, Join::at(i, 3), false);
            let g = one_line(ui.painter(), tr(label), t.font(12.), t.text_label, w - 5.);
            ui.painter().galley(center - g.size() / 2., g, t.text_label);
            egui::Popup::menu(&resp.on_hover_text(tr(label))).show(|ui| component_menu(app, ui, op, ("workspace-comp", op)));
        }
    });
    describe_field(app, ui, false);
}

pub(super) fn brush_modes(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let t = Tokens::get(ui.ctx());
    let width = (ui.available_width() / 2.).floor().min(88.);
    ui.add_space((ui.available_width() - 2. * width).max(0.));
    ui.spacing_mut().item_spacing.x = 0.;
    for (i, (id, label)) in [("brushAdd", "Add"), ("brushErase", "Erase")].into_iter().enumerate() {
        let (r, response) = ui.allocate_exact_size(vec2(width, 25.), Sense::click());
        let active = app.ui.brush_erase == (i == 1);
        announce_selected(&response, tr(label), active);
        register_response(format!("button:{id}"), r, &response);
        material::segment(ui, &t, &response, tr(label), active, Join::at(i, 2));
        if response.clicked() {
            app.ui.brush_erase = i == 1;
        }
    }
}

fn overlay(app: &mut LightcraftApp, ui: &mut egui::Ui, active: Option<&Mask>) {
    let t = Tokens::get(ui.ctx());
    let options = |app: &mut LightcraftApp, r: &egui::Response| {
        egui::Popup::from_toggle_button_response(r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.set_width(290.);
            ui.spacing_mut().item_spacing.y = 4.;
            overlay_options(app, ui);
        });
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        let on = active.map_or(app.ui.mask_overlay, |m| crate::panels::detail::overlay_shown(app, m));
        let mut checked = on;
        let resp = ui.checkbox(&mut checked, tr("Overlay")).on_hover_text(tr("Show overlay (O)"));
        register_response("icon:maskOverlay", resp.rect, &resp);
        if resp.changed() {
            run(app, ui, "view.maskOverlay", json!({"show":checked}));
        }
        let [r, g, b] = app.ui.mask_overlay_color;
        let (rect, resp) = ui.allocate_exact_size(vec2(20., 20.), Sense::click());
        ui.painter().rect_filled(rect.shrink(3.), 2., egui::Color32::from_rgb(r, g, b));
        ui.painter().rect_stroke(rect.shrink(2.), 2., Stroke::new(1., t.text_dim), egui::StrokeKind::Inside);
        crate::widgets::announce(&resp, tr("Overlay color"));
        options(app, &resp.on_hover_text(tr("Overlay color")));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let settings = instrument_key(ui, "overlaySettings", Icon::Sliders, vec2(28., 23.), false, true, "Overlay");
            options(app, &settings);
            if icon_button(ui, "maskOverlayAll", Icon::Stack, vec2(26., 23.), app.ui.mask_overlay_all, true, "Show all overlays").clicked() {
                run(app, ui, "view.maskOverlayAll", json!({}));
            }
            let mut pins = app.ui.mask_pins;
            if ui.available_width() > 86. && ui.checkbox(&mut pins, tr("Show Pins")).changed() {
                run(app, ui, "view.maskPins", json!({"show":pins}));
            }
        });
    });
}

pub(super) fn browser(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId, d: &DevelopSettings, side: bool) {
    let t = Tokens::get(ui.ctx());
    ui.spacing_mut().item_spacing.y = 0.;
    let active = d.masks.iter().find(|m| Some(m.id) == app.session.active_mask);
    if side && !d.masks.is_empty() {
        egui::Panel::bottom("mask-view")
            .exact_size(46.)
            .frame(egui::Frame::NONE.fill(t.chrome).inner_margin(egui::Margin::symmetric(9, 9)))
            .show(ui, |ui| overlay(app, ui, active));
    }
    if side {
        egui::ScrollArea::vertical().id_salt(("mask-tools", id)).auto_shrink([false, false]).show(ui, |ui| {
            browser_contents(app, ui, id, d, true);
        });
    } else {
        browser_contents(app, ui, id, d, false);
    }
}

fn browser_contents(app: &mut LightcraftApp, ui: &mut egui::Ui, id: PhotoId, d: &DevelopSettings, side: bool) {
    let active = d.masks.iter().find(|m| Some(m.id) == app.session.active_mask);
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(9, 8)).show(ui, |ui| picker(app, ui, d.masks.len()));
    if d.masks.is_empty() {
        return;
    }
    divider(ui);
    let Some(photo) = app.session.catalog.photo(id) else {
        return;
    };
    let frame = Frame::with_lens(photo.width.max(1) as usize, photo.height.max(1) as usize, d, true, photo.embedded_lens.as_deref());
    let prev = ui.make_persistent_id("mask-selection");
    let selected = (id, app.session.active_mask);
    let reveal = ui.data_mut(|data| {
        let old = data.get_temp::<(PhotoId, Option<u32>)>(prev);
        data.insert_temp(prev, selected);
        old != Some(selected)
    });
    let height = if side { (ui.ctx().content_rect().height() * 0.32).clamp(129., 430.) } else { 145. };
    egui::ScrollArea::vertical().id_salt(("masks", id)).auto_shrink([false, true]).max_height(height.max(45.)).show(ui, |ui| {
        for (index, m) in d.masks.iter().enumerate() {
            ui.push_id(("mask", m.id), |ui| {
                let r = layer(app, ui, m, &frame, index, d.masks.len());
                if reveal && Some(m.id) == selected.1 {
                    ui.scroll_to_rect(r, None);
                }
                divider(ui);
            });
        }
    });
    selection_controls(app, ui, d);
    if !side {
        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(12, 5)).show(ui, |ui| overlay(app, ui, active));
    }
}

pub(super) fn title(app: &mut LightcraftApp, ui: &mut egui::Ui, m: Option<&Mask>) {
    let t = Tokens::get(ui.ctx());
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(12, 5)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            ui.label(egui::RichText::new(tr("Mask Adjustment")).font(t.semibold(13.)).color(t.text));
            if let Some(m) = m {
                let room = (ui.available_width() - 68.).max(4.);
                let label = mask_title(m);
                ui.add_sized(vec2(room, 23.), egui::Label::new(egui::RichText::new(&label).font(t.font(12.)).color(t.text_label)).truncate())
                    .on_hover_text(label);
                ui.add_space(5.);
                let invert = icon_button(ui, "maskInvert", Icon::Invert, vec2(27., 26.), m.invert, true, "Invert");
                register_response("button:maskInvert", invert.rect, &invert);
                if invert.clicked() {
                    run(app, ui, "mask.invert", json!({}));
                }
                if icon_button(ui, "maskDelete", Icon::Trash, vec2(27., 26.), false, true, "Delete mask").clicked() {
                    delete_mask(app, None);
                }
            }
        });
    });
    divider(ui);
    if m.is_none() {
        let empty = Mask::default();
        ui.add_enabled_ui(false, |ui| adjustments(app, ui, &empty));
    }
}

fn selection_controls(app: &mut LightcraftApp, ui: &mut egui::Ui, d: &DevelopSettings) {
    let active = d.masks.iter().find(|m| Some(m.id) == app.session.active_mask);
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(9, 8)).show(ui, |ui| {
        if let Some(m) = active {
            actions(app, ui, m);
            ui.add_space(6.);
            component_bar(app, ui, m);
            for (i, c) in m.components.iter().enumerate() {
                if focused(app).map_or(m.components.len() == 1, |index| index == i) {
                    ui.push_id(("range", m.id, i), |ui| range_controls(app, ui, i, &c.shape));
                }
            }
        }
    });
    if let Some(m) = active {
        if app.ui.tool == "brush" {
            divider(ui);
            super::brush_settings(app, ui);
        }
        let index = focused(app).or_else(|| (m.components.len() == 1).then_some(0));
        if let Some(i) = index
            && let Some(MaskShape::Radial { feather, .. }) = m.components.get(i).map(|c| &c.shape)
        {
            let spec = ControlSpec { default: 50., ..spec("mask.feather", "Feather", 0., 100., 1., 0, Track::Plain) };
            let out = slider(ui, &spec, *feather, true, None);
            apply_slider_out(app, &spec, out, |app, v| {
                let mut shape = m.components[i].shape.clone();
                if let MaskShape::Radial { feather, .. } = &mut shape {
                    *feather = v;
                }
                app.run("mask.update", json!({"id":m.id,"component":i,"shape":shape}))
            });
        }
    }
}

pub(super) fn adjustments(app: &mut LightcraftApp, ui: &mut egui::Ui, m: &Mask) {
    for (title, keys) in [
        ("Light", &["exposure", "contrast", "highlights", "shadows", "whites", "blacks"][..]),
        ("Color", &["temp", "tint", "hue", "saturation"]),
        ("Effects", &["texture", "clarity", "dehaze"]),
        ("Detail", &["sharpness", "sharpen_radius", "sharpen_masking", "nr_luminance", "nr_color", "noise", "moire", "defringe"]),
    ] {
        let key = format!("mask-{title}");
        let id = ui.make_persistent_id(&key);
        let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(true);
        divider(ui);
        if crate::widgets::section_header(ui, &key, title, open, None).0.clicked() {
            open = !open;
            ui.data_mut(|d| d.insert_temp(id, open));
        }
        if open {
            local_controls(app, ui, m, |k| keys.contains(&k));
            if title == "Light" {
                crate::panels::edit::mask_light(app, ui, m);
            }
            ui.add_space(4.);
        }
    }
    divider(ui);
}
