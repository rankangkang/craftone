//! Settings › AI Agents: the shared Agents page (`craft::automation::ui::agents`) over the agent
//! settings that `craftone-cli mcp` reads too ([`crate::agents::Agents`]). Unlike the other pages
//! no command reaches these settings, and control input (an agent's `ui.click`, `ui.type`,
//! `ui.key`) can't change them either: an agent in the window must not change its own folders or
//! port. A change applies at once, as on every Settings page.

use super::{LightcraftApp, Tokens};
#[cfg(not(target_arch = "wasm32"))]
use lightcraft_workspace_api::settings::AgentStatus;
use lightcraft_workspace_api::settings::AgentsSettings;
#[cfg(not(target_arch = "wasm32"))]
use lightcraft_workspace_runtime::settings as runtime_settings;
use lightcraft_workspace_ui::settings::agents as view;

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn agents_tab(app: &mut LightcraftApp, ui: &mut egui::Ui, t: &Tokens) {
    let labels = super::labels(ui.ctx());
    let status = app.agents.status();
    let mut state = AgentsSettings {
        supported: true,
        status: AgentStatus {
            mcp_flag: app.agents.mcp_flag(),
            allowed: app.agents.allowed(),
            launch_flags: status.launch_flags,
            port: status.port,
            problem: status.problem.as_ref().map(ToString::to_string),
        },
        settings: runtime_settings::agent_settings_from_engine(app.agents.settings()),
    };
    // A path an agent typed is committed only when its field loses the focus, which may be the
    // person's own click later: once control input reached the page, it saves nothing until
    // Settings closes.
    if app.synthetic_in_flight {
        app.agents.page_by_control = true;
    }
    let actions = view::show(ui, t, &labels, &mut state);
    if actions.is_empty() {
        return;
    }
    for action in &actions {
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
}
