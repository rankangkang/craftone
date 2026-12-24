//! Photo Merge dialog view: options, source frames, source brush, and preview interactions.
//!
//! The host owns preview/final merge workers, display-profile conversion, and texture upload. This
//! view receives only the draft state and lightweight texture handles.

use craft::behavior::Proposal;
use craft::ui::choice::{Checkbox, Radio, RadioGroup};
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _};
use craft::ui::display::{Shade, Text as DisplayText};
use craft::ui::text::NumberField;
use craft::ui::value_drag::Slider;
use egui::{Rect, Response, Sense, TextureId, Ui, vec2};
use lightcraft_workspace_api::dialogs::merge::{self as api, MergeOptions, PreviewInfo, SourcePhoto, ViewState};

use crate::form::measuring;
use crate::registry;
use crate::target::{self, Target};
use crate::text::{FormatArg, Text};
use crate::theme::Tokens;

pub mod inspection;
pub mod source_brush;

pub const KEYS: &[&str] = &[
    "Merge preview",
    "Updating preview…",
    "Missing source",
    "Master",
    "Automatic DNG",
    "32-bit float DNG",
    "32-bit float TIFF",
    "Linear Rec. 2020 with white balance applied. Camera lens tags stay in DNG only.",
    "Method",
    "Focus stacking",
    "Mean",
    "Robust mean",
    "Median",
    "Add",
    "Lighten",
    "Darken",
    "Screen",
    "Star trails",
    "Source frames",
    "Uncheck a frame to suspend it and its brush strokes.",
    "Enable all frames",
    "Dark frame",
    "None",
    "Use the same camera, exposure time, ISO and sensor temperature. Serial numbers are checked when present.",
    "Save PNG sequence",
    "One full-size PNG per step in a new folder beside the first source. Completed frames remain if cancelled.",
    "Fixed camera · up to 2048 frames in grid order",
    "Auto Align",
    "Projection",
    "Auto Select",
    "Spherical",
    "Cylindrical",
    "Perspective",
    "Boundary Warp",
    "Fill Edges",
    "Auto Crop",
    "Deghost Amount",
    "Low",
    "Med",
    "High",
    "Show Deghost Overlay",
    "Photos per bracket (0 = auto)",
    "Auto Settings",
    "Create Stack",
    "Fade per frame (%)",
    "Fill gaps (px)",
    "Merged without undoing the camera's tone curve: a photo has no exposure time to measure it with.",
    "Merged without undoing the camera's tone curve: the photos have the same exposure, so it can't be measured.",
    "Merged without undoing the camera's tone curve: the photos have too few smooth areas to measure it.",
    "Merged without undoing the camera's tone curve: the photos cover too few tones to measure it.",
    "Merged without undoing the camera's tone curve: it could not be measured.",
    "Merged without undoing the camera's tone curve: the photos show no clear curve to undo.",
    "Merged without undoing the camera's tone curve: only some positions are JPEG brackets, and one curve can't serve them all.",
    "Craftone could not align these photos with the included set. Review the preview before merging.",
];

pub const FORMAT_KEYS: &[&str] = &[
    "{stage}… {:.0}%",
    "{} frames kept at their original position because alignment failed",
    "{} frames",
    "{} photos · {} · {:.0}° × {:.0}°",
    "{} photos · exposures {} EV",
    "{} frames disabled",
    "{} brush strokes",
    "{} photos",
    "{used} of {total} photos included",
];

/// A host-uploaded texture and its pixel dimensions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreviewImage {
    pub texture: TextureId,
    pub size: [usize; 2],
}

/// Everything the dialog's preview canvas needs from the host.
pub struct PreviewHost<'a> {
    pub sources: &'a [SourcePhoto],
    pub image: Option<PreviewImage>,
    pub inspection: Option<inspection::Host<'a>>,
}

pub(super) fn source_name(sources: &[SourcePhoto], i: usize, text: &dyn Text) -> String {
    match sources.get(i.saturating_sub(1)) {
        Some(SourcePhoto { name: Some(name), .. }) => format!("{i} · {name}"),
        _ => text.label("Missing source").to_owned(),
    }
}

