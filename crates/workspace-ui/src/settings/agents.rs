//! Settings ▸ AI Agents: MCP connection status and the folders/port agents may use.

use craft::ui::contract::{Bind, Props as _, Show as _};
use craft::ui::text::NumberField;
use egui::{RichText, Ui};
use lightcraft_workspace_api::settings::{AgentAction, AgentsAction, AgentsSettings, WhenAppClosed};

use crate::labels::Labels;
use crate::theme::Tokens;

use super::controls::{self, hint, row};

pub const KEYS: &[&str] = &[
    "AI apps work with the desktop app; the web version has no connection for them.",
    "AI apps reach the open Craftone window once ArtCraft Launcher › Settings › AI agents is available on this computer. Until then they work with Craftone without a window.",
    "AI apps such as Claude can open, edit and save documents in this window while ArtCraft Launcher › Settings › AI agents › Let AI agents use Craft apps is on. Only programs on this computer can connect.",
    "Managed by the launch options (--control).",
    "Agents can connect on 127.0.0.1:{port}.",
    "Off: turn on AI agents in ArtCraft Launcher › Settings › AI agents.",
    "Control Port",
    "0 picks a free port; AI apps find it by themselves",
    "Folder agents can open from",
    "Folder agents can save to",
    "None",
    "When {app} is closed",
    "Open {app}",
    "Work without a window",
    "Ask to open {app}",
    "MCP connection",
    "Allow agents to view photo previews",
    "When off, agents can inspect metadata and organize photos, but cannot receive rendered images or screenshots.",
];

const APP: &str = "Craftone";

pub fn show(ui: &mut Ui, t: &Tokens, labels: &Labels, state: &mut AgentsSettings) -> Vec<AgentAction> {
    show_actions(ui, t, labels, state).0
}

