//! Optics, lens-profile selection and Defringe controls for the independent workspace UI.
use std::sync::Arc;

use craft::behavior::Proposal;
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, Entry, Props as _, Show as _};
use craft::ui::pickers::Select;
use egui::{Align2, Id, Rect, RichText, Sense, Ui, vec2};
use lightcraft_workspace_api::{
    PhotoRef,
    optics::{Action, LensReadout, LensReadout as Readout, Optics, Tool},
};

use crate::{
    form::measuring,
    hit_area::HitArea,
    icons::{Icon, paint},
    labels::Labels,
    registry::register_response,
    theme::Tokens,
};

/// User-facing strings owned by the Optics view.
pub const KEYS: &[&str] = &[
    "Remove Chromatic Aberration",
    "Enable Lens Corrections",
    "Lens Profile",
    "Search lenses",
    "No lens matches",
    "Choose…",
    "Profile: from the file (the camera's own correction)",
    "Profile: {} (chosen)",
    "Profile: {} (lens database)",
    "Lens profiles apply to raw files only. Any correction the camera made is already in this image.",
    "Lens profiles apply to raws Craftone develops. This one is shown from its embedded preview.",
    "Lens profiles apply to photos only.",
    "Downloading the lens database…",
    "The lens database could not be downloaded. Craftone tries again the next time it starts.",
    "This file names no lens.",
    "No lens profile found for {}.",
    "Defringe",
    "Manual",
    "Lateral Chromatic Aberration",
    "Sample Fringe",
    "Click a purple or green fringe on the photo. Drag up or down to change the amount. Esc to stop.",
];

/// The two Optics checkboxes' committed values for this pass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Checkboxes {
    pub remove_ca: Option<bool>,
    pub lens_profile: Option<bool>,
}

/// What the Optics panel says about one photo's lens profile.
pub fn readout_text(readout: &LensReadout, text: &Labels) -> String {
    match readout {
        Readout::FromFile => text.text("Profile: from the file (the camera's own correction)").to_owned(),
        Readout::Chosen(name) => text.format("Profile: {} (chosen)", &[("", name.clone())]),
        Readout::Database(name) => text.format("Profile: {} (lens database)", &[("", name.clone())]),
        Readout::RenderedImage => {
            text.text("Lens profiles apply to raw files only. Any correction the camera made is already in this image.").to_owned()
        }
        Readout::PreviewOnly => text.text("Lens profiles apply to raws Craftone develops. This one is shown from its embedded preview.").to_owned(),
        Readout::Video => text.text("Lens profiles apply to photos only.").to_owned(),
        Readout::DownloadingDatabase => text.text("Downloading the lens database…").to_owned(),
        Readout::DatabaseFailed => text.text("The lens database could not be downloaded. Craftone tries again the next time it starts.").to_owned(),
        Readout::NoLens => text.text("This file names no lens.").to_owned(),
        Readout::NotFound(lens) => text.format("No lens profile found for {}.", &[("", lens.clone())]),
    }
}

fn checkbox(ui: &mut Ui, key: &'static str, label: &'static str, photo: PhotoRef, current: bool, text: &Labels) -> Option<bool> {
    let widget = || Checkbox::new(Bind::given(current)).id_salt((key, photo)).label(text.text(label).to_owned());
    if measuring(ui) {
        let size = widget().measure_in(ui, Proposal::Ideal);
        ui.allocate_space(size);
        return None;
    }
    let shown = widget().show(ui);
    register_response(key, shown.response.rect, &shown.response);
    shown.events.committed().copied().filter(|on| ui.is_enabled() && *on != current)
}

/// The two Optics checkboxes without their surrounding panel frame.
pub fn checkboxes(ui: &mut Ui, photo: PhotoRef, remove_ca: bool, lens_profile: bool, text: &Labels) -> Checkboxes {
    let remove = checkbox(ui, "check:optics.removeCA", "Remove Chromatic Aberration", photo, remove_ca, text);
    let profile = checkbox(ui, "check:optics.lensProfile", "Enable Lens Corrections", photo, lens_profile, text);
    Checkboxes { remove_ca: remove, lens_profile: profile }
}