/// The dialog body: preview/canvas on the left, options on the right.
pub fn body(ui: &mut Ui, text: &dyn Text, state: &mut ViewState, host: PreviewHost<'_>) {
    let t = Tokens::get(ui.ctx());
    let mut draft = state.clone();
    let PreviewHost { sources, image, mut inspection } = host;
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(520.0);
            let box_size = vec2(520.0, 360.0);
            let (rect, _) = ui.allocate_exact_size(box_size, Sense::hover());
            ui.painter().rect_filled(rect, 4.0, t.canvas);
            // The preview is app-painted; the framework senses it and owns its accessible node.
            let target = target::live(ui).then(|| {
                let out = target::target(ui, "merge-preview", rect, Target::new(text.label("Merge preview")).drag().pointer_only());
                registry::register_response("merge.preview", rect, &out.response);
                (out.clicked(), out.response.clone())
            });
            if let Some(host) = inspection.as_mut() {
                if let Some((_, resp)) = &target {
                    inspection::draw(ui, resp, rect, &mut draft, host, text);
                }
            } else if let Some(image) = image {
                let (r, zoom) = preview_rect(rect, image.size, ui.ctx().pixels_per_point(), draft.zoom);
                draft.zoom = zoom;
                ui.painter_at(rect).image(image.texture, r, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                if let Some((clicked, resp)) = &target {
                    if draft.options.command == "merge.stack" && draft.brush.enabled {
                        source_brush::paint(ui, &mut draft, resp, r);
                    } else {
                        preview_input(&mut draft, ui, *clicked, resp, r);
                    }
                }
            }
            if let Some(f) = draft.busy.preview_progress {
                let stage = draft.busy.preview_stage.as_deref().unwrap_or("");
                let shown = text.format("{stage}… {:.0}%", &[("", FormatArg::Number(f64::from(f) * 100.0)), ("stage", FormatArg::Text(stage))]);
                ui.painter().text(rect.center_bottom() - vec2(0.0, 14.0), egui::Align2::CENTER_CENTER, shown, t.font(12.0), t.text);
            } else if draft.busy.updating {
                let at = Rect::from_center_size(rect.center_bottom() - vec2(0.0, 14.0), vec2(rect.width(), 20.0));
                let shown = egui::RichText::new(text.label("Updating preview…")).font(t.font(12.0)).color(t.text);
                let status = ui.place(at, egui::Label::new(shown).selectable(false));
                if target.is_some() {
                    status.ctx.accesskit_node_builder(status.id, |node| node.set_live(egui::accesskit::Live::Polite));
                }
            }
            if let Some(e) = &draft.error {
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, e, t.font(13.0), t.text);
            }
            if draft.preview.current
                && let Some(info) = &draft.preview.info
            {
                let txt = if draft.options.command == "merge.stack" {
                    if info.unaligned > 0 {
                        text.format("{} frames kept at their original position because alignment failed", &[("", FormatArg::Count(info.unaligned))])
                    } else {
                        text.format("{} frames", &[("", FormatArg::Count(info.frames))])
                    }
                } else if draft.options.is_pano() {
                    text.format(
                        "{} photos · {} · {:.0}° × {:.0}°",
                        &[
                            ("", FormatArg::Count(info.used)),
                            ("", FormatArg::Text(&info.projection)),
                            ("", FormatArg::Number(info.fov[0])),
                            ("", FormatArg::Number(info.fov[1])),
                        ],
                    )
                } else {
                    let ev: Vec<String> = info.ev.iter().map(|v| format!("{v:+.1}")).collect();
                    let exposures = ev.join(" / ");
                    text.format("{} photos · exposures {} EV", &[("", FormatArg::Count(ev.len())), ("", FormatArg::Text(&exposures))])
                };
                ui.label(egui::RichText::new(txt).color(t.text_dim));
                if let Some(why) = info.linear_reason.as_deref().and_then(|code| linear_notice(text, code)) {
                    ui.add(egui::Label::new(egui::RichText::new(why).color(t.caution)).wrap());
                }
                if draft.options.is_pano() {
                    omitted_photos(ui, info, text);
                }
            }
        });
        ui.add_space(12.0);
        ui.vertical(|ui| {
            ui.set_width(236.0);
            egui::ScrollArea::vertical().max_height(402.0).id_salt("merge-options").auto_shrink([false, true]).show(ui, |ui| {
                ui.set_width(220.0);
                inspection::controls(ui, &mut draft, sources, text);
                ui.label(text.label("Master"));
                let encodings = [
                    (api::Master::Auto, text.label("Automatic DNG"), "Automatic DNG"),
                    (api::Master::Dng32, text.label("32-bit float DNG"), "32-bit float DNG"),
                    (api::Master::Tiff32, text.label("32-bit float TIFF"), "32-bit float TIFF"),
                ];
                if let Some(value) =
                    crate::value_menu::value_menu(ui, "mergeMaster", text.label("Master"), "", &encodings, draft.options.master, Some(190.0))
                {
                    draft.options.master = value;
                }
                if draft.options.master == api::Master::Tiff32 {
                    ui.label(text.label("Linear Rec. 2020 with white balance applied. Camera lens tags stay in DNG only."));
                }
                if draft.options.command == "merge.stack" {
                    let methods = [
                        (api::StackMode::Focus, text.label("Focus stacking"), "Focus stacking"),
                        (api::StackMode::Mean, text.label("Mean"), "Mean"),
                        (api::StackMode::RobustMean, text.label("Robust mean"), "Robust mean"),
                        (api::StackMode::Median, text.label("Median"), "Median"),
                        (api::StackMode::Add, text.label("Add"), "Add"),
                        (api::StackMode::Lighten, text.label("Lighten"), "Lighten"),
                        (api::StackMode::Darken, text.label("Darken"), "Darken"),
                        (api::StackMode::Screen, text.label("Screen"), "Screen"),
                        (api::StackMode::StarTrails, text.label("Star trails"), "Star trails"),
                    ];
                    ui.label(text.label("Method"));
                    if let Some(value) =
                        crate::value_menu::value_menu(ui, "stackMethod", text.label("Method"), "", &methods, draft.options.mode, Some(190.0))
                    {
                        draft.options.mode = value;
                    }
                    let name = |i: usize| source_name(sources, i, text);
                    ui.collapsing(text.label("Source frames"), |ui| {
                        ui.label(text.label("Uncheck a frame to suspend it and its brush strokes."));
                        let row_height = ui.spacing().interact_size.y;
                        egui::ScrollArea::vertical().id_salt("source-list").max_height(146.0).show_rows(
                            ui,
                            row_height,
                            sources.len(),
                            |ui, range| {
                                for index in range {
                                    let n = index + 1;
                                    let mut active = !draft.options.disabled.contains(&n);
                                    let changed =
                                        ui.add_enabled(draft.options.dark_frame != Some(n), egui::Checkbox::new(&mut active, name(n))).changed();
                                    if changed && !measuring(ui) {
                                        if active {
                                            draft.options.disabled.retain(|&f| f != n);
                                        } else {
                                            draft.options.disabled.push(n);
                                        }
                                    }
                                }
                            },
                        );
                        if !measuring(ui) && ui.button(text.label("Enable all frames")).clicked() {
                            draft.options.disabled.clear();
                        }
                    });
                    if !draft.options.disabled.is_empty() {
                        ui.label(text.format("{} frames disabled", &[("", FormatArg::Count(draft.options.disabled.len()))]));
                    }
                    if draft.options.inspect_source.is_none() {
                        source_brush::controls(ui, &mut draft, sources, text);
                    }
                    let label = text.label("Dark frame");
                    let none = text.label("None");
                    let face = draft.options.dark_frame.map(&name).unwrap_or_else(|| none.to_owned());
                    let current = draft.options.dark_frame;
                    let dark_disabled = draft.options.disabled.clone();
                    let mut picked = None;
                    crate::menus::dropdown_menu(ui, "combo:darkFrame", label, &face, Some(190.0), |ui| {
                        if crate::menus::menu_row(ui, 0usize, None, none, None, current.is_none(), true) {
                            picked = Some(None);
                        }
                        for i in 1..=sources.len() {
                            if crate::menus::menu_row(ui, i, None, &name(i), None, current == Some(i), !dark_disabled.contains(&i)) {
                                picked = Some(Some(i));
                            }
                        }
                    });
                    if let Some(picked) = picked
                        && !measuring(ui)
                    {
                        draft.options.dark_frame = picked;
                    }
                    if draft.options.dark_frame.is_some() {
                        ui.label(
                            text.label("Use the same camera, exposure time, ISO and sensor temperature. Serial numbers are checked when present."),
                        );
                    }
                    if draft.options.mode == api::StackMode::StarTrails {
                        draft.options.align = false;
                        ui.checkbox(&mut draft.options.sequence, text.label("Save PNG sequence"));
                        if draft.options.sequence {
                            ui.label(
                                text.label(
                                    "One full-size PNG per step in a new folder beside the first source. Completed frames remain if cancelled.",
                                ),
                            );
                        }
                        let mut fade = f64::from(draft.options.trail_decay);
                        if num(ui, &api::DECAY, &mut fade, text) {
                            draft.options.trail_decay = fade.round() as u8;
                        }
                        let mut gap = f64::from(draft.options.gap_pixels);
                        if num(ui, &api::GAP, &mut gap, text) {
                            draft.options.gap_pixels = gap.round() as u8;
                        }
                        ui.label(text.label("Fixed camera · up to 2048 frames in grid order"));
                    } else {
                        draft.options.sequence = false;
                        draft.options.trail_decay = 0;
                        draft.options.gap_pixels = 0;
                        ui.checkbox(&mut draft.options.align, text.label("Auto Align"));
                    }
                }
                options(ui, &mut draft.options, sources.len(), text);
            });
        });
    });
    if !measuring(ui) {
        *state = draft;
    }
}

