//! Faces surfaces: Settings ▸ Faces, the setup banner, model rows, licence terms and the inline
//! name editor.

use craft::ui::buttons::{Button, Link};
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, Props as _, Show as _};
use egui::{RichText, Ui};
use lightcraft_workspace_api::dialogs::faces::{
    self as api, Download, DownloadState, Editor, GpuDevice, InspectKind, Model, ModelTerms, ModelsSnapshot, RowAction, ScanProgress, SelfTest,
    SettingsAction, Setup, TermsAction,
};

use crate::dialogs::controls;
use crate::form::measuring;
use crate::progress::{self, Progress};
use crate::registry;
use crate::settings::controls::{heading, hint};
use crate::text::{FormatArg, Text};
use crate::text_field;
use crate::theme::Tokens;

fn control_response(ui: &Ui, id: impl Into<String>, response: &egui::Response) {
    if !measuring(ui) {
        registry::register_response(id, response.rect, response);
    }
}

struct FaceButton {
    response: egui::Response,
    activated: bool,
}

impl FaceButton {
    fn clicked(&self) -> bool {
        self.activated
    }

    fn on_hover_text(mut self, text: impl Into<egui::WidgetText>) -> Self {
        self.response = self.response.on_hover_text(text);
        self
    }
}

/// SDK activation stays intact through tooltip chains; the app retains its automation ids.
fn face_button(ui: &mut Ui, id: &str, label: &str, enabled: bool) -> FaceButton {
    show_face_button(ui, id, enabled, Button::new(label.to_owned()))
}

/// [`face_button`] with no fill or border until hovered, for the setup banner.
fn quiet_face_button(ui: &mut Ui, id: &str, label: &str) -> FaceButton {
    show_face_button(ui, id, true, Button::new(label.to_owned()).variant(craft::theme::Variant::GHOST))
}

fn show_face_button(ui: &mut Ui, id: &str, enabled: bool, button: Button<'_>) -> FaceButton {
    let shown = button.id_salt(("faces", id)).enabled(enabled).show(ui);
    control_response(ui, id, &shown.response);
    FaceButton { activated: !measuring(ui) && shown.clicked(), response: shown.response }
}

/// Browser dispatch belongs to host services, not a second SDK URL-opening action.
fn face_link(ui: &mut Ui, id: &str, label: &str) -> bool {
    let shown = Link::new(label.to_owned()).id_salt(("faces", id)).show(ui);
    control_response(ui, id, &shown.response);
    !measuring(ui) && shown.clicked()
}

fn licence_line(model: &Model, text: &impl Text) -> String {
    let (name, terms) = model.licence.line_parts();
    format!("{} · {}", text.label(name), text.label(terms))
}

fn gpu_section(ui: &mut Ui, t: &Tokens, snapshot: &ModelsSnapshot, text: &impl Text, actions: &mut Vec<SettingsAction>) {
    heading(ui, t, "Processor", text.label("Processor"));
    let mut cpu = snapshot.gpu.cpu_only;
    let before = cpu;
    let shown =
        Checkbox::new(Bind::given(cpu)).id_salt("settings.facesCpuOnly").label(text.label("Run face models on the CPU only").to_owned()).show(ui);
    if !measuring(ui) {
        registry::register_response("check:settings.facesCpuOnly", shown.response.rect, &shown.response);
        if ui.is_enabled()
            && let Some(&next) = shown.events.committed()
            && next != before
        {
            cpu = next;
            actions.push(SettingsAction::SetCpuOnly(cpu));
        }
    }
    for (what, label, device) in [("detection", "Detection", &snapshot.gpu.detection), ("recognition", "Recognition", &snapshot.gpu.recognition)] {
        let (shown_text, why) = match device {
            GpuDevice::NotLoaded => (text.label("Not loaded yet").to_owned(), None),
            GpuDevice::Checking => (text.label("Checking the GPU…").to_owned(), None),
            GpuDevice::Device(device) => (device.clone(), None),
            GpuDevice::Cpu(why) => (text.label("CPU").to_owned(), why.as_deref()),
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(text.label(label)).color(t.text_dim));
            if matches!(device, GpuDevice::Checking) {
                progress::spinner(ui, 12.0);
            }
            let r = ui.label(shown_text);
            if !measuring(ui) {
                registry::register(ui, format!("faces:device:{what}"), r.rect);
            }
            if let Some(why) = why {
                r.on_hover_text(api::sentence(why));
            }
        });
    }
    hint(ui, t, text.label("A face model uses the GPU only when a check shows it gives the same results faster."));
}