/// Complete top block of Optics: checkboxes, lens readout and the optional profile picker.
pub fn header(ui: &mut Ui, model: &Optics, text: &Labels) -> Vec<Action> {
    let t = Tokens::get(ui.ctx());
    let mut actions = Vec::new();
    egui::Frame::NONE.inner_margin(egui::Margin { left: 24, right: 22, top: 4, bottom: 4 }).show(ui, |ui| {
        let picked = checkboxes(ui, model.photo, model.remove_ca, model.lens_profile, text);
        if let Some(value) = picked.remove_ca {
            actions.push(Action::SetRemoveCa { photo: model.photo, value });
        }
        if let Some(value) = picked.lens_profile {
            actions.push(Action::SetLensProfile { photo: model.photo, value });
        }
        let Some(lens) = &model.lens else { return };
        let shown = readout_text(&lens.readout, text);
        if !shown.is_empty() {
            let r = ui.label(RichText::new(shown).size(11.0).color(t.text_dim));
            if !measuring(ui) {
                crate::registry::register(ui, "optics:lensProfile", r.rect);
            }
        }
        if let Some(picker) = &lens.picker
            && let Some(name) = lens_profile_picker(ui, model.photo, picker.key, picker.current.as_deref(), || picker.names.to_vec(), text)
        {
            actions.push(Action::ChooseLens { photo: model.photo, name });
        }
    });
    actions
}

type Entries = Arc<Vec<Entry<String>>>;

fn entries(ui: &Ui, owner: Id, key: u64, current: &str, names: impl FnOnce() -> Vec<String>) -> Entries {
    let id = owner.with("entries");
    if let Some((held, value, entries)) = ui.data(|d| d.get_temp::<(u64, String, Entries)>(id))
        && held == key
        && value == current
    {
        return entries;
    }
    let names_id = owner.with("names");
    let names = match ui.data(|d| d.get_temp::<(u64, Arc<Vec<String>>)>(names_id)) {
        Some((held, names)) if held == key => names,
        _ => {
            let names = Arc::new(names());
            ui.data_mut(|d| d.insert_temp(names_id, (key, Arc::clone(&names))));
            names
        }
    };
    let entries: Entries = Arc::new(names.iter().map(|name| Entry::new(name.clone(), name.clone()).stepped(name == current)).collect());
    ui.data_mut(|d| d.insert_temp(id, (key, current.to_owned(), Arc::clone(&entries))));
    entries
}

/// Searchable Lens Profile row. Names are requested once per photo/camera/database key.
pub fn lens_profile_picker(
    ui: &mut Ui,
    photo: PhotoRef,
    key: u64,
    chosen: Option<&str>,
    names: impl FnOnce() -> Vec<String>,
    text: &Labels,
) -> Option<String> {
    let owner = ui.make_persistent_id(("lensProfile", photo));
    lens_profile_picker_keyed(ui, owner, key, chosen, names, text)
}

/// [`lens_profile_picker`] under a caller-chosen owner id, kept for the host's legacy picker entry point.
pub fn lens_profile_picker_keyed(
    ui: &mut Ui,
    owner: Id,
    key: u64,
    chosen: Option<&str>,
    names: impl FnOnce() -> Vec<String>,
    text: &Labels,
) -> Option<String> {
    let t = Tokens::get(ui.ctx());
    let label = text.text("Lens Profile");
    ui.add(egui::Label::new(RichText::new(label).color(t.text_label)).wrap());
    let current = chosen.unwrap_or_default().to_owned();
    if measuring(ui) {
        ui.allocate_space(vec2(ui.available_width().max(1.0), ui.spacing().interact_size.y));
        return None;
    }
    let entries = entries(ui, owner, key, &current, names);
    let mut select = Select::new(label.to_owned(), Bind::given(current.clone()), entries.as_slice())
        .id(owner)
        .searchable()
        .search_label(text.text("Search lenses").to_owned())
        .no_matches(text.text("No lens matches").to_owned())
        .placeholder(text.text("Choose…").to_owned());
    if let Some(name) = chosen {
        select = select.unlisted_label(name.to_owned());
    }
    let (_, rect) = ui.allocate_space(vec2(ui.available_width().max(1.0), ui.spacing().interact_size.y));
    let shown = select.show_at(ui, rect);
    register_response("combo:lensProfile", rect, &shown.response);
    let open =
        craft::ui::runtime::overlay::entry(ui.ctx(), craft::ui::runtime::memory::sub(owner, ("popup", "list"))).is_some_and(|entry| !entry.exiting);
    let held = owner.with("listFocus");
    let focused = ui.memory(|m| m.focused());
    if open {
        if let Some(inside) = focused.filter(|focused| *focused != shown.response.id) {
            ui.data_mut(|d| d.insert_temp(held, inside));
        }
    } else if let Some(inside) = ui.data(|d| d.get_temp::<Id>(held)) {
        let pointer = ui.input(|i| i.pointer.any_down() || i.pointer.any_released());
        if !pointer && focused.is_none_or(|focused| focused == inside) {
            shown.response.request_focus();
        }
        if pointer || focused.is_some_and(|focused| focused != inside) || focused.is_none() {
            ui.data_mut(|d| d.remove::<Id>(held));
        }
    }
    shown.events.committed().filter(|name| ui.is_enabled() && !name.is_empty() && **name != current).cloned()
}