/// Where a preview of `size` pixels is drawn in `area`: fitted, or zoomed in on the point `zoom`
/// to one preview pixel per screen pixel (at least twice the fitted size), kept over the box
/// where it covers it. Returns the rectangle and the point actually at the middle.
pub fn preview_rect(area: Rect, size: [usize; 2], ppp: f32, zoom: Option<(f32, f32)>) -> (Rect, Option<(f32, f32)>) {
    let (w, h) = (size[0].max(1) as f32, size[1].max(1) as f32);
    let fit = (area.width() / w).min(area.height() / h);
    let Some((u, v)) = zoom else {
        return (Rect::from_center_size(area.center(), vec2(w * fit, h * fit)), None);
    };
    let s = (1.0 / ppp.max(0.1)).max(fit * 2.0);
    let img = vec2(w * s, h * s);
    // the point clicked to the middle, but no gap at an edge where the image covers the box
    let axis = |t: f32, len: f32, lo: f32, centre: f32, span: f32| -> (f32, f32) {
        if len <= span {
            return (centre - len / 2.0, 0.5);
        }
        let start = (centre - t.clamp(0.0, 1.0) * len).clamp(lo + span - len, lo);
        (start, (centre - start) / len)
    };
    let (x, u) = axis(u, img.x, area.left(), area.center().x, area.width());
    let (y, v) = axis(v, img.y, area.top(), area.center().y, area.height());
    (Rect::from_min_size(egui::pos2(x, y), img), Some((u, v)))
}

