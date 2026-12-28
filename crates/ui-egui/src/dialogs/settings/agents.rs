//! Settings › AI Agents: the shared Agents page (`craft::automation::ui::agents`) over the agent
//! settings that `craftone-cli mcp` reads too ([`crate::agents::Agents`]). Unlike the other pages
//! no command reaches these settings, and control input (an agent's `ui.click`, `ui.type`,
//! `ui.key`) can't change them either: an agent in the window must not change its own folders or
//! port. A change applies at once, as on every Settings page.

use super::{LightcraftApp, Tokens};
use lightcraft_workspace_api::settings::AgentsSettings;
#[cfg(not(target_arch = "wasm32"))]
use lightcraft_workspace_api::settings::{AgentSettings, AgentStatus, AgentsAction};
#[cfg(not(target_arch = "wasm32"))]
use lightcraft_workspace_runtime::settings as runtime_settings;
use lightcraft_workspace_ui::settings::agents as view;

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn agents_tab(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens) {
    let labels = super::labels(ui.ctx());
    let status = app.agents.status();
    let settings = runtime_settings::agent_settings_from_engine(app.agents.settings());
    let mcp_snippet = mcp_connection_snippet(&settings, status.port, status.launch_flags);
    let mut state = AgentsSettings {
        supported: true,
        status: AgentStatus {
            mcp_flag: app.agents.mcp_flag(),
            allowed: app.agents.allowed(),
            launch_flags: status.launch_flags,
            port: status.port,
            problem: status.problem.as_ref().map(ToString::to_string),
        },
        settings,
        preview_sharing: app.ui.agent_preview_sharing,
        mcp_snippet,
    };
    // A path an agent typed is committed only when its field loses the focus, which may be the
    // person's own click later: once control input reached the page, it saves nothing until
    // Settings closes.
    if app.synthetic_in_flight {
        app.agents.page_by_control = true;
    }
    let (agent_actions, ui_actions) = view::show_actions(ui, t, &labels, &mut state);
    for action in ui_actions {
        if let Err(e) = apply_agents_action(app, action) {
            log::warn!("{e}");
            let ctx = ui.ctx().clone();
            app.toast_error(&ctx, e);
        }
    }
    if agent_actions.is_empty() {
        return;
    }
    for action in &agent_actions {
        if let Err(e) = runtime_settings::apply_agent_action(&mut state, action) {
            log::warn!("{e}");
            let ctx = ui.ctx().clone();
            app.toast_error(&ctx, e);
            return;
        }
    }
    let settings = match runtime_settings::agent_settings_to_engine(&state.settings) {
        Ok(settings) => settings,
        Err(e) => {
            log::warn!("{e}");
            let ctx = ui.ctx().clone();
            app.toast_error(&ctx, e);
            return;
        }
    };
    if let Err(e) = save(app, settings) {
        log::warn!("{e}");
        let ctx = ui.ctx().clone();
        app.toast_error(&ctx, e);
    }
}

/// UI-only AI Agents changes are human-only, just like `agent-settings.json`.
#[cfg(not(target_arch = "wasm32"))]
fn apply_agents_action(app: &mut LightcraftApp, action: AgentsAction) -> Result<(), String> {
    let AgentsAction::SetPreviewSharing(on) = action;
    if let Some(refusal) = runtime_settings::agent_save_refusal(app.synthetic_in_flight, app.agents.page_by_control) {
        return Err(crate::i18n::tr(refusal).to_string());
    }
    app.ui.agent_preview_sharing = on;
    Ok(())
}

/// The exact command for the configured folders and connection mode:
/// `craftone-cli mcp` finds the open window by itself, while a `--control` server needs `--connect`.
#[cfg(not(target_arch = "wasm32"))]
fn mcp_connection_snippet(settings: &AgentSettings, port: Option<u16>, launch_flags: bool) -> String {
    let read = shell_arg(&settings.read_root, "<read folder>");
    let write = shell_arg(&settings.write_root, "<write folder>");
    let mut snippet = format!("craftone-cli mcp --automation-read-root {read} --automation-write-root {write}");
    if launch_flags && let Some(port) = port.filter(|&port| port != 0) {
        snippet.push_str(&format!(" --connect 127.0.0.1:{port}"));
    }
    snippet
}

