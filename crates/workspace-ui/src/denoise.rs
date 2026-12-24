//! Detail and Settings surfaces for AI Denoise, using display snapshots and typed requests only.
use std::hash::{DefaultHasher, Hash, Hasher};

use craft::behavior::Proposal;
use craft::ui::buttons::Button;
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, Entry, Props as _, Show as _, Sizing};
use craft::ui::pickers::Select;
use egui::{Align, Id, Layout, Margin, Response, RichText, Sense, Ui, vec2};
use lightcraft_workspace_api::denoise::{
    CACHE_LIMITS, Detail, DetailAction, DetailStatus, Download, DownloadState, Licence, Method, MethodChoice, Model, ModelTerms, PhotoState, RunOn,
    Settings, SettingsAction, SettingsRequest, TermsKind, Work,
};

use crate::{
    form::{measuring, register},
    labels::Labels,
    progress,
    registry::{on_live_layer, register_response},
    theme::{Tokens, palette},
};

/// User-facing strings owned by the independent denoise views. Values with braces are formatted by
/// the host once, before the first layout pass.
pub const KEYS: &[&str] = &[
    "AI Denoise",
    "Denoise Method",
    "Built-in",
    "{name} ({version})",
    "{name} (unavailable)",
    "The saved method is unavailable. Choose an installed method or reinstall the saved model.",
    "Making the denoised picture… {}%",
    "Starting…",
    "Waiting to start…",
    "Its denoised picture is not made yet, and pictures are not made on their own (Settings, AI Denoise).",
    "Make it now",
    "Next up for AI Denoise…",
    "In line for AI Denoise ({ahead} ahead)…",
    "Try again",
    "Noise Reduction",
    "Remove Hot Pixels",
    "This build has nowhere to keep your own denoise models, so it cannot use one. (The desktop app has.)",
    "Cleans noise out of raw photos before the picture is built: the AI Denoise Amount slider under Detail sets how much of it you see. \
     Your files are never changed and no extra files are made in your library: the cleaned picture is cached data that is made again when needed.",
    "The default applies when a photo is first denoised. Photos with a saved method keep it.",
    "Default for new denoising: the built-in denoiser.",
    "This build cannot run your own denoise models.",
    "Your own model (optional)",
    "Install from file…",
    "Checking and installing the model…",
    "Model installation failed",
    "To use a model of your own instead of the built-in denoiser, install an ONNX file with denoise-model.json beside it. This build offers no model downloads.",
    "Works on raw files from cameras with a standard (Bayer) sensor. Other files keep their normal noise reduction.",
    "Speed",
    "Automatic",
    "Graphics card",
    "Processor",
    "Automatic uses the graphics card where it is faster than the processor: both are timed on this computer the first time a photo is made.",
    "The processor does the work.",
    "Running on {}.",
    "Running on the processor: {}.",
    "The graphics card is set up when the next photo is made.",
    "Try the graphics card again",
    "Photos",
    "Make the denoised picture of the photos I am looking at",
    "Only photos whose AI Denoise amount is above 0 are made. Exports always make theirs if it is missing.",
    "Denoise all photos with an Amount",
    "Stop",
    "Denoising {name}: {done} of {total} tiles{}",
    " · {queued} waiting",
    "{n} {noun}",
    "photo waiting",
    "photos waiting",
    "photo has its denoised picture.",
    "photos have their denoised picture.",
    "Cache",
    "cached picture",
    "cached pictures",
    "{} · {}. Kept in the library's “denoise” folder; the oldest ones that no photo uses go first when the limit is reached.",
    "Limit",
    "Cache limit",
    "{size} GB",
    "Clear cache",
    "{} MB",
    "{:.1} MB",
    "{} KB",
    "default",
    "installed",
    "Tested and works on this computer",
    "Failed its last test",
    "Checking…",
    "{} of {} from {host}",
    "Downloaded and checked. Installing…",
    "The download failed",
    "Remove",
    "Use Built-in",
    "Set as Default",
    "Cancel",
    "Open page",
    "Opens the model's own page in your browser, to read about it or get the file yourself.",
    "Download",
    "Shows the model's terms, then downloads {} from {host}, installs it and sets it as the default. Nothing else is sent.",
    "Unknown licence",
    "commercial use subject to GPL conditions",
    "commercial use allowed",
    "non-commercial use only",
    "terms unclear",
    "{name} · {terms}",
    "the graphics card",
    "the graphics card is not used",
    "This file cannot be used yet",
    "It is not a denoise model Craftone understands",
    "{file} · {size}",
    "Already installed. Remove it before installing a replacement.",
    "its own repository",
    "sets it as the default for AI Denoise",
    "makes AI Denoise available",
    "Downloads from {host}. Once it has arrived and checked out, Craftone installs it, {after}.",
    "Installs this model and sets it as the default for AI Denoise.",
    "Open the model's page",
    "I have read these terms and accept them for my own use",
    "Nothing is fetched until you accept. The model is kept on this computer only; Craftone never uploads or shares it.",
    "The model is kept on this computer only. Craftone never uploads or shares it.",
    "Trained on: {provenance}",
    "Craftone does not know this model, so it assumed:",
    "•  {assumption}",
];

fn capitalizes(c: char) -> bool {
    !matches!(c, '\u{10A0}'..='\u{10FF}' | '\u{1C90}'..='\u{1CBF}' | '\u{2D00}'..='\u{2D2F}')
}