/// Click on the preview: zoom in on the point clicked, or back out; drag pans while zoomed in.
fn preview_input(view: &mut ViewState, ui: &Ui, clicked: bool, resp: &Response, img: Rect) {
    let zoomed = view.zoom.is_some();
    if resp.hovered() {
        let cursor = match (zoomed, resp.dragged()) {
            (false, _) => egui::CursorIcon::ZoomIn,
            (true, false) => egui::CursorIcon::Grab,
            (true, true) => egui::CursorIcon::Grabbing,
        };
        ui.ctx().set_cursor_icon(cursor);
    }
    if clicked {
        let next = if zoomed {
            None
        } else {
            resp.interact_pointer_pos()
                .map(|q| (((q.x - img.left()) / img.width()).clamp(0.0, 1.0), ((q.y - img.top()) / img.height()).clamp(0.0, 1.0)))
        };
        view.apply(&api::Intent::Zoom(next));
    } else if resp.dragged()
        && let Some((u, v)) = view.zoom
    {
        let d = resp.drag_delta();
        view.apply(&api::Intent::Zoom(Some((u - d.x / img.width(), v - d.y / img.height()))));
    }
}

fn register(ui: &Ui, id: impl Into<String>, response: &Response) {
    if !measuring(ui) {
        registry::register_response(id, response.rect, response);
    }
}