/// The AI Agents page: its `agent-settings.json` actions and its UI-only preview-sharing action.
pub fn show_actions(ui: &mut Ui, t: &Tokens, labels: &Labels, state: &mut AgentsSettings) -> (Vec<AgentAction>, Vec<AgentsAction>) {
    let mut actions = Vec::new();
    let mut ui_actions = Vec::new();
    if !state.supported {
        hint(ui, t, labels.text("AI apps work with the desktop app; the web version has no connection for them."));
        return (actions, ui_actions);
    }
    if !state.status.mcp_flag {
        hint(
            ui,
            t,
            labels.text(
                "AI apps reach the open Craftone window once ArtCraft Launcher › Settings › AI agents is available on this computer. Until then they work with Craftone without a window.",
            ),
        );
        return (actions, ui_actions);
    }
    ui.label(
        RichText::new(labels.text(
            "AI apps such as Claude can open, edit and save documents in this window while ArtCraft Launcher › Settings › AI agents › Let AI agents use Craft apps is on. Only programs on this computer can connect.",
        ))
        .size(11.0)
        .color(t.text_dim),
    );
    if state.status.launch_flags {
        ui.label(RichText::new(labels.text("Managed by the launch options (--control).")).color(t.text_dim));
    } else if let Some(problem) = &state.status.problem {
        ui.label(RichText::new(problem).size(11.5).color(t.reject));
    } else if let Some(port) = state.status.port {
        let line = labels.format("Agents can connect on 127.0.0.1:{port}.", &[("port", port.to_string())]);
        ui.label(RichText::new(line).color(t.text));
    } else {
        ui.label(RichText::new(labels.text("Off: turn on AI agents in ArtCraft Launcher › Settings › AI agents.")).color(t.text_dim));
    }

    if !state.mcp_snippet.is_empty() {
        controls::heading(ui, t, "MCP connection", labels.text("MCP connection"));
        ui.add(egui::Label::new(RichText::new(&state.mcp_snippet).monospace().size(11.5).color(t.text)).wrap().selectable(true));
        if controls::button(ui, "agentsCopyMcpSnippet", labels.text("Copy"), true) {
            ui.ctx().copy_text(state.mcp_snippet.clone());
        }
    }

    row(ui, t, labels.text("Control Port"), |ui| {
        let port = Some(f64::from(state.settings.control_port));
        let shown = NumberField::new(labels.text("Control Port").to_owned(), Bind::given(port))
            .id_salt("agents-control-port")
            .range(0.0..=f64::from(u16::MAX))
            .step(1.0)
            .snap_typed(true)
            .commit_decimals(0)
            .show(ui);
        if controls::live(ui)
            && ui.is_enabled()
            && let Some(next) = shown.edit.events.landed().cloned().flatten()
            && next.is_finite()
        {
            let next = next.round().clamp(0.0, f64::from(u16::MAX)) as u32;
            if next != state.settings.control_port {
                state.settings.control_port = next;
                actions.push(AgentAction::SetControlPort(next));
            }
        }
    });
    hint(ui, t, labels.text("0 picks a free port; AI apps find it by themselves"));

    row(ui, t, labels.text("Folder agents can open from"), |ui| {
        if let Some(path) =
            root_field(ui, labels, "field:agentsReadRoot", labels.text("Folder agents can open from"), labels.text("None"), &state.settings.read_root)
        {
            state.settings.read_root.clone_from(&path);
            actions.push(AgentAction::SetReadRoot(path));
        }
    });
    row(ui, t, labels.text("Folder agents can save to"), |ui| {
        if let Some(path) =
            root_field(ui, labels, "field:agentsWriteRoot", labels.text("Folder agents can save to"), labels.text("None"), &state.settings.write_root)
        {
            state.settings.write_root.clone_from(&path);
            actions.push(AgentAction::SetWriteRoot(path));
        }
    });
    let when_closed = labels.format("When {app} is closed", &[("app", APP.to_owned())]);
    row(ui, t, &when_closed, |ui| {
        let open = labels.format("Open {app}", &[("app", APP.to_owned())]);
        let ask = labels.format("Ask to open {app}", &[("app", APP.to_owned())]);
        let headless = labels.text("Work without a window").to_owned();
        let items = [
            (WhenAppClosed::Launch, open.as_str(), "launch"),
            (WhenAppClosed::Headless, headless.as_str(), "headless"),
            (WhenAppClosed::Error, ask.as_str(), "error"),
        ];
        let title = labels.format("When {app} is closed", &[("app", APP.to_owned())]);
        let before = state.settings.when_app_closed;
        if let Some(next) = crate::value_menu::value_menu(ui, "agentsWhenAppClosed", &title, "", &items, before, None)
            && controls::live(ui)
            && ui.is_enabled()
            && next != before
        {
            state.settings.when_app_closed = next;
            actions.push(AgentAction::SetWhenAppClosed(next));
        }
    });
    ui.add_space(8.0);
    if controls::check(ui, "agentsPreviewSharing", &mut state.preview_sharing, labels.text("Allow agents to view photo previews")) {
        ui_actions.push(AgentsAction::SetPreviewSharing(state.preview_sharing));
    }
    hint(ui, t, labels.text("When off, agents can inspect metadata and organize photos, but cannot receive rendered images or screenshots."));
    (actions, ui_actions)
}

fn root_field(ui: &mut Ui, labels: &Labels, id: &str, label: &str, hint: &str, value: &str) -> Option<String> {
    let draft_key = ui.make_persistent_id(("settings-agent-draft", id));
    let mut draft = ui.data(|data| data.get_temp::<String>(draft_key)).unwrap_or_else(|| value.to_owned());
    let response = crate::text_field::TextField::singleline(id, &mut draft)
        .label(label)
        .hint(hint)
        .width(260.0)
        .show(ui, controls::text_options(ui, labels, false));
    if !controls::live(ui) || !ui.is_enabled() {
        return None;
    }
    if response.ending == Some(crate::text_field::Ending::Escape) {
        ui.data_mut(|data| data.remove::<String>(draft_key));
        return None;
    }
    if response.ending.is_some() {
        ui.data_mut(|data| data.remove::<String>(draft_key));
        return (draft != value).then_some(draft);
    }
    if response.editing {
        ui.data_mut(|data| data.insert_temp(draft_key, draft));
    } else {
        ui.data_mut(|data| data.remove::<String>(draft_key));
    }
    None
}