fn scan_progress(ui: &mut Ui, t: &Tokens, scan: ScanProgress, text: &impl Text) {
    let ScanProgress { active: _, pending: left, peak, indexed: faces } = scan;
    if left == 0 {
        hint(ui, t, &text.format("{faces} faces learned.", &[("faces", FormatArg::Count(faces as usize))]));
        return;
    }
    let line = text.format(
        "Scanning photos for faces: {left} left · {faces} faces so far",
        &[("left", FormatArg::Count(left as usize)), ("faces", FormatArg::Count(faces as usize))],
    );
    Progress::new(Some(1.0 - left as f32 / peak.max(1) as f32)).label(line).widget("faces:scanProgress").show(ui);
}

/// Render one model row and return the action it asked for, if any.
pub fn model_row(ui: &mut Ui, t: &Tokens, model: &Model, download: Option<&Download>, can_run: bool, text: &impl Text) -> Option<RowAction> {
    let id = model.id.clone();
    let detector = model.role.is_detector();
    let installed = model.installed;
    let selected = model.selected;
    let dl_state = if installed { None } else { download.map(|download| download.state) };
    // A build that cannot run recognition models has no use for a download.
    let host = if can_run { model.download_host.as_str() } else { "" };
    let mut action = None;
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(0, 3)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(text.label(&model.name)).color(t.text));
                    let size = api::mb(model.size_bytes);
                    if !size.is_empty() {
                        ui.label(RichText::new(size).color(t.text_dim));
                    }
                    if selected {
                        ui.label(RichText::new(text.label("in use")).color(t.accent));
                    } else if installed {
                        ui.label(RichText::new(text.label("installed")).color(t.text_dim));
                    }
                });
                ui.label(RichText::new(licence_line(model, text)).font(t.font(11.5)).color(if model.licence.commercial == api::Commercial::Yes {
                    t.text_dim
                } else {
                    t.caution
                }));
                // How fast it is, as times faster than a ResNet-100 model, with whether it passed
                // its test when it has been installed.
                let speed = model.speed_text.as_deref().map(|speed| text.label(speed));
                let (line, ok) = match model.self_test {
                    Some(SelfTest { ok: true }) => {
                        (Some(speed.map_or_else(|| text.label("Works").to_owned(), |speed| format!("{} · {speed}", text.label("Works")))), true)
                    }
                    Some(SelfTest { ok: false }) => (Some(text.label("Failed its last test").to_owned()), false),
                    None => (speed.map(str::to_owned), true),
                };
                if let Some(line) = line {
                    ui.label(RichText::new(line).font(t.font(11.5)).color(if ok { t.text_dim } else { t.caution }));
                }
                match (dl_state, download) {
                    (Some(DownloadState::Running), Some(download)) => {
                        let (got, total) = (download.bytes, download.total);
                        let line = if total > 0 && got >= total {
                            text.label("Checking…").to_owned()
                        } else {
                            let got = api::mb(Some(got));
                            let total = api::mb(Some(total));
                            text.format(
                                "{got} of {total} from {host}",
                                &[("got", FormatArg::Text(&got)), ("total", FormatArg::Text(&total)), ("host", FormatArg::Text(host))],
                            )
                        };
                        Progress::new(progress::fraction_of(got, total))
                            .label(line)
                            .width(progress::ROW_WIDTH.min(ui.available_width()))
                            .widget(format!("faces:progress:{id}"))
                            .show(ui);
                    }
                    (Some(DownloadState::Done), _) => {
                        ui.horizontal(|ui| {
                            progress::spinner(ui, 12.0);
                            ui.label(RichText::new(text.label("Downloaded and checked. Installing…")).font(t.font(11.5)).color(t.text_dim));
                        });
                    }
                    (Some(DownloadState::Failed), Some(download)) => {
                        let why = api::sentence(download.error.as_deref().unwrap_or_else(|| text.label("The download failed")));
                        ui.add(egui::Label::new(RichText::new(why).font(t.font(11.5)).color(t.caution)).wrap());
                    }
                    _ => {}
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if installed {
                    let r = face_button(ui, &format!("faces:remove:{id}"), text.label("Remove"), true);
                    if r.clicked() {
                        action = Some(RowAction::Remove(id.clone()));
                    }
                    if !selected && !detector {
                        let r = face_button(ui, &format!("faces:use:{id}"), text.label("Use"), true);
                        if r.clicked() {
                            action = Some(RowAction::Use(id.clone()));
                        }
                    }
                } else {
                    match dl_state {
                        Some(DownloadState::Running) => {
                            let r = face_button(ui, &format!("faces:cancelDownload:{id}"), text.label("Cancel"), true);
                            if r.clicked() {
                                action = Some(RowAction::CancelDownload(id.clone()));
                            }
                        }
                        // The engine installs it within a moment; nothing to press.
                        Some(DownloadState::Done) => {}
                        _ => {
                            if let Some(url) = &model.source {
                                let r = face_button(ui, &format!("faces:get:{id}"), text.label("Open page"), true).on_hover_text(
                                    text.label("Opens the model's own page in your browser, to read about it or get the file yourself."),
                                );
                                if r.clicked() {
                                    action = Some(RowAction::OpenPage(url.clone()));
                                }
                            }
                            if !host.is_empty() {
                                let label = if dl_state == Some(DownloadState::Failed) { "Try again" } else { "Download" };
                                let size = api::mb(model.size_bytes);
                                let tail = if detector { "" } else { ", starts using it" };
                                let tip = text.format(
                                    "Shows the model's terms, then downloads {size} from {host} and installs it{tail}. Nothing else is sent.",
                                    &[("size", FormatArg::Text(&size)), ("host", FormatArg::Text(host)), ("tail", FormatArg::Text(tail))],
                                );
                                let r = face_button(ui, &format!("faces:download:{id}"), text.label(label), true).on_hover_text(tip);
                                if r.clicked() {
                                    action = Some(RowAction::Download(id.clone()));
                                }
                            }
                        }
                    }
                }
            });
        });
    });
    action
}