fn check(ui: &mut Ui, id: &str, label: &str, value: &mut bool, enabled: bool, text: &dyn Text) {
    let shown = Checkbox::new(Bind::bound(value)).id_salt(id).label(text.label(label).to_owned()).enabled(enabled).show(ui);
    // The labelled row is the checkbox's hit (box and label), as egui keeps its response: register that, not the box.
    if !measuring(ui) {
        registry::register_response(id, shown.response.interact_rect, &shown.response);
    }
}

/// One keyboard group per parameter; retain the deghost button ids already used by scripts.
fn choices(ui: &mut Ui, id: &str, label: &str, options: &[(&str, &str)], value: &mut String, horizontal: bool, text: &dyn Text) {
    DisplayText::new(text.label(label).to_owned()).shade(Shade::Muted).show(ui);
    let measuring_now = measuring(ui);
    let body = |ui: &mut Ui, _: &mut craft::ui::contract::BodyCx<'_>| {
        let members = |ui: &mut Ui| {
            for (index, (key, label)) in options.iter().enumerate() {
                let response = Radio::new((*key).to_owned()).id_salt((id, index)).label(text.label(label).to_owned()).show(ui);
                register(ui, format!("button:{id}-{index}"), &response);
            }
        };
        if horizontal {
            ui.horizontal_wrapped(members);
        } else {
            ui.vertical(members);
        }
    };
    // Native columns and SDK containers do not share a flow cursor. Measure in the actual column,
    // then mount once there, rather than filling the enclosing dialog a second time.
    let width = ui.available_width().max(1.0);
    let mut probe = value.clone();
    let child =
        ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(ui.cursor().min, vec2(width, f32::INFINITY))).sizing_pass().invisible());
    let size = RadioGroup::new(text.label(label).to_owned(), Bind::bound(&mut probe)).id_salt(id).measure_in(&child, Proposal::Width(width), body);
    let (rect, _) = ui.allocate_exact_size(vec2(width, size.y.max(24.0)), Sense::hover());
    if measuring_now {
        return;
    }
    RadioGroup::new(text.label(label).to_owned(), Bind::bound(value)).id_salt(id).show_at(ui, rect, body);
}

/// Only the draft is written here: no preference save, merge job, selection or file operation.
pub fn options(ui: &mut Ui, opts: &mut MergeOptions, photo_count: usize, text: &dyn Text) {
    let mut draft = opts.clone();
    if draft.is_pano() {
        choices(
            ui,
            "mergeProjection",
            "Projection",
            &[("auto", "Auto Select"), ("spherical", "Spherical"), ("cylindrical", "Cylindrical"), ("perspective", "Perspective")],
            &mut draft.projection,
            false,
            text,
        );
        ui.add_space(4.0);
        let mut warp = draft.boundary_warp;
        if num(ui, &api::BOUNDARY_WARP, &mut warp, text) {
            draft.boundary_warp = warp.round();
        }
        check(ui, "check:merge.fillEdges", "Fill Edges", &mut draft.fill_edges, true, text);
        check(ui, "check:merge.autoCrop", "Auto Crop", &mut draft.auto_crop, true, text);
        ui.add_space(4.0);
    }
    if draft.is_hdr() {
        check(ui, "check:merge.align", "Auto Align", &mut draft.align, true, text);
        choices(
            ui,
            "mergeDeghost",
            "Deghost Amount",
            &[("none", "None"), ("low", "Low"), ("medium", "Med"), ("high", "High")],
            &mut draft.deghost,
            true,
            text,
        );
        if draft.command == "merge.hdr" {
            let enabled = draft.deghost != "none";
            check(ui, "check:merge.showOverlay", "Show Deghost Overlay", &mut draft.show_overlay, enabled, text);
        }
        if draft.command == "merge.hdrPanorama" {
            let mut bracket = f64::from(draft.bracket);
            if num(ui, &api::BRACKET, &mut bracket, text) {
                draft.bracket = bracket.round() as u32;
            }
        }
        ui.add_space(4.0);
    }
    check(ui, "check:merge.autoSettings", "Auto Settings", &mut draft.auto_settings, true, text);
    check(ui, "check:merge.stack", "Create Stack", &mut draft.stack, true, text);
    ui.add_space(8.0);
    DisplayText::new(text.format("{} photos", &[("", FormatArg::Count(photo_count))])).shade(Shade::Muted).show(ui);
    if !measuring(ui) {
        *opts = draft;
    }
}