#[cfg(not(target_arch = "wasm32"))]
fn shell_arg(value: &str, placeholder: &str) -> String {
    let value = value.trim();
    let value = if value.is_empty() { placeholder } else { value };
    if shell_arg_is_safe(value) { value.to_owned() } else { quote_shell_arg(value) }
}

#[cfg(not(target_arch = "wasm32"))]
fn shell_arg_is_safe(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| matches!(b, b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'/' | b'@' | b':' | b'+' | b'-'))
}

#[cfg(all(not(target_arch = "wasm32"), not(windows)))]
fn quote_shell_arg(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(all(not(target_arch = "wasm32"), windows))]
fn quote_shell_arg(value: &str) -> String {
    let mut out = String::from("\"");
    let mut backslashes = 0usize;
    for c in value.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', backslashes.saturating_mul(2).saturating_add(1)));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.extend(std::iter::repeat_n('\\', backslashes));
                out.push(c);
                backslashes = 0;
            }
        }
    }
    out.extend(std::iter::repeat_n('\\', backslashes.saturating_mul(2)));
    out.push('"');
    out
}

/// The page changed `settings`: saved for the app and `craftone-cli mcp`, unless control input
/// reached the page while Settings is open (an agent or a script, not the person).
#[cfg(not(target_arch = "wasm32"))]
fn save(app: &mut LightcraftApp, settings: lightcraft_engine::agent_settings::AgentSettings) -> Result<(), String> {
    if app.synthetic_in_flight {
        app.agents.page_by_control = true;
    }
    if let Some(refusal) = runtime_settings::agent_save_refusal(app.synthetic_in_flight, app.agents.page_by_control) {
        return Err(crate::i18n::tr(refusal).to_string());
    }
    app.agents.set_settings(settings)
}