/// The Settings ▸ Faces tab.
pub fn settings_tab(
    ui: &mut Ui,
    t: &Tokens,
    snapshot: &ModelsSnapshot,
    scan: ScanProgress,
    can_pick_model_file: bool,
    text: &impl Text,
) -> Vec<SettingsAction> {
    let mut actions = Vec::new();
    heading(ui, t, "Face recognition", text.label("Face recognition"));
    if !snapshot.dir_available {
        hint(ui, t, text.label("This build has nowhere to keep face models, so the model list is not available. (The desktop app has.)"));
        return actions;
    }
    let on = snapshot.enabled;
    let runtime = snapshot.runtime;
    let usable = snapshot.usable_embedder();
    let can_toggle = snapshot.can_toggle();
    let toggle = Checkbox::new(Bind::given(on))
        .id_salt("settings.facesEnabled")
        .label(text.label("Recognise faces (experimental)").to_owned())
        .enabled(can_toggle);
    // The SDK resolves its own disabled state; raw egui response flags need not mirror it.
    // Use an ordinary tooltip only while disabled, without adding a disabled focus stop.
    let toggle = if can_toggle && ui.is_enabled() { toggle } else { toggle.tooltip(text.label("Choose a model below (Use) to start.").to_owned()) };
    let toggle = toggle.show(ui);
    control_response(ui, "check:settings.facesEnabled", &toggle.response);
    if !measuring(ui)
        && ui.is_enabled()
        && can_toggle
        && let Some(&next) = toggle.events.committed()
        && next != on
    {
        actions.push(SettingsAction::Enable(next));
    }
    hint(ui, t, text.label("Suggests who is in a photo from the faces you have named. Everything stays on your computer."));
    if !runtime {
        hint(ui, t, text.label("This build cannot run recognition models: they can be added and chosen, not used."));
    } else if !usable {
        hint(ui, t, text.label("Choose a model below (Use) to start."));
    } else if on && scan.active {
        scan_progress(ui, t, scan, text);
    }
    gpu_section(ui, t, snapshot, text, &mut actions);
    heading(ui, t, "Face detector", text.label("Face detector"));
    for model in snapshot.detectors() {
        if let Some(action) = model_row(ui, t, model, snapshot.download(&model.id), runtime, text) {
            actions.push(settings_action(action));
        }
    }
    if !snapshot.has_installed_detector() {
        hint(ui, t, text.label("Detect Faces (Photo menu) needs it: a small one-time download."));
    }
    heading(ui, t, "Recognition models", text.label("Recognition models"));
    for model in snapshot.embedders() {
        if let Some(action) = model_row(ui, t, model, snapshot.download(&model.id), runtime, text) {
            actions.push(settings_action(action));
        }
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let r = face_button(ui, "faces:addModel", text.label("Add a model file…"), can_pick_model_file);
        if r.clicked() {
            actions.push(SettingsAction::AddModel);
        }
        ui.label(RichText::new(text.label("or drop a .onnx file on the window")).color(t.text_dim));
    });
    // What is wrong with the user's own catalog (`catalog.json` in the models folder), if anything.
    for error in snapshot.catalog_errors.iter().take(3) {
        ui.add(egui::Label::new(RichText::new(format!("catalog.json: {error}")).font(t.font(11.5)).color(t.caution)).wrap());
    }
    if let Some(detector) = snapshot.detector() {
        ui.add_space(4.0);
        let name = text.label(&detector.name);
        let size = api::mb(detector.size_bytes);
        hint(
            ui,
            t,
            &text.format(
                "Faces are found by {detector} ({size}, included).",
                &[("detector", FormatArg::Text(name)), ("size", FormatArg::Text(&size))],
            ),
        );
    }
    actions
}