/// Keep the product's hover Up/Down shortcut (Shift = five steps) beside the SDK's
/// focused slider navigation. Text editing always owns its own arrow keys.
fn hover_keys(ui: &mut Ui, spec: &api::SliderSpec, row: Rect, track_key: egui::Id, value: &mut f64) {
    if measuring(ui)
        || !ui.is_enabled()
        || !ui.rect_contains_pointer(row)
        || craft::ui::runtime::focus::focused_rec(ui.ctx()).is_some_and(|focus| focus.stop.text)
    {
        return;
    }
    let (up, down, shift) = ui.input_mut(|input| {
        let shift = input.modifiers.shift;
        let modifiers = if shift { egui::Modifiers::SHIFT } else { egui::Modifiers::NONE };
        (input.consume_key(modifiers, egui::Key::ArrowUp), input.consume_key(modifiers, egui::Key::ArrowDown), shift)
    });
    if up || down {
        // The runtime has already routed a focused slider its own copy of the key.
        // Settle only the matching move for this track: the app owns hovered Up/Down
        // (Shift = 5), while the SDK still owns other axes, editing and accessibility.
        use craft::ui::runtime::{focus, keys};
        if let Some(track) =
            ui.data(|d| d.get_temp::<egui::Id>(track_key)).filter(|id| focus::focused_rec(ui.ctx()).is_some_and(|f| f.stop.id == *id))
        {
            let mut intents = keys::intents_of(ui.ctx(), Some(track), false);
            let took = intents.take_move_where(|mv, mods| {
                mods.extend == shift && !mods.fine && !mods.lead && ((up && mv == keys::NavMove::Up) || (down && mv == keys::NavMove::Down))
            });
            if took.is_some() {
                keys::settle(ui.ctx(), Some(track), &intents);
            }
        }
        *value = nudged(spec, *value, if up { 1.0 } else { -1.0 } * if shift { 5.0 } else { 1.0 });
    }
    let (dx, dy) = ui.input(|input| (input.smooth_scroll_delta.x, input.smooth_scroll_delta.y));
    let key = ui.scope_id().with(("merge-side-wheel", spec.id));
    if dx.abs() <= dy.abs() {
        ui.data_mut(|data| data.remove::<f32>(key));
        return;
    }
    ui.input_mut(|input| input.smooth_scroll_delta = egui::Vec2::ZERO);
    let unit = crate::theme::WHEEL_LINE_POINTS;
    let remainder = ui.data(|data| data.get_temp::<f32>(key)).unwrap_or(0.0);
    let total = (remainder + dx).clamp(-10.0 * unit, 10.0 * unit);
    let steps = (total / unit).trunc();
    ui.data_mut(|data| data.insert_temp(key, total - steps * unit));
    if steps != 0.0 {
        *value = nudged(spec, *value, f64::from(steps));
    }
}

/// The model's nudge unit for the simple, stepped sliders in this dialog.
fn nudged(spec: &api::SliderSpec, value: f64, steps: f64) -> f64 {
    let step = spec.step.max(1e-9);
    let unit = ((spec.max - spec.min) / 200.0 / step).round().max(1.0) * step;
    (((value + steps * unit) / step).round() * step).clamp(spec.min, spec.max)
}