/// The inset Defringe flyout row, matching both the workspace and classic presentation.
pub fn defringe_row(ui: &mut Ui, photo: PhotoRef, open: bool, workspace: bool, text: &Labels) -> bool {
    let title = text.text("Defringe");
    let t = Tokens::get(ui.ctx());
    let w = ui.available_width();
    if measuring(ui) {
        ui.allocate_space(vec2(w, if workspace { 29.0 } else { 40.0 }));
        return false;
    }
    let id = ui.make_persistent_id(("optics-flyout", "defringe", photo));
    if workspace {
        let (_, r) = ui.allocate_space(vec2(w, 29.0));
        let resp = HitArea::new(title.to_string(), id).widget("flyout:defringe").expanded(open).show_at(ui, r);
        crate::registry::announce_disclosure(&resp, true, open, title);
        let p = ui.painter();
        if resp.hovered() || open {
            p.rect_filled(r, 0.0, t.inset);
        }
        let at = |x: f32| Rect::from_center_size(egui::pos2(x, r.center().y), vec2(16.0, 16.0));
        paint(p, at(r.left() + 21.0), Icon::Picker, t.text_dim);
        p.text(egui::pos2(r.left() + 36.0, r.center().y), Align2::LEFT_CENTER, title, t.font(12.0), t.text_label);
        paint(p, at(r.right() - 23.0), if open { Icon::ChevronDown } else { Icon::ChevronRight }, t.text_dim);
        crate::material::key_edges(ui, &crate::theme::palette(ui, &t), &resp, false);
        resp.clicked()
    } else {
        let (outer, _) = ui.allocate_exact_size(vec2(w, 40.0), Sense::hover());
        let r = Rect::from_min_max(egui::pos2(outer.left() + 16.0, outer.top() + 4.0), egui::pos2(outer.right() - 16.0, outer.bottom() - 4.0));
        let resp = HitArea::new(title.to_string(), id).widget("flyout:defringe").expanded(open).show_at(ui, r);
        let p = ui.painter();
        p.rect_filled(r, 4.0, if resp.hovered() { t.hover.gamma_multiply(0.8) } else { t.inset });
        let tile = Rect::from_min_size(egui::pos2(r.left() + 4.0, r.top() + 4.0), vec2(r.height() - 8.0, r.height() - 8.0));
        p.rect_filled(tile, 3.0, t.chrome.gamma_multiply(1.15));
        paint(p, tile.shrink(3.0), Icon::Picker, t.text_label);
        p.text(egui::pos2(tile.right() + 10.0, r.center().y), Align2::LEFT_CENTER, title, t.semibold(13.0), t.text_label);
        paint(
            p,
            Rect::from_center_size(egui::pos2(r.right() - 14.0, r.center().y), vec2(16.0, 16.0)),
            if open { Icon::ChevronDown } else { Icon::ChevronLeft },
            t.text_label,
        );
        resp.face_under_ring();
        resp.clicked()
    }
}

/// The Sample Fringe eyedropper button; returns a typed tool change only on a real activation.
pub fn sample_fringe(ui: &mut Ui, photo: PhotoRef, active: bool, text: &Labels) -> Option<Action> {
    if measuring(ui) {
        let width = crate::text_button::size(ui, text.text("Sample Fringe"));
        ui.allocate_space(vec2(width, 24.0));
        return None;
    }
    let tip = text.text("Click a purple or green fringe on the photo. Drag up or down to change the amount. Esc to stop.");
    let shown = crate::text_button::show_owned(
        ui,
        "tat-defringe",
        text.text("Sample Fringe"),
        active,
        Id::unique(("optics-tool", Tool::SampleFringe, photo)),
    )
    .on_hover_text(tip);
    (ui.is_enabled() && shown.clicked()).then_some(Action::SetTool { photo, tool: (!active).then_some(Tool::SampleFringe) })
}