fn settings_action(action: RowAction) -> SettingsAction {
    match action {
        RowAction::Remove(id) => SettingsAction::Remove(id),
        RowAction::Use(id) => SettingsAction::Use(id),
        RowAction::CancelDownload(id) => SettingsAction::CancelDownload(id),
        RowAction::OpenPage(url) => SettingsAction::OpenPage(url),
        RowAction::Download(id) => SettingsAction::Download(id),
    }
}

/// A slim line under a view's heading offering to set recognition up, shown only while it is not set up.
pub fn setup_banner(ui: &mut Ui, step: Setup, text: &impl Text) -> bool {
    let Some((message, button)) = step.prompt() else { return false };
    let t = Tokens::get(ui.ctx());
    let mut clicked = false;
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(12, 6)).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(text.label(message)).font(t.font(12.5)).color(t.text_dim));
            let r = quiet_face_button(ui, "faces:setup", text.label(button));
            if r.clicked() {
                clicked = true;
            }
        });
    });
    clicked
}

/// The body of the "Add Face Model" dialog: what the file is, its terms, and the accept box.
pub fn model_dialog(ui: &mut Ui, t: &Tokens, terms: &ModelTerms, accepted: &mut bool, text: &impl Text) -> TermsAction {
    let mut action = TermsAction::default();
    if terms.kind == InspectKind::Unsupported {
        ui.label(RichText::new(text.label("This file cannot be used yet")).font(t.semibold(13.5)).color(t.caution));
        let reason = terms.reason.as_deref().unwrap_or("It is not a face recognition model Craftone understands");
        ui.add(egui::Label::new(RichText::new(api::sentence(reason)).color(t.text_label)).wrap());
        let size = api::mb(terms.size_bytes);
        ui.label(RichText::new(format!("{} · {size}", terms.file_name)).color(t.text_dim));
        return action;
    }
    let model = terms.model.as_ref();
    let name = model.map(|m| m.name.as_str()).filter(|n| !n.is_empty()).unwrap_or(&terms.file_name);
    ui.horizontal(|ui| {
        ui.label(RichText::new(name).font(t.semibold(14.0)).color(t.text));
        ui.label(RichText::new(api::mb(terms.size_bytes)).color(t.text_dim));
    });
    if terms.already_installed {
        ui.label(RichText::new(text.label("Already installed. Installing again is harmless.")).color(t.text_dim));
    }
    let download = terms.is_download();
    let detector = model.is_some_and(|m| m.role.is_detector());
    if download {
        let host = terms.host.as_deref().unwrap_or("its own repository");
        let tail = if detector { "" } else { ", starts using it and turns face recognition on" };
        let line = text.format(
            "Downloads from {host}. Once it has arrived and checked out, Craftone installs it{tail}.",
            &[("host", FormatArg::Text(host)), ("tail", FormatArg::Text(tail))],
        );
        ui.add(egui::Label::new(RichText::new(line).color(t.text_label)).wrap());
    }
    if let Some(model) = model {
        let (licence_name, terms_key) = model.licence.line_parts();
        let licence = format!("{} · {}", text.label(licence_name), text.label(terms_key));
        let commercial = model.licence.commercial == api::Commercial::Yes;
        ui.label(RichText::new(licence).font(t.semibold(12.5)).color(if commercial { t.text } else { t.caution }));
        if !model.licence.notice.is_empty() {
            ui.add(egui::Label::new(RichText::new(&model.licence.notice).color(t.text_label)).wrap());
        }
        // Provenance is manifest data, not a message key, but its surrounding sentence is translated.
        if let Some(provenance) = terms.provenance() {
            ui.add(
                egui::Label::new(
                    RichText::new(text.format("Trained on: {provenance}", &[("provenance", FormatArg::Text(provenance))])).color(t.text_dim),
                )
                .wrap(),
            );
        }
    }
    if terms.kind == InspectKind::Draft {
        ui.add_space(2.0);
        ui.label(RichText::new(text.label("Craftone does not know this model, so it assumed:")).color(t.text_label));
        for assumption in &terms.assumptions {
            ui.add(egui::Label::new(RichText::new(format!("•  {assumption}")).font(t.font(12.0)).color(t.text_dim)).wrap());
        }
    }
    if let Some(url) = terms.source_url()
        && face_link(ui, "faceModel:page", text.label("Open the model's page"))
    {
        action.open_page = Some(url.to_owned());
    }
    ui.add_space(4.0);
    let before = *accepted;
    controls::check_as(
        ui,
        "faceModel.accept",
        "check:faceModel.accept",
        text.label("I have read these terms and accept them for my own use"),
        accepted,
    );
    if !measuring(ui) && *accepted != before {
        action.accepted = Some(*accepted);
    }
    let closing = if download {
        "Nothing is fetched until you accept. The model is kept on this computer only; Craftone never uploads or shares it."
    } else {
        "The model is kept on this computer only. Craftone never uploads or shares it."
    };
    ui.label(RichText::new(text.label(closing)).font(t.font(11.5)).color(t.text_dim));
    action
}