pub(super) fn num(ui: &mut Ui, spec: &api::SliderSpec, value: &mut f64, text: &dyn Text) -> bool {
    let before = *value;
    let mut current = before;
    let label = ui.label(text.label(spec.label));
    // The caption resets the value on a double click: the framework senses it, as a pointer-only target.
    if !measuring(ui) {
        let caption = target::target(ui, ("merge-caption", spec.id), label.rect, Target::new(text.label(spec.label)).pointer_only());
        registry::register_response(format!("sliderLabel:{}", spec.id), label.rect, &caption.response);
        if caption.double_clicked() {
            current = spec.default;
        }
    }
    let row = Rect::from_min_max(label.rect.min, egui::pos2(ui.max_rect().right(), ui.cursor().min.y + 24.0));
    let track_key = ui.scope_id().with(("merge-focused-track", spec.id));
    hover_keys(ui, spec, row, track_key, &mut current);
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 72.0).max(1.0);
        let (rect, _) = ui.allocate_exact_size(vec2(width, 24.0), Sense::hover());
        let record_id = ui.scope_id().with(("merge-track", spec.id));
        let (shown, record) = craft::ui::runtime::inspect::record(ui, record_id, |ui| {
            Slider::new(Bind::bound(&mut current).reset(spec.default), spec.min..=spec.max)
                .id_salt(("merge-slider", spec.id))
                .label(text.label(spec.label).to_owned())
                .step(spec.step)
                // LightCraft's slider keys: Shift steps five times, as the develop sliders do.
                .key_policy(craft::ui::runtime::keys::ScalarKeyPolicy::new(spec.step).model_step(spec.step).shift_factor(5.0))
                .show_at(ui, rect)
        });
        // Automation fractions describe the value span, which runs between the endpoint thumb centres.
        let half_thumb = record
            .as_ref()
            .and_then(|record| {
                record.hits.iter().find(|hit| hit.owner == shown.response.id && hit.part.is_some_and(|part| part.key == Slider::THUMB))
            })
            .map_or(0.0, |hit| hit.bounds.width() * 0.5);
        let span = shown.response.rect.shrink2(vec2(half_thumb, 0.0));
        if !measuring(ui) {
            ui.data_mut(|d| d.insert_temp(track_key, shown.response.id));
            registry::register_response(format!("slider:{}", spec.id), span, &shown.response);
        }
        let mut exact = Some(current);
        let (rect, _) = ui.allocate_exact_size(vec2(64.0, 24.0), Sense::hover());
        let shown = NumberField::new(text.label(spec.label).to_owned(), Bind::bound(&mut exact).reset(Some(spec.default)))
            .id_salt(("merge-number", spec.id))
            .range(spec.min..=spec.max)
            .step(spec.step)
            .snap_typed(true)
            .commit_decimals(spec.decimals as usize)
            .fixed_decimals(spec.decimals as usize)
            .show_at(ui, rect);
        register(ui, format!("sliderValue:{}", spec.id), &shown.response);
        register(ui, format!("sliderField:{}", spec.id), &shown.response);
        // A field's Escape abandons its draft, not the whole merge dialog.
        if !measuring(ui) && shown.events.iter().any(|event| matches!(event, craft::behavior::EditEvent::Cancel { .. })) {
            registry::take_escape(ui.ctx());
        }
        if let Some(exact) = exact.filter(|v| v.is_finite()) {
            current = exact;
        }
    });
    if !measuring(ui) {
        *value = current;
    }
    *value != before
}