/// Make an engine reason read as a sentence, leaving Georgian Mkhedruli case alone.
pub fn sentence(s: &str) -> String {
    let s = s.trim();
    let mut chars = s.chars();
    let mut out = match chars.next() {
        Some(first) if capitalizes(first) => first.to_uppercase().chain(chars).collect(),
        _ => s.to_string(),
    };
    if !out.is_empty() && !out.ends_with(['.', '!', '?', '。', '！', '？']) {
        out.push('.');
    }
    out
}

/// Format a byte count for the model list and cache row.
pub fn mb(bytes: Option<u64>, text: &Labels) -> String {
    match bytes {
        Some(b) if b >= 10_000_000 => text.format("{} MB", &[("", ((b as f64 / 1e6).round() as u64).to_string())]),
        Some(b) if b >= 1_000_000 => text.format("{:.1} MB", &[(":.1", format!("{:.1}", b as f64 / 1e6))]),
        Some(b) => text.format("{} KB", &[("", ((b as f64 / 1e3).round().max(1.0) as u64).to_string())]),
        None => String::new(),
    }
}

fn count(n: u64, one: &'static str, many: &'static str, text: &Labels) -> String {
    let noun = if n == 1 { text.text(one) } else { text.text(many) };
    text.format("{n} {noun}", &[("n", n.to_string()), ("noun", noun.to_owned())])
}

fn hint(ui: &mut Ui, shown: &str) {
    let t = Tokens::get(ui.ctx());
    ui.label(RichText::new(shown).size(11.0).color(t.text_dim));
}

fn heading(ui: &mut Ui, key: &'static str, text: &Labels) {
    let t = Tokens::get(ui.ctx());
    ui.add_space(4.0);
    let r = ui.label(RichText::new(text.text(key)).font(t.semibold(12.5)).color(t.text));
    if measuring(ui) {
        return;
    }
    register_response(format!("heading:{key}"), r.rect, &r);
    if ui.data(|d| d.get_temp::<(&'static str, String)>(Id::unique("settings-goto"))).is_some_and(|(_, section)| section == key) {
        r.scroll_to_me(Some(egui::Align::TOP));
    }
}

fn method_name(id: &str, name: &str, version: &str, text: &Labels) -> String {
    if id == "builtin" {
        return text.text("Built-in").to_owned();
    }
    let name = if name.trim().is_empty() { id } else { name };
    if version.is_empty() {
        name.to_owned()
    } else {
        text.format("{name} ({version})", &[("name", name.to_owned()), ("version", version.to_owned())])
    }
}

fn choice_name(choice: &MethodChoice, text: &Labels) -> String {
    method_name(&choice.id, &choice.name, &choice.version, text)
}

fn current_method_name(method: &Method, text: &Labels) -> String {
    method_name(&method.id, &method.name, &method.version, text)
}

fn licence_line(licence: Option<&Licence>, text: &Labels) -> String {
    let raw_name = licence.map(|l| l.name.as_str()).filter(|s| !s.is_empty()).unwrap_or("Unknown licence");
    let commercial = licence.map(|l| l.commercial.as_str()).unwrap_or("unknown");
    let terms = match commercial {
        "yes" if raw_name.starts_with("GPL") => "commercial use subject to GPL conditions",
        "yes" => "commercial use allowed",
        "no" => "non-commercial use only",
        _ => "terms unclear",
    };
    text.format("{name} · {terms}", &[("name", text.text(raw_name).to_owned()), ("terms", text.text(terms).to_owned())])
}

fn download_failure(error: Option<&str>, text: &Labels) -> String {
    sentence(text.text(error.unwrap_or("The download failed")))
}

/// The per-photo AI Denoise switch.
pub fn detail_toggle(ui: &mut Ui, detail: &Detail, text: &Labels) -> Option<DetailAction> {
    let on = detail.enabled;
    let applicable = detail.applicable;
    let owner = detail.photo;
    egui::Frame::NONE
        .inner_margin(Margin { left: 24, right: 22, top: 6, bottom: 2 })
        .show(ui, |ui| {
            let checkbox = || {
                Checkbox::new(Bind::given(on)).id_salt(("denoise:enabled", owner)).label(text.text("AI Denoise").to_owned()).sizing(Sizing::FillWidth)
            };
            if measuring(ui) {
                let child = ui.new_child(egui::UiBuilder::new().max_rect(ui.available_rect_before_wrap()).sizing_pass().invisible());
                let size = checkbox().measure_in(&child, Proposal::Ideal);
                ui.allocate_space(size);
                return None;
            }
            let shown = ui.add_enabled_ui(applicable, |ui| checkbox().show(ui)).inner;
            register_response("denoise:enabled", shown.response.interact_rect, &shown.response);
            shown
                .events
                .committed()
                .copied()
                .filter(|enabled| applicable && ui.is_enabled() && *enabled != on)
                .map(|enabled| DetailAction::Toggle { photo: owner, enabled })
        })
        .inner
}

pub struct MethodOutput {
    pub available: bool,
    pub action: Option<DetailAction>,
}

/// The chosen method for one photo, including a saved method that is no longer installed.
pub fn detail_method(ui: &mut Ui, detail: &Detail, text: &Labels) -> MethodOutput {
    if !detail.applicable {
        return MethodOutput { available: false, action: None };
    }
    let Some(method) = &detail.method else {
        return MethodOutput { available: true, action: None };
    };
    let current = method.id.as_str();
    let available = method.available;
    let label = text.text("Denoise Method");
    let t = Tokens::get(ui.ctx());
    let action = egui::Frame::NONE
        .inner_margin(Margin { left: 24, right: 22, top: 2, bottom: 4 })
        .show(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(label).color(t.text_label)).wrap());
            let methods: Vec<_> = method.choices.iter().map(|choice| Entry::new(Some(choice.id.clone()), choice_name(choice, text))).collect();
            // A saved version that is unavailable may share a model id with its installed replacement:
            // keep the current entry unselected so the replacement remains a commit-capable choice.
            let selected = available.then(|| current.to_owned());
            let owner = ui.make_persistent_id(("denoise-photo-model", detail.photo));
            let mut select = Select::new(label.to_owned(), Bind::given(selected.clone()), &methods).id(owner);
            if !available {
                let name = current_method_name(method, text);
                select = select.unlisted_label(text.format("{name} (unavailable)", &[("name", name)]));
            }
            let (_, rect) = ui.allocate_space(vec2(ui.available_width().max(1.0), 24.0));
            let (shown, record) = craft::ui::runtime::inspect::record(ui, owner.with("method-options"), |ui| select.show_at(ui, rect));
            let live = !measuring(ui);
            if live {
                register_response("denoise:method", shown.response.rect, &shown.response);
                if let Some(record) = &record {
                    register_method_options(ui.ctx(), owner, &methods, record);
                }
            }
            let chosen = shown
                .events
                .committed()
                .filter(|next| live && ui.is_enabled() && **next != selected)
                .and_then(|next| next.as_ref())
                .map(|model| DetailAction::SelectModel { photo: detail.photo, model: model.clone() });
            if !available {
                let warning = ui.add(
                    egui::Label::new(
                        RichText::new(text.text("The saved method is unavailable. Choose an installed method or reinstall the saved model."))
                            .color(t.text_label),
                    )
                    .wrap(),
                );
                ui.ctx().accesskit_node_builder(warning.id, |node| node.set_live(egui::accesskit::Live::Polite));
            }
            chosen
        })
        .inner;
    MethodOutput { available, action }
}