/// State and suggestions carried into [`name_editor`].
pub struct NameEditor<'a> {
    pub text: &'a mut String,
    pub fresh: &'a mut bool,
    pub candidates: &'a [(String, f32)],
    pub people: &'a [String],
    pub setup: Setup,
}

/// The inline name box under a face: type a name, pick a suggestion, Enter to confirm, Escape to
/// cancel, and offer the next setup step while recognition is not ready.
pub fn name_editor(ctx: &egui::Context, at: egui::Pos2, editor: NameEditor<'_>, text: &impl Text) -> Editor {
    let NameEditor { text: text_value, fresh, candidates, people, setup } = editor;
    let t = Tokens::get(ctx);
    let mut outcome = Editor::Open;
    let mut let_go = false;
    let mut real = false;
    let opening = *fresh;
    let mut draft_text = text_value.clone();
    let mut draft_fresh = *fresh;
    let shown = egui::Area::new(egui::Id::unique("face-name-editor")).order(egui::Order::Foreground).fixed_pos(at).constrain(true).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.set_min_width(230.0);
            real = !measuring(ui);
            // The app's own field: it reads how the edit ended (Return, Esc, or the focus going elsewhere).
            let was_editing = text_field::was_editing(ui.ctx(), "field:faceName");
            let r = text_field::TextField::singleline("field:faceName", &mut draft_text)
                .hint(text.label("Name"))
                .width(220.0)
                .begin_edit(draft_fresh)
                .show(ui, text_field::Options::default());
            if real {
                if draft_fresh && r.editing {
                    draft_fresh = false;
                }
                match r.ending {
                    Some(text_field::Ending::Return) => outcome = Editor::Submit(draft_text.trim().to_string()),
                    Some(text_field::Ending::Escape) => outcome = Editor::Cancel,
                    // Esc with nothing typed has no edit to cancel: the field just lets go of the keyboard
                    // with no ending (a click or Tab away reports its own ending), so a box that was being
                    // edited a pass ago and is not now has been dismissed.
                    None if was_editing && !r.editing && !draft_fresh => let_go = true,
                    _ => {}
                }
            }

            let typed = draft_text.trim().to_lowercase();
            let mut offered: Vec<(String, Option<f32>)> = candidates.iter().take(3).map(|(n, s)| (n.clone(), Some(*s))).collect();
            if !typed.is_empty() {
                for person in people.iter().filter(|person| person.to_lowercase().starts_with(&typed)) {
                    if offered.len() >= 7 {
                        break;
                    }
                    if !offered.iter().any(|(name, _)| name.eq_ignore_ascii_case(person)) {
                        offered.push((person.clone(), None));
                    }
                }
            }
            for (name, score) in offered {
                let label = match score {
                    Some(score) => format!("{name}   {:.0}%", (score * 100.0).max(0.0)),
                    None => name.clone(),
                };
                let (rect, _) = ui.allocate_exact_size(egui::vec2(220.0, 24.0), egui::Sense::hover());
                let shown = Button::new(label).id_salt(("face-name-pick", &name)).variant(craft::theme::Variant::GHOST).show_at(ui, rect);
                control_response(ui, format!("faceName:pick:{name}"), &shown.response);
                if !measuring(ui) && shown.clicked() {
                    outcome = Editor::Submit(name);
                }
            }
            if let Some(label) = setup.short() {
                let shown = Link::new(text.label(label).to_owned()).id_salt("face-name-setup").show(ui);
                control_response(ui, "faces:setup", &shown.response);
                if !measuring(ui) && shown.clicked() {
                    outcome = Editor::Setup;
                }
            }
            ui.label(RichText::new(text.label("Enter to confirm, Esc to cancel")).font(t.font(11.0)).color(t.text_dim));
        });
    });
    if real && *text_value != draft_text {
        *text_value = draft_text;
    }
    if real {
        *fresh = draft_fresh;
    }
    // A press on the box's own buttons (the offer to set recognition up, a suggestion) takes the keyboard from the field
    // first: that is not a dismissal, the button's release follows.
    let pressed_inside = ctx.input(|i| i.pointer.primary_down() && i.pointer.interact_pos().is_some_and(|p| shown.response.rect.contains(p)));
    if let_go && !pressed_inside && matches!(outcome, Editor::Open) {
        outcome = Editor::Cancel;
    }
    // Esc closes the box wherever the keyboard is, as the native box did: also once a Return has ended the field's edit
    // (the field then reports no ending of its own) and before the field has the keyboard.
    // A frame's later passes (the framework reruns a pass it discards) see no events: the Esc holds for its frame.
    let escaped_in = egui::Id::unique("face-name-editor-escaped");
    let frame = ctx.cumulative_frame_nr();
    // (the framework's key stage turns an Escape into a Cancel and takes the key event: `escape_mods` names that one)
    if craft::ui::runtime::keys::escape_mods(ctx).is_some()
        || ctx.input(|i| {
            i.key_pressed(egui::Key::Escape)
                || i.raw.events.iter().any(|e| matches!(e, egui::Event::Key { key: egui::Key::Escape, pressed: true, repeat: false, .. }))
        })
    {
        if real {
            ctx.data_mut(|d| d.insert_temp(escaped_in, frame));
        }
        if real || craft::ui::runtime::measure::active(ctx) {
            outcome = Editor::Cancel;
        }
    }
    if matches!(outcome, Editor::Open) && ctx.data(|d| d.get_temp::<u64>(escaped_in)) == Some(frame) {
        outcome = Editor::Cancel;
    }
    // A click anywhere else closes it (not on the frame it opened, which is the click that opened it).
    if !opening && ctx.input(|i| i.pointer.any_pressed()) && ctx.input(|i| i.pointer.interact_pos()).is_some_and(|p| !shown.response.rect.contains(p))
    {
        outcome = Editor::Cancel;
    }
    outcome
}