fn linear_notice(text: &dyn Text, code: &str) -> Option<String> {
    Some(
        text.label(match code {
            "noExposureTimes" => "Merged without undoing the camera's tone curve: a photo has no exposure time to measure it with.",
            "sameExposure" => "Merged without undoing the camera's tone curve: the photos have the same exposure, so it can't be measured.",
            "tooFewSamples" => "Merged without undoing the camera's tone curve: the photos have too few smooth areas to measure it.",
            "tooFewLevels" => "Merged without undoing the camera's tone curve: the photos cover too few tones to measure it.",
            "noFit" => "Merged without undoing the camera's tone curve: it could not be measured.",
            "noGain" => "Merged without undoing the camera's tone curve: the photos show no clear curve to undo.",
            "mixed" => "Merged without undoing the camera's tone curve: only some positions are JPEG brackets, and one curve can't serve them all.",
            _ => return None,
        })
        .to_owned(),
    )
}

fn omitted_photos(ui: &mut Ui, info: &PreviewInfo, text: &dyn Text) {
    if info.omitted_total == 0 {
        return;
    }
    let t = Tokens::get(ui.ctx());
    let total = info.used.saturating_add(info.omitted_total);
    ui.label(
        egui::RichText::new(
            text.format("{used} of {total} photos included", &[("used", FormatArg::Count(info.used)), ("total", FormatArg::Count(total))]),
        )
        .strong()
        .color(t.caution),
    );
    ui.label(text.label("Craftone could not align these photos with the included set. Review the preview before merging."));
    omitted_names(ui, info.omitted.iter().map(String::as_str));
}

/// The omitted photos' file names, scrolling past a few; each one's full path on hover.
fn omitted_names<'a>(ui: &mut Ui, paths: impl Iterator<Item = &'a str>) {
    egui::ScrollArea::vertical().id_salt("merge-omitted").max_height(76.0).show(ui, |ui| {
        for path in paths {
            let name = std::path::Path::new(path).file_name().and_then(|s| s.to_str()).unwrap_or(path);
            ui.add(egui::Label::new(name).wrap()).on_hover_text(path);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Rect {
        Rect::from_min_size(egui::pos2(100.0, 50.0), vec2(520.0, 360.0))
    }

    #[test]
    fn the_preview_fits_until_clicked() {
        let (r, zoom) = preview_rect(area(), [1024, 683], 1.0, None);
        assert_eq!(zoom, None);
        assert!((r.width() - 520.0).abs() < 0.5 && r.height() < 360.0 && (r.center() - area().center()).length() < 0.5, "{r:?}");
    }

    /// Like Lightroom's: a click zooms in to one preview pixel per screen pixel on the point clicked.
    #[test]
    fn a_click_zooms_in_on_the_point_clicked() {
        // a panorama preview, wide enough that one pixel per pixel is more than twice the fitted size
        let (r, zoom) = preview_rect(area(), [1600, 1000], 1.0, Some((0.4, 0.55)));
        assert_eq!(r.size(), vec2(1600.0, 1000.0));
        let (u, v) = zoom.unwrap();
        assert!((u - 0.4).abs() < 1e-4 && (v - 0.55).abs() < 1e-4, "{u} {v}");
        let at = r.min + vec2(r.width() * 0.4, r.height() * 0.55);
        assert!((at - area().center()).length() < 0.5, "the point clicked is in the middle: {at:?}");
        // on a Retina screen, one preview pixel per physical pixel, but always at least twice the fitted size
        let (r, _) = preview_rect(area(), [1024, 683], 2.0, Some((0.5, 0.5)));
        assert!((r.width() - 1040.0).abs() < 0.5, "{r:?}");
    }

    /// Zoomed in near a corner (or panned past it), the image still covers the box.
    #[test]
    fn a_zoomed_preview_stays_over_the_box() {
        for p in [(0.0, 0.0), (1.0, 1.0), (-3.0, 7.0)] {
            let (r, zoom) = preview_rect(area(), [1024, 683], 1.0, Some(p));
            assert!(r.contains_rect(area()), "{p:?}: {r:?}");
            let (u, v) = zoom.unwrap();
            assert!((0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v), "{p:?}: {u} {v}");
        }
        // a wide panorama is shorter than the box: centred up and down
        let (r, _) = preview_rect(area(), [1024, 120], 1.0, Some((0.9, 0.0)));
        assert!((r.center().y - area().center().y).abs() < 0.5 && r.left() < area().left() && r.right() >= area().right(), "{r:?}");
    }
}