/// Select does not expose its list rows in `EditResponse`. Read the mounted rows from this pass,
/// keyed by the pinned Select's entry index, so duplicate labels and clipped rows cannot alias.
fn register_method_options(ctx: &egui::Context, owner: Id, methods: &[Entry<Option<String>>], record: &craft::ui::runtime::inspect::Recorded) {
    use craft::ui::runtime::{memory::sub, overlay};
    let popup = sub(owner, ("popup", "list"));
    let list = owner.with("options");
    let Some(list_response) =
        ctx.read_response(list).filter(|response| overlay::entry(ctx, popup).is_some_and(|entry| !entry.exiting) && on_live_layer(response))
    else {
        return;
    };
    let mounted: egui::IdMap<_> = record
        .elements
        .iter()
        .enumerate()
        .filter(|(_, row)| row.component == "ListRow" && row.part.is_none())
        .map(|(index, row)| (row.id, index))
        .collect();
    for (index, method) in methods.iter().enumerate() {
        let mut hash = DefaultHasher::new();
        index.hash(&mut hash);
        let row = sub(list, ("key", hash.finish()));
        if let (Some(Some(method)), Some(&mounted)) = (method.value(), mounted.get(&row))
            && let Some(rect) = record.rect_in(ctx, mounted, list_response.layer_id)
        {
            let mut response = list_response.clone();
            response.id = row;
            response.rect = rect;
            response.interact_rect = rect.intersect(list_response.interact_rect);
            if response.interact_rect.is_positive() {
                register_response(format!("denoise:method:{method}"), rect, &response);
            }
        }
    }
}

/// The bar under the Denoise slider while a photo's picture is made: at most 240 px wide.
pub fn detail_bar(ui: &mut Ui, done: u64, total: u64, text: &Labels) -> Response {
    let fraction = progress::fraction_of(done, total);
    let label = match fraction {
        Some(f) => text.format("Making the denoised picture… {}%", &[("", progress::percent(f).to_string())]),
        None => text.text("Starting…").to_owned(),
    };
    progress::Progress::new(fraction).label(label).width(ui.available_width().min(240.0)).widget("denoise:progress").show(ui)
}

/// The bar in Settings, AI Denoise: 380 px wide however wide the tab is.
pub fn settings_bar(ui: &mut Ui, done: u64, total: u64, label: &str) -> Response {
    progress::Progress::new(progress::fraction_of(done, total)).label(label).width(380.0).widget("denoise:settingsProgress").show(ui)
}

pub struct DetailStatusOutput {
    pub action: Option<DetailAction>,
    pub expedite_pump: bool,
}

