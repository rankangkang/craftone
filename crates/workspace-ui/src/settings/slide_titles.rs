//! Settings › Slideshow › Titles: intro and ending screens, and which screen the preview shows.

use craft::ui::contract::{Bind, Props as _, Show as _};
use egui::{RichText, Sense, Ui, vec2};
use lightcraft_workspace_api::settings::{
    PLATE_SIZE_MAX, SIZE_MIN, SLIDE_MAX, SLIDE_MIN, SlideTitle, TitleAction, TitleContent, TitleScreen, TitleSettings,
};

use crate::labels::Labels;
use crate::registry;
use crate::text_field;
use crate::theme::Tokens;

use super::PageChrome;
use super::controls::{self, check, choices, heading, hint, row};

pub const KEYS: &[&str] = &[
    "Titles",
    "Intro screen",
    "Ending screen",
    "Colour",
    "Shows",
    "Identity plate",
    "Text",
    "Colour only",
    "Scale",
    "Override colour",
    "Text colour",
    "Own duration (off: the slide duration)",
    "Duration",
    "Title text",
    "Photo",
    "Intro",
    "Ending",
    "The intro plays once before the first photo; the ending after the last photo when Repeat is off. The identity plate is the one set under Overlays. Titles fade like slides and random order never moves them.",
];

fn preview_key() -> egui::Id {
    egui::Id::unique("settingsSlideshowPreviewShows")
}

/// What the Settings preview shows: a title screen, or (`None`) the active photo's slide.
pub fn preview_shows(ctx: &egui::Context) -> Option<SlideTitle> {
    ctx.data(|data| data.get_temp::<Option<SlideTitle>>(preview_key())).flatten()
}

pub fn set_preview_shows(ctx: &egui::Context, title: Option<SlideTitle>) {
    ctx.data_mut(|data| data.insert_temp(preview_key(), title));
}

/// The Photo / Intro / Ending buttons over the preview
/// (`button:settingsSlideshowPreviewShows-{0,1,2}`).
pub fn preview_choice(ui: &mut Ui) {
    preview_choice_in(ui, &Labels::default(), PageChrome { workspace: false });
}

/// [`preview_choice`] with the host's translations and workspace styling.
pub fn preview_choice_in(ui: &mut Ui, labels: &Labels, chrome: PageChrome) {
    let mut value = preview_shows(ui.ctx());
    let options = [(None, labels.text("Photo")), (Some(SlideTitle::Intro), labels.text("Intro")), (Some(SlideTitle::Ending), labels.text("Ending"))];
    ui.horizontal(|ui| {
        if choices(ui, "settingsSlideshowPreviewShows", &options, &mut value, chrome.workspace) {
            set_preview_shows(ui.ctx(), value);
        }
    });
}

fn changed(ui: &Ui, title: SlideTitle) {
    set_preview_shows(ui.ctx(), Some(title));
}

#[derive(Clone)]
struct TitleDraft {
    text: String,
    model: String,
    pass: u64,
}

fn title_input(ui: &Ui) -> bool {
    ui.is_enabled() && controls::live(ui)
}

fn text(ui: &mut Ui, labels: &Labels, title: SlideTitle, id: &str, value: &str, actions: &mut Vec<TitleAction>) {
    let mem = egui::Id::unique(("slideshow-title-field", id.to_owned()));
    let pass = ui.ctx().cumulative_pass_nr();
    let remembered = ui
        .data(|data| data.get_temp::<TitleDraft>(mem))
        .filter(|draft| draft.model == value && (draft.pass == pass || draft.pass.checked_add(1) == Some(pass)));
    let mut draft = remembered.map_or_else(|| value.to_owned(), |draft| draft.text);
    let widget = format!("field:{id}");
    let width = ui.available_width().clamp(80.0, 260.0);
    let real = controls::live(ui);
    let committed = {
        let (rect, _) = ui.allocate_exact_size(vec2(width, 24.0), Sense::hover());
        let out = craft::ui::text::TextField::new(labels.text("Title text").to_owned(), Bind::bound(&mut draft))
            .id(text_field::id(&widget))
            .placeholder(labels.text("Title text").to_owned())
            .limit(None)
            .submits()
            .show_at(ui, rect);
        if real {
            registry::register_response(&widget, out.response.rect, &out.response);
            if out.escaped {
                registry::take_escape(ui.ctx());
            }
            if out.events.ended().is_some() || !ui.is_enabled() {
                ui.data_mut(|data| data.remove::<TitleDraft>(mem));
            } else {
                ui.data_mut(|data| data.insert_temp(mem, TitleDraft { text: draft.clone(), model: value.to_owned(), pass }));
            }
        }
        out.events.committed().cloned()
    };
    if title_input(ui)
        && let Some(next) = committed.filter(|next| next != value)
    {
        actions.push(TitleAction::SetText(title, next));
        changed(ui, title);
    }
}

