//! SAM 3 model setup: its size and licence, download progress, and hand-install guidance.

use craft::ui::buttons::{Button, Link};
use craft::ui::contract::{Props as _, Show as _};
use egui::{Color32, RichText, Ui};
use lightcraft_workspace_api::dialogs::sam_model::{self as api, DownloadSnapshot, SamAction, SamSnapshot};

use crate::form::measuring;
use crate::progress::{self, Progress};
use crate::registry;
use crate::text::Text;
use crate::theme::Tokens;

fn register(ui: &Ui, id: &str, response: &egui::Response) {
    if !measuring(ui) {
        registry::register_response(id, response.rect, response);
    }
}

/// The SDK owns activation; host services still own opening the browser.
fn sam_link(ui: &mut Ui, id: &str, label: &str, url: &str) -> bool {
    // Do not set Link::url: that would also dispatch an SDK browser action.
    let shown = Link::new(label.to_owned()).id_salt(id).show(ui);
    let clicked = !measuring(ui) && shown.clicked();
    let response = shown.response.on_hover_text(url);
    register(ui, id, &response);
    clicked
}

fn sam_button(ui: &mut Ui, id: &str, label: &str) -> bool {
    let shown = Button::new(label.to_owned()).id_salt(id).show(ui);
    register(ui, id, &shown.response);
    !measuring(ui) && ui.is_enabled() && shown.clicked()
}

/// Render a download snapshot without starting work. Cancellation stays with the caller.
pub fn download(ui: &mut Ui, d: &DownloadSnapshot, text: &impl Text) -> Option<SamAction> {
    let line = format!("{:.2} / {:.2} GB · {}", d.done_gb(), d.total_gb(), d.file);
    let mut progress = Progress::new(progress::fraction_of(d.done, d.total)).label(line);
    if !measuring(ui) {
        progress = progress.widget("progress:samDownload");
    }
    progress.show(ui);
    let cancel = sam_button(ui, "button:samCancel", text.label("Cancel Download"));
    ui.label(
        RichText::new(text.label("You can close this: the download continues, and resumes if interrupted.")).color(Tokens::get(ui.ctx()).text_dim),
    );
    if !measuring(ui) {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    }
    cancel.then_some(SamAction::CancelDownload)
}

/// The SAM 3 dialog: what the model is, its size and licence, and the download's progress.
pub fn body(ui: &mut Ui, snapshot: &SamSnapshot, error: Option<&str>, folder_label: &str, text: &impl Text) -> Option<SamAction> {
    let t = Tokens::get(ui.ctx());
    if snapshot.installed {
        ui.label(RichText::new(text.label("The SAM 3 model is installed: Object and Describe masks are ready.")));
        return None;
    }
    ui.label(RichText::new(
        text.label(
            "Object and Describe masks use SAM 3, Meta's segmentation model. It isn't part of Craftone, and everything else works without it.",
        ),
    ));
    let dir = snapshot.dir_text();
    ui.label(format!("{} {:.1} GB, {} {dir}", text.label("A one-time download of about"), snapshot.model_bytes as f64 / 1e9, text.label("saved in")));
    ui.label(
        RichText::new(format!(
            "{} {} — {}",
            text.label("Licence:"),
            snapshot.license_name,
            text.label("Meta's terms, not Craftone's. Downloading it means accepting them.")
        ))
        .color(t.text_label),
    );
    if sam_link(ui, "link:samLicense", text.label("Read the SAM License"), &snapshot.license_url) {
        return Some(SamAction::OpenLicense);
    }
    if snapshot.download.running {
        ui.add_space(4.0);
        return download(ui, &snapshot.download, text);
    }
    let mut action = None;
    if snapshot.by_hand() {
        ui.label(
            RichText::new(text.label(
                "This build can't download the model yet. To install it by hand, put model.safetensors, vocab.json and merges.txt from Meta's facebook/sam3 in the folder above: Object and Describe work as soon as they are there.",
            ))
            .color(t.text_dim),
        );
        ui.horizontal_wrapped(|ui| {
            if snapshot.dir.is_some() && snapshot.can_open_folder && sam_button(ui, "button:samFolder", folder_label) {
                action = Some(SamAction::OpenFolder);
            }
            if sam_link(ui, "link:samHelp", text.label("How to install the model"), api::SAM_HELP) && action.is_none() {
                action = Some(SamAction::OpenHelp);
            }
        });
    }
    if let Some(e) = error.map(str::to_string).or_else(|| snapshot.download.error.clone()) {
        ui.label(RichText::new(format!("{} {e}", text.label("The download didn't work:"))).color(Color32::from_rgb(230, 90, 80)));
    }
    action
}