/// The line under the Denoise slider while the photo's denoised picture is pending or running.
pub fn detail_status(ui: &mut Ui, detail: &Detail, status: &DetailStatus, text: &Labels) -> DetailStatusOutput {
    let t = Tokens::get(ui.ctx());
    let amount = if detail.enabled { detail.denoise_amount.parameter.value } else { 0.0 };
    let pad = Margin { left: 24, right: 22, top: 0, bottom: 6 };
    let note = |ui: &mut Ui, line: &str, color: egui::Color32| {
        ui.add(egui::Label::new(RichText::new(line).size(11.0).color(color)).wrap());
    };
    let mut out = DetailStatusOutput { action: None, expedite_pump: false };
    match &status.state {
        PhotoState::NotApplicable | PhotoState::Ready => {}
        PhotoState::Idle if amount > 0.0 && status.auto => {
            out.expedite_pump = !measuring(ui);
            egui::Frame::NONE.inner_margin(pad).show(ui, |ui| {
                ui.horizontal(|ui| {
                    progress::spinner(ui, 12.0);
                    note(ui, text.text("Waiting to start…"), t.text_dim);
                });
            });
        }
        PhotoState::Idle if amount > 0.0 => {
            egui::Frame::NONE.inner_margin(pad).show(ui, |ui| {
                note(
                    ui,
                    text.text("Its denoised picture is not made yet, and pictures are not made on their own (Settings, AI Denoise)."),
                    t.text_dim,
                );
                ui.add_space(2.0);
                let r = ui.small_button(text.text("Make it now"));
                register(ui, "denoise:make", r.rect);
                if r.clicked() && !measuring(ui) {
                    out.action = Some(DetailAction::Make { photo: detail.photo });
                }
            });
        }
        PhotoState::Idle => {}
        PhotoState::Queued { ahead } => {
            egui::Frame::NONE.inner_margin(pad).show(ui, |ui| {
                let line = if *ahead == 0 {
                    text.text("Next up for AI Denoise…").to_owned()
                } else {
                    text.format("In line for AI Denoise ({ahead} ahead)…", &[("ahead", ahead.to_string())])
                };
                note(ui, &line, t.text_dim);
            });
        }
        PhotoState::Running { done, total } => {
            egui::Frame::NONE.inner_margin(pad).show(ui, |ui| {
                detail_bar(ui, *done, *total, text);
            });
        }
        PhotoState::Failed { why, unsupported } => {
            egui::Frame::NONE.inner_margin(pad).show(ui, |ui| {
                let color = if *unsupported { t.text_dim } else { t.caution };
                let line = sentence(text.text(why));
                note(ui, &line, color);
                if !*unsupported {
                    let r = ui.small_button(text.text("Try again"));
                    register(ui, "denoise:retry", r.rect);
                    if r.clicked() && !measuring(ui) {
                        out.action = Some(DetailAction::Retry { photo: detail.photo });
                    }
                }
            });
        }
    }
    out
}

/// The raw-only single-photo hot-pixel checkbox under Detail.
pub fn hot_pixels(ui: &mut Ui, detail: &Detail, text: &Labels) -> Option<bool> {
    let current = detail.hot_pixels?;
    egui::Frame::NONE
        .inner_margin(Margin { left: 24, right: 22, top: 4, bottom: 0 })
        .show(ui, |ui| {
            let shown = Checkbox::new(Bind::given(current))
                .id_salt(("settings-check", "detail.nrOutliers", detail.photo))
                .label(text.text("Remove Hot Pixels").to_owned())
                .show(ui);
            if measuring(ui) {
                return None;
            }
            register_response("check:detail.nrOutliers", shown.response.rect, &shown.response);
            shown.events.committed().copied().filter(|on| ui.is_enabled() && *on != current)
        })
        .inner
}

#[derive(Clone, Copy, Default)]
pub struct SettingsOptions<'a> {
    pub can_pick_file: bool,
    pub rejected: Option<&'a str>,
    pub joined_choices: bool,
}

struct ModelButton {
    response: Response,
    activated: bool,
}

impl ModelButton {
    fn clicked(&self) -> bool {
        self.activated
    }

    fn on_hover_text(mut self, text: impl Into<egui::WidgetText>) -> Self {
        self.response = self.response.on_hover_text(text);
        self
    }
}

fn model_button(ui: &mut Ui, text: &Labels, widget: &str, label: &str) -> ModelButton {
    let real = !measuring(ui);
    let shown = Button::new(text.text(label).to_owned()).id_salt(("denoise-model", widget)).show(ui);
    if real {
        register_response(widget.to_owned(), shown.response.rect, &shown.response);
    }
    ModelButton { activated: real && ui.is_enabled() && shown.clicked(), response: shown.response }
}

fn install_button(ui: &mut Ui, text: &Labels, enabled: bool, installing: bool) -> bool {
    let real = !measuring(ui);
    let shown = Button::new(text.text("Install from file…").to_owned()).id_salt("denoise:installFile").enabled(enabled).loading(installing).show(ui);
    if real {
        register_response("denoise:installFile", shown.response.rect, &shown.response);
    }
    real && enabled && ui.is_enabled() && shown.clicked()
}

fn announce_selected(response: &Response, name: &str, selected: bool) {
    let name = name.to_owned();
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, response.enabled(), selected, name.clone()));
}