struct ColourSpec<'a> {
    title: SlideTitle,
    id: &'a str,
    label: &'a str,
    value: [u8; 3],
    text_colour: bool,
}

fn colour(ui: &mut Ui, labels: &Labels, spec: ColourSpec<'_>, actions: &mut Vec<TitleAction>) {
    let ColourSpec { title, id, label, value, text_colour } = spec;
    let channels = ["Red", "Green", "Blue"].map(|key| labels.text(key));
    if let Some(picked) = controls::colour(ui, controls::owner(id), id, labels.text(label), channels, labels.text("Hex"), value) {
        actions.push(if text_colour { TitleAction::SetTextColor(title, picked) } else { TitleAction::SetColor(title, picked) });
        changed(ui, title);
    }
}

struct SliderSpec<'a> {
    title: SlideTitle,
    id: &'a str,
    label: &'a str,
    value: f64,
    range: std::ops::RangeInclusive<f64>,
    k: f64,
    suffix: &'a str,
    duration: bool,
}

fn slider(ui: &mut Ui, labels: &Labels, spec: SliderSpec<'_>, actions: &mut Vec<TitleAction>) {
    let SliderSpec { title, id, label, value, range, k, suffix, duration } = spec;
    let shape = controls::Shape { label: labels.text(label), lo: range.start() * k, hi: range.end() * k, unit: suffix.trim(), step: 0.1, log: false };
    for step in controls::slider(ui, controls::owner(id), id, &shape, value * k) {
        match step {
            controls::Step::Begin(_) | controls::Step::End => {}
            controls::Step::Preview(v) => {
                let value = v / k;
                actions.push(if duration {
                    TitleAction::SetDuration { title, value, preview: true }
                } else {
                    TitleAction::SetScale { title, value, preview: true }
                });
                changed(ui, title);
            }
            controls::Step::Save(v) => {
                let value = v / k;
                actions.push(if duration {
                    TitleAction::SetDuration { title, value, preview: false }
                } else {
                    TitleAction::SetScale { title, value, preview: false }
                });
            }
        }
    }
}

/// The fixed identifiers of one title screen's controls.
pub struct ScreenRef<'a> {
    pub title: SlideTitle,
    pub name: &'a str,
    pub content_id: &'a str,
}

/// One screen's enable checkbox. Returns whether its controls should be drawn and any actions.
pub fn screen_enable(ui: &mut Ui, labels: &Labels, title: SlideTitle, screen: &mut TitleScreen, name: &str, label: &str) -> (bool, Vec<TitleAction>) {
    let mut actions = Vec::new();
    let real = controls::live(ui);
    let mut on = screen.enabled;
    if check(ui, &format!("settings.{name}"), &mut on, labels.text(label)) && real && ui.is_enabled() {
        screen.enabled = on;
        actions.push(TitleAction::SetEnabled(title, on));
        changed(ui, title);
    } else {
        on = screen.enabled;
    }
    if !on && real && ui.is_enabled() {
        ui.data_mut(|data| data.remove::<TitleDraft>(egui::Id::unique(("slideshow-title-field", format!("{name}Text")))));
    }
    (on, actions)
}

/// The screen content picker and its optional text editor.
pub fn screen_content(
    ui: &mut Ui,
    t: &Tokens,
    labels: &Labels,
    chrome: PageChrome,
    screen: &mut TitleScreen,
    spec: &ScreenRef<'_>,
) -> Vec<TitleAction> {
    let ScreenRef { title, name, content_id } = *spec;
    let mut actions = Vec::new();
    row(ui, t, labels.text("Shows"), |ui| {
        let mut content = screen.content;
        let options = [
            (TitleContent::IdentityPlate, labels.text("Identity plate")),
            (TitleContent::Text, labels.text("Text")),
            (TitleContent::None, labels.text("Colour only")),
        ];
        if choices(ui, content_id, &options, &mut content, chrome.workspace) && title_input(ui) {
            screen.content = content;
            actions.push(TitleAction::SetContent(title, content));
            changed(ui, title);
        }
    });
    if screen.content == TitleContent::Text {
        let field_id = format!("{name}Text");
        row(ui, t, labels.text("Text"), |ui| {
            text(ui, labels, title, &field_id, &screen.text, &mut actions);
        });
    } else if title_input(ui) {
        ui.data_mut(|data| data.remove::<TitleDraft>(egui::Id::unique(("slideshow-title-field", format!("{name}Text")))));
    }
    actions
}