/// The browser build has no connection for agents.
#[cfg(target_arch = "wasm32")]
pub(super) fn agents_tab(_: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens) {
    let labels = super::labels(ui.ctx());
    let mut state = AgentsSettings::default();
    let _ = view::show(ui, t, &labels, &mut state);
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use craft::automation::agents::{AgentLink, AgentSwitch};

    /// A change control input made on the page is not saved; the person's own change is, for
    /// `craftone-cli mcp` too.
    #[test]
    fn control_input_does_not_change_the_agent_settings() {
        let dir = std::env::temp_dir().join(format!("lightcraft-agents-page-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut app = LightcraftApp::new(lightcraft_engine::Session::new(), crate::Services::default());
        app.agents =
            crate::agents::Agents::new(AgentLink::new(Some(dir.clone()), "Craftone test"), AgentSwitch::fixed(true, false), Some(dir.clone()));
        let mut wider = app.agents.settings().clone();
        wider.read_root = "/everything".into();

        app.synthetic_in_flight = true;
        assert!(save(&mut app, wider.clone()).is_err());
        assert_eq!(app.agents.settings().read_root, "", "not taken");
        assert_eq!(lightcraft_engine::agent_settings::load(&dir).read_root, "", "not saved");

        // typed by control input, committed by the person's click on a later pass: still refused
        app.synthetic_in_flight = false;
        assert!(save(&mut app, wider.clone()).is_err());
        // Settings closed and opened again: the person's own change is saved
        app.ui.dialog = None;
        app.end_agents_page_refusal();
        save(&mut app, wider).unwrap();
        assert_eq!(lightcraft_engine::agent_settings::load(&dir).read_root, "/everything");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn agent_preview_sharing_defaults_on_and_round_trips_off() {
        let legacy: crate::UiState = serde_json::from_value(serde_json::json!({"settings": {"filmNames": false}})).expect("legacy settings");
        assert!(!legacy.settings.film_names);
        assert!(legacy.agent_preview_sharing, "settings from before the choice keep preview sharing on");

        let off = crate::UiState { agent_preview_sharing: false, ..crate::UiState::default() };
        let saved = serde_json::to_value(&off).expect("serialize settings");
        assert_eq!(saved["agentPreviewSharing"], serde_json::json!(false));
        let read: crate::UiState = serde_json::from_value(saved).expect("deserialize settings");
        assert!(!read.agent_preview_sharing);
    }

    #[test]
    fn preview_sharing_only_changes_from_human_input() {
        let mut app = LightcraftApp::new(lightcraft_engine::Session::new(), crate::Services::default());
        assert!(app.ui.agent_preview_sharing);

        app.synthetic_in_flight = true;
        assert!(apply_agents_action(&mut app, AgentsAction::SetPreviewSharing(false)).is_err());
        assert!(app.ui.agent_preview_sharing, "control input cannot turn preview sharing off");

        app.synthetic_in_flight = false;
        app.agents.page_by_control = true;
        assert!(apply_agents_action(&mut app, AgentsAction::SetPreviewSharing(false)).is_err());
        assert!(app.ui.agent_preview_sharing, "a page touched by control stays read-only until Settings closes");

        app.ui.dialog = None;
        app.end_agents_page_refusal();
        apply_agents_action(&mut app, AgentsAction::SetPreviewSharing(false)).expect("a human toggle applies");
        assert!(!app.ui.agent_preview_sharing);
        apply_agents_action(&mut app, AgentsAction::SetPreviewSharing(true)).expect("a human can turn it back on");
        assert!(app.ui.agent_preview_sharing);
    }

    #[cfg(not(windows))]
    fn quoted(path: &str) -> String {
        format!("'{path}'")
    }
    #[cfg(windows)]
    fn quoted(path: &str) -> String {
        format!("\"{path}\"")
    }

    #[test]
    fn mcp_snippet_matches_configured_roots_and_connection_mode() {
        let mut settings = AgentSettings { read_root: "/photos/my shoot".into(), write_root: "/photos/out".into(), ..Default::default() };
        let read = quoted("/photos/my shoot");
        assert_eq!(
            mcp_connection_snippet(&settings, Some(41_234), false),
            format!("craftone-cli mcp --automation-read-root {read} --automation-write-root /photos/out")
        );
        assert_eq!(
            mcp_connection_snippet(&settings, Some(7980), true),
            format!("craftone-cli mcp --automation-read-root {read} --automation-write-root /photos/out --connect 127.0.0.1:7980")
        );
        settings.read_root.clear();
        settings.write_root.clear();
        assert_eq!(
            mcp_connection_snippet(&settings, None, false),
            format!("craftone-cli mcp --automation-read-root {} --automation-write-root {}", quoted("<read folder>"), quoted("<write folder>"))
        );
    }

    #[test]
    fn mcp_snippet_quotes_shell_metacharacters() {
        assert_eq!(shell_arg("/photos/out", "<write folder>"), "/photos/out");
        assert_eq!(shell_arg("/photos/my shoot", "<read folder>"), quoted("/photos/my shoot"));
        assert_eq!(shell_arg("/photos/$bar", "<read folder>"), quoted("/photos/$bar"));
        assert_eq!(shell_arg("/photos/`tick`", "<read folder>"), quoted("/photos/`tick`"));
        assert_eq!(shell_arg("/photos/a;b", "<read folder>"), quoted("/photos/a;b"));
        #[cfg(not(windows))]
        {
            assert_eq!(shell_arg("/photos/it's", "<read folder>"), "'/photos/it'\\''s'");
            assert_eq!(shell_arg("/photos/say \"hi\"", "<read folder>"), "'/photos/say \"hi\"'");
        }
        #[cfg(windows)]
        {
            assert_eq!(shell_arg("/photos/it's", "<read folder>"), "\"/photos/it's\"");
            assert_eq!(shell_arg("/photos/say \"hi\"", "<read folder>"), "\"/photos/say \\\"hi\\\"\"");
        }
        assert_eq!(shell_arg("", "<read folder>"), quoted("<read folder>"));
        assert_eq!(shell_arg("   ", "<write folder>"), quoted("<write folder>"));
    }
}