fn choice_bank<V: PartialEq + Copy>(ui: &mut Ui, id: &str, options: &[(V, &'static str)], value: &mut V, text: &Labels, joined: bool) -> bool {
    let widths = options.iter().map(|(_, label)| crate::text_button::size(ui, text.text(label)) + 10.0).collect::<Vec<_>>();
    let join = joined && widths.iter().sum::<f32>() <= ui.available_width();
    let t = Tokens::get(ui.ctx());
    let palette = palette(ui, &t);
    let spacing = ui.spacing().item_spacing.x;
    ui.spacing_mut().item_spacing.x = if join { 0. } else { 4. };
    let before = *value;
    let real = !measuring(ui);
    for (i, ((v, l), width)) in options.iter().zip(widths).enumerate() {
        let key = format!("{id}-{i}");
        let label = text.text(l);
        let r = if join {
            let (_, r) = ui.allocate_exact_size(vec2(width, 24.), Sense::click());
            if real {
                announce_selected(&r, label, before == *v);
                crate::material::segment(ui, &palette, &r, label, before == *v, crate::material::Join::at(i, options.len()));
                register_response(format!("button:{key}"), r.rect, &r);
            }
            r
        } else {
            crate::text_button::show(ui, &key, label, before == *v).response
        };
        if real && r.clicked() {
            *value = *v;
        }
    }
    ui.spacing_mut().item_spacing.x = spacing;
    *value != before
}

fn device_line(work: &Work, run_on: RunOn, text: &Labels) -> String {
    match (run_on, work.device.kind) {
        (RunOn::Cpu, _) => text.text("The processor does the work.").to_owned(),
        (_, lightcraft_workspace_api::denoise::DeviceKind::Gpu) => {
            let adapter = work.device.adapter.as_deref().unwrap_or(text.text("the graphics card"));
            text.format("Running on {}.", &[("", adapter.to_owned())])
        }
        (_, lightcraft_workspace_api::denoise::DeviceKind::Cpu) => {
            let raw = work.device.reason.as_deref().unwrap_or("the graphics card is not used");
            let reason = text.text(raw).trim_end_matches('.');
            text.format("Running on the processor: {}.", &[("", reason.to_owned())])
        }
        _ => text.text("The graphics card is set up when the next photo is made.").to_owned(),
    }
}

fn speed_section(ui: &mut Ui, settings: &Settings, work: &Work, text: &Labels, joined: bool) -> Option<SettingsAction> {
    heading(ui, "Speed", text);
    let mut run_on = settings.run_on;
    let options = [(RunOn::Auto, "Automatic"), (RunOn::Gpu, "Graphics card"), (RunOn::Cpu, "Processor")];
    let mut action =
        ui.horizontal(|ui| choice_bank(ui, "denoiseRunOn", &options, &mut run_on, text, joined)).inner.then_some(SettingsAction::SetRunOn(run_on));
    hint(
        ui,
        text.text(
            "Automatic uses the graphics card where it is faster than the processor: both are timed on this computer the first time a photo is made.",
        ),
    );
    hint(ui, &device_line(work, run_on, text));
    if run_on != RunOn::Cpu && work.device.retry {
        let real = !measuring(ui);
        let interactive = real && ui.is_enabled();
        let owner = Id::unique(("denoise-work-retry", settings.scope));
        let control = || Button::new(text.text("Try the graphics card again").to_owned()).id(owner).enabled(interactive);
        let clicked = if !real {
            let child = ui.new_child(egui::UiBuilder::new().max_rect(ui.available_rect_before_wrap()).sizing_pass().invisible());
            let size = control().measure_in(&child, Proposal::Width(ui.available_width()));
            ui.allocate_space(size);
            false
        } else {
            let shown = control().show(ui);
            register_response("denoise:retryGpu", shown.response.interact_rect, &shown.response);
            interactive && shown.clicked()
        };
        if clicked && action.is_none() {
            action = Some(SettingsAction::RetryGpu(run_on));
        }
    }
    action
}

fn auto_checkbox(ui: &mut Ui, auto: bool, text: &Labels) -> Option<bool> {
    let shown = Checkbox::new(Bind::given(auto))
        .id_salt(("settings-check", "settings.denoiseAuto"))
        .label(text.text("Make the denoised picture of the photos I am looking at").to_owned())
        .show(ui);
    if measuring(ui) {
        return None;
    }
    register_response("check:settings.denoiseAuto", shown.response.rect, &shown.response);
    shown.events.committed().copied().filter(|on| ui.is_enabled() && *on != auto)
}

fn running_text(running: &lightcraft_workspace_api::denoise::Running, queued: u64, text: &Labels) -> String {
    let waiting = if queued > 0 { text.format(" · {queued} waiting", &[("queued", queued.to_string())]) } else { String::new() };
    text.format(
        "Denoising {name}: {done} of {total} tiles{}",
        &[("name", running.name.clone()), ("done", running.done.to_string()), ("total", running.total.to_string()), ("", waiting)],
    )
}

fn progress_line(ui: &mut Ui, work: &Work, text: &Labels) {
    if let Some(running) = &work.running {
        let line = running_text(running, work.queued, text);
        settings_bar(ui, running.done, running.total, &line);
    } else if work.queued > 0 {
        hint(ui, &count(work.queued, "photo waiting", "photos waiting", text));
    } else {
        hint(ui, &count(work.ready, "photo has its denoised picture.", "photos have their denoised picture.", text));
    }
}

/// Queue-all and Stop controls shared by the Settings page and command-recording tests.
pub fn queue_actions(ui: &mut Ui, running: bool, queued: u64, text: &Labels) -> Option<SettingsAction> {
    let mut action = None;
    ui.horizontal(|ui| {
        let real = !measuring(ui);
        let queue = Button::new(text.text("Denoise all photos with an Amount").to_owned()).id_salt("denoise:queueAll").show(ui);
        if real {
            register_response("denoise:queueAll", queue.response.rect, &queue.response);
            if queue.clicked() {
                action = Some(SettingsAction::QueueAll);
            }
        }
        if running || queued > 0 {
            let stop = Button::new(text.text("Stop").to_owned()).id_salt("denoise:stop").show(ui);
            if real {
                register_response("denoise:stop", stop.response.rect, &stop.response);
                if stop.clicked() && action.is_none() {
                    action = Some(SettingsAction::CancelAll);
                }
            }
        }
    });
    action
}

fn photos_section(ui: &mut Ui, settings: &Settings, work: &Work, text: &Labels) -> Option<SettingsAction> {
    heading(ui, "Photos", text);
    let mut action = auto_checkbox(ui, settings.auto, text).map(SettingsAction::SetAuto);
    hint(ui, text.text("Only photos whose AI Denoise amount is above 0 are made. Exports always make theirs if it is missing."));
    progress_line(ui, work, text);
    if let Some(picked) = queue_actions(ui, work.running.is_some(), work.queued, text)
        && action.is_none()
    {
        action = Some(picked);
    }
    action
}

fn cache_section(ui: &mut Ui, settings: &Settings, work: &Work, text: &Labels) -> Option<SettingsAction> {
    let t = Tokens::get(ui.ctx());
    heading(ui, "Cache", text);
    let files = count(work.cache_files, "cached picture", "cached pictures", text);
    let bytes = mb(Some(work.cache_bytes), text);
    hint(
        ui,
        &text.format(
            "{} · {}. Kept in the library's “denoise” folder; the oldest ones that no photo uses go first when the limit is reached.",
            &[("", files), ("", bytes)],
        ),
    );
    let mut action = None;
    ui.horizontal(|ui| {
        ui.label(RichText::new(text.text("Limit")).color(t.text_label));
        let current = settings.cache_gb;
        let real = !measuring(ui);
        let interactive = real && ui.is_enabled();
        let owner = Id::unique(("denoise-work-cache", settings.scope));
        let entries = CACHE_LIMITS.into_iter().map(|gb| Entry::new(gb, text.format("{size} GB", &[("size", gb.to_string())]))).collect::<Vec<_>>();
        let choice = {
            let control =
                || Select::new(text.text("Cache limit").to_owned(), Bind::given(current), &entries).id(owner.with("limit")).enabled(interactive);
            if !real {
                let child = ui.new_child(egui::UiBuilder::new().max_rect(ui.available_rect_before_wrap()).sizing_pass().invisible());
                let size = control().measure_in(&child, Proposal::Width(ui.available_width()));
                ui.allocate_space(size);
                None
            } else {
                let shown = control().show(ui);
                register_response("denoise:cacheLimit", shown.response.interact_rect, &shown.response);
                shown.events.committed().copied().filter(|picked| interactive && *picked != current)
            }
        };
        if let Some(picked) = choice {
            action = Some(SettingsAction::SetCacheGb(picked));
        }
        let clicked = {
            let control = || Button::new(text.text("Clear cache").to_owned()).id(owner.with("clear")).enabled(interactive);
            if !real {
                let child = ui.new_child(egui::UiBuilder::new().max_rect(ui.available_rect_before_wrap()).sizing_pass().invisible());
                let size = control().measure_in(&child, Proposal::Width(ui.available_width()));
                ui.allocate_space(size);
                false
            } else {
                let shown = control().show(ui);
                register_response("denoise:clear", shown.response.interact_rect, &shown.response);
                interactive && shown.clicked()
            }
        };
        if clicked && action.is_none() {
            action = Some(SettingsAction::ClearCache);
        }
    });
    action
}

fn model_row(ui: &mut Ui, model: &Model, download: Option<&Download>, can_run: bool, text: &Labels) -> Option<SettingsAction> {
    let t = Tokens::get(ui.ctx());
    let id = model.id.as_str();
    let (installed, selected) = (model.installed, model.selected);
    let download_state = if installed { None } else { download.map(|d| &d.state) };
    let host = if can_run { model.download_host.as_deref().unwrap_or("") } else { "" };
    let mut action = None;
    egui::Frame::NONE.inner_margin(Margin::symmetric(0, 3)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(model.name.as_str()).color(t.text));
                    let size = mb(model.size_bytes, text);
                    if !size.is_empty() {
                        ui.label(RichText::new(size).color(t.text_dim));
                    }
                    if selected {
                        ui.label(RichText::new(text.text("default")).color(t.accent));
                    } else if installed {
                        ui.label(RichText::new(text.text("installed")).color(t.text_dim));
                    }
                });
                let commercial = model.licence.commercial.as_str();
                ui.label(
                    RichText::new(licence_line(Some(&model.licence), text))
                        .font(t.font(11.5))
                        .color(if commercial == "yes" { t.text_dim } else { t.caution }),
                );
                match model.self_test {
                    Some(true) => {
                        ui.label(
                            RichText::new(text.text("Tested and works on this computer")).font(t.font(11.5)).color(t.text_dim),
                        );
                    }
                    Some(false) => {
                        ui.label(RichText::new(text.text("Failed its last test")).font(t.font(11.5)).color(t.caution));
                    }
                    None => {}
                }
                match (download_state, download) {
                    (Some(DownloadState::Running { bytes, total }), Some(_)) => {
                        let shown = if *total > 0 && *bytes >= *total {
                            text.text("Checking…").to_owned()
                        } else {
                            text.format(
                                "{} of {} from {host}",
                                &[("", mb(Some(*bytes), text)), ("", mb(Some(*total), text)), ("host", host.to_owned())],
                            )
                        };
                        progress::Progress::new(progress::fraction_of(*bytes, *total))
                            .label(shown)
                            .width(progress::ROW_WIDTH.min(ui.available_width()))
                            .widget(format!("denoise:progress:{id}"))
                            .show(ui);
                    }
                    (Some(DownloadState::Done | DownloadState::Installing), _) => {
                        ui.horizontal(|ui| {
                            progress::spinner(ui, 12.0);
                            ui.label(RichText::new(text.text("Downloaded and checked. Installing…")).font(t.font(11.5)).color(t.text_dim));
                        });
                    }
                    (Some(DownloadState::Failed { error }), Some(_)) => {
                        let why = download_failure(error.as_deref(), text);
                        ui.add(egui::Label::new(RichText::new(why).font(t.font(11.5)).color(t.caution)).wrap());
                    }
                    _ => {}
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if installed {
                    let remove = model_button(ui, text, &format!("denoise:remove:{id}"), "Remove");
                    if remove.clicked() && action.is_none() {
                        action = Some(SettingsAction::RemoveModel(id.to_owned()));
                    }
                    if selected {
                        let off = model_button(ui, text, &format!("denoise:off:{id}"), "Use Built-in");
                        if off.clicked() && action.is_none() {
                            action = Some(SettingsAction::SelectDefault(None));
                        }
                    } else {
                        let use_it = model_button(ui, text, &format!("denoise:use:{id}"), "Set as Default");
                        if use_it.clicked() && action.is_none() {
                            action = Some(SettingsAction::SelectDefault(Some(id.to_owned())));
                        }
                    }
                } else {
                    match download_state {
                        Some(DownloadState::Running { .. }) => {
                            let cancel = model_button(ui, text, &format!("denoise:cancelDownload:{id}"), "Cancel");
                            if cancel.clicked() && action.is_none() {
                                action = Some(SettingsAction::CancelDownload(id.to_owned()));
                            }
                        }
                        Some(DownloadState::Done | DownloadState::Installing) => {}
                        _ => {
                            if let Some(url) = model.source.as_deref() {
                                let open = model_button(ui, text, &format!("denoise:get:{id}"), "Open page").on_hover_text(
                                    text.text("Opens the model's own page in your browser, to read about it or get the file yourself."),
                                );
                                if open.clicked() && action.is_none() {
                                    action = Some(SettingsAction::OpenPage(url.to_owned()));
                                }
                            }
                            if !host.is_empty() {
                                let label = if matches!(download_state, Some(DownloadState::Failed { .. })) { "Try again" } else { "Download" };
                                let tip = text.format(
                                    "Shows the model's terms, then downloads {} from {host}, installs it and sets it as the default. Nothing else is sent.",
                                    &[("", mb(model.size_bytes, text)), ("host", host.to_owned())],
                                );
                                let download = model_button(ui, text, &format!("denoise:download:{id}"), label).on_hover_text(tip);
                                if download.clicked() && action.is_none() {
                                    action = Some(SettingsAction::Download(id.to_owned()));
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

/// Settings ▸ AI Denoise. Returns one scoped request when the user activates a control.
pub fn settings_page(ui: &mut Ui, settings: &Settings, text: &Labels, options: SettingsOptions<'_>) -> Option<SettingsRequest> {
    // A replacement library or model folder starts a new widget identity, cancelling pending presses.
    ui.push_id(settings.scope, |ui| settings_page_body(ui, settings, text, options)).inner
}

fn settings_page_body(ui: &mut Ui, settings: &Settings, text: &Labels, options: SettingsOptions<'_>) -> Option<SettingsRequest> {
    heading(ui, "AI Denoise", text);
    if settings.dir.is_none() {
        hint(ui, text.text("This build has nowhere to keep your own denoise models, so it cannot use one. (The desktop app has.)"));
        return None;
    }
    hint(
        ui,
        text.text(
            "Cleans noise out of raw photos before the picture is built: the AI Denoise Amount slider under Detail sets how much of it you see. \
             Your files are never changed and no extra files are made in your library: the cleaned picture is cached data that is made again when needed.",
        ),
    );
    hint(ui, text.text("The default applies when a photo is first denoised. Photos with a saved method keep it."));
    if settings.default_model.is_none() {
        hint(ui, text.text("Default for new denoising: the built-in denoiser."));
    }
    if !settings.runtime {
        hint(ui, text.text("This build cannot run your own denoise models."));
    }
    heading(ui, "Your own model (optional)", text);
    let installing = settings.downloads.iter().any(|d| d.id == "local-install" && matches!(d.state, DownloadState::Installing));
    let can_install = settings.runtime && options.can_pick_file;
    let mut action = install_button(ui, text, can_install, installing).then_some(SettingsAction::PickModelFile);
    if let Some(why) = options.rejected {
        hint(ui, text.text(why));
    }
    if settings.models.is_empty() {
        hint(
            ui,
            text.text(
                "To use a model of your own instead of the built-in denoiser, install an ONNX file with denoise-model.json beside it. This build offers no model downloads.",
            ),
        );
    }
    if let Some(job) = settings.downloads.iter().find(|d| d.id == "local-install") {
        match &job.state {
            DownloadState::Installing => hint(ui, text.text("Checking and installing the model…")),
            DownloadState::Failed { error } => {
                hint(ui, text.text(error.as_deref().unwrap_or("Model installation failed")));
            }
            _ => {}
        }
    }
    for model in &settings.models {
        let download = settings.downloads.iter().find(|d| d.id == model.id);
        if let Some(next) = model_row(ui, model, download, settings.runtime, text)
            && action.is_none()
        {
            action = Some(next);
        }
    }
    hint(ui, text.text("Works on raw files from cameras with a standard (Bayer) sensor. Other files keep their normal noise reduction."));
    if let Some(work) = &settings.work {
        if let Some(next) = speed_section(ui, settings, work, text, options.joined_choices)
            && action.is_none()
        {
            action = Some(next);
        }
        if let Some(next) = photos_section(ui, settings, work, text)
            && action.is_none()
        {
            action = Some(next);
        }
        if let Some(next) = cache_section(ui, settings, work, text)
            && action.is_none()
        {
            action = Some(next);
        }
    }
    action.map(|action| SettingsRequest { scope: settings.scope, action })
}

pub struct TermsOutput {
    pub open_page: Option<String>,
    pub accepted: Option<bool>,
}

/// Model licence and install/download terms shown before the engine accepts a model.
pub fn model_terms(ui: &mut Ui, terms: &ModelTerms, accepted: bool, text: &Labels) -> TermsOutput {
    let t = Tokens::get(ui.ctx());
    let mut out = TermsOutput { open_page: None, accepted: None };
    if terms.kind == TermsKind::Unsupported {
        ui.label(RichText::new(text.text("This file cannot be used yet")).font(t.semibold(13.5)).color(t.caution));
        let reason = terms.reason.as_deref().unwrap_or("It is not a denoise model Craftone understands");
        ui.add(egui::Label::new(RichText::new(sentence(text.text(reason))).color(t.text_label)).wrap());
        let file = text.format("{file} · {size}", &[("file", terms.file_name.clone()), ("size", mb(terms.size_bytes, text))]);
        ui.label(RichText::new(file).color(t.text_dim));
        return out;
    }
    let model = terms.model.as_ref();
    let display_name = model.map(|m| m.name.as_str()).filter(|name| !name.is_empty()).unwrap_or(terms.file_name.as_str());
    ui.horizontal(|ui| {
        ui.label(RichText::new(display_name).font(t.semibold(14.0)).color(t.text));
        ui.label(RichText::new(mb(terms.size_bytes, text)).color(t.text_dim));
    });
    if terms.already_installed {
        ui.label(RichText::new(text.text("Already installed. Remove it before installing a replacement.")).color(t.text_dim));
    }
    let download = terms.download.is_some();
    if download {
        let host = terms.host.as_deref().unwrap_or(text.text("its own repository"));
        let after_key = if terms.denoise { "sets it as the default for AI Denoise" } else { "makes AI Denoise available" };
        let line = text.format(
            "Downloads from {host}. Once it has arrived and checked out, Craftone installs it, {after}.",
            &[("host", host.to_owned()), ("after", text.text(after_key).to_owned())],
        );
        ui.add(egui::Label::new(RichText::new(line).color(t.text_label)).wrap());
    } else if terms.denoise && !terms.already_installed {
        hint(ui, text.text("Installs this model and sets it as the default for AI Denoise."));
    }
    let commercial = model.map(|m| m.licence.commercial.as_str()).unwrap_or("unknown");
    ui.label(RichText::new(licence_line(model.map(|m| &m.licence), text)).font(t.semibold(12.5)).color(if commercial == "yes" {
        t.text
    } else {
        t.caution
    }));
    let notice = model.map(|m| m.licence.notice.as_str()).unwrap_or("");
    if !notice.is_empty() {
        ui.add(egui::Label::new(RichText::new(notice).color(t.text_label)).wrap());
    }
    let provenance = model.and_then(|m| m.provenance.as_deref()).unwrap_or("");
    if !provenance.is_empty() {
        let line = text.format("Trained on: {provenance}", &[("provenance", provenance.to_owned())]);
        ui.add(egui::Label::new(RichText::new(line).color(t.text_dim)).wrap());
    }
    if terms.kind == TermsKind::Draft {
        ui.add_space(2.0);
        ui.label(RichText::new(text.text("Craftone does not know this model, so it assumed:")).color(t.text_label));
        for assumption in &terms.assumptions {
            let line = text.format("•  {assumption}", &[("assumption", text.text(assumption).to_owned())]);
            ui.add(egui::Label::new(RichText::new(line).font(t.font(12.0)).color(t.text_dim)).wrap());
        }
    }
    if let Some(url) = model.and_then(|m| m.source.as_deref().or(m.licence.url.as_deref())) {
        let r = ui.link(text.text("Open the model's page"));
        register(ui, "denoiseModel:page", r.rect);
        if r.clicked() && !measuring(ui) {
            out.open_page = Some(url.to_owned());
        }
    }
    ui.add_space(4.0);
    let shown = Checkbox::new(Bind::given(accepted))
        .id_salt(("settings-check", "denoiseModel.accept"))
        .label(text.text("I have read these terms and accept them for my own use").to_owned())
        .show(ui);
    if !measuring(ui) {
        register_response("check:denoiseModel.accept", shown.response.rect, &shown.response);
        out.accepted = shown.events.committed().copied().filter(|on| ui.is_enabled() && *on != accepted);
    }
    let closing = if download {
        "Nothing is fetched until you accept. The model is kept on this computer only; Craftone never uploads or shares it."
    } else {
        "The model is kept on this computer only. Craftone never uploads or shares it."
    };
    ui.label(RichText::new(text.text(closing)).font(t.font(11.5)).color(t.text_dim));
    out
}