fn screen(
    ui: &mut Ui,
    t: &Tokens,
    labels: &Labels,
    chrome: PageChrome,
    title: SlideTitle,
    screen: &mut TitleScreen,
    slide_duration: f64,
) -> Vec<TitleAction> {
    let (name, content_id, label) = match title {
        SlideTitle::Intro => ("slideshowIntro", "settingsSlideshowIntroContent", "Intro screen"),
        SlideTitle::Ending => ("slideshowEnding", "settingsSlideshowEndingContent", "Ending screen"),
    };
    let (on, mut actions) = screen_enable(ui, labels, title, screen, name, label);
    if !on {
        return actions;
    }
    row(ui, t, labels.text("Colour"), |ui| {
        colour(ui, labels, ColourSpec { title, id: &format!("{name}Color"), label: "Colour", value: screen.color, text_colour: false }, &mut actions);
    });
    actions.extend(screen_content(ui, t, labels, chrome, screen, &ScreenRef { title, name, content_id }));
    if screen.content == TitleContent::None {
        return actions;
    }
    row(ui, t, labels.text("Scale"), |ui| {
        slider(
            ui,
            labels,
            SliderSpec {
                title,
                id: &format!("{name}Scale"),
                label: "Scale",
                value: screen.scale,
                range: SIZE_MIN..=PLATE_SIZE_MAX,
                k: 100.0,
                suffix: "%",
                duration: false,
            },
            &mut actions,
        );
    });
    ui.horizontal(|ui| {
        let mut over = screen.override_color;
        if check(ui, &format!("settings.{name}Override"), &mut over, labels.text("Override colour")) && title_input(ui) {
            screen.override_color = over;
            actions.push(TitleAction::SetOverrideColor(title, over));
            changed(ui, title);
        }
        if over {
            colour(
                ui,
                labels,
                ColourSpec { title, id: &format!("{name}TextColor"), label: "Text colour", value: screen.text_color, text_colour: true },
                &mut actions,
            );
        }
    });
    let mut own = screen.duration.is_some();
    if check(ui, &format!("settings.{name}OwnDuration"), &mut own, labels.text("Own duration (off: the slide duration)")) && title_input(ui) {
        screen.duration = own.then_some(slide_duration);
        actions.push(TitleAction::SetOwnDuration { title, own, slide_duration });
        changed(ui, title);
    }
    if let Some(duration) = screen.duration {
        row(ui, t, labels.text("Duration"), |ui| {
            slider(
                ui,
                labels,
                SliderSpec {
                    title,
                    id: &format!("{name}Duration"),
                    label: "Duration",
                    value: duration,
                    range: SLIDE_MIN..=SLIDE_MAX,
                    k: 1.0,
                    suffix: "s",
                    duration: true,
                },
                &mut actions,
            );
        });
    }
    actions
}

/// Draw the Titles section and return its typed actions.
pub fn sections(
    ui: &mut Ui,
    t: &Tokens,
    labels: &Labels,
    chrome: PageChrome,
    state: &mut TitleSettings,
    slide_duration: f64,
    warnings: &[String],
) -> Vec<TitleAction> {
    let mut actions = Vec::new();
    heading(ui, t, "Titles", labels.text("Titles"));
    actions.extend(screen(ui, t, labels, chrome, SlideTitle::Intro, &mut state.intro, slide_duration));
    actions.extend(screen(ui, t, labels, chrome, SlideTitle::Ending, &mut state.ending, slide_duration));
    hint(
        ui,
        t,
        labels.text(
            "The intro plays once before the first photo; the ending after the last photo when Repeat is off. The identity plate is the one set under Overlays. Titles fade like slides and random order never moves them.",
        ),
    );
    for warning in warnings {
        ui.label(RichText::new(warning).size(11.0).color(t.caution));
    }
    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_cover_the_title_section() {
        for key in ["Titles", "Intro screen", "Ending screen", "Shows"] {
            assert!(KEYS.contains(&key), "{key}");
        }
    }
}
