//! Test-only compatibility bridge for unchanged upstream UI tests.
//!
//! Built only with the explicit `test-compat` feature, which dev-only self-dependencies enable
//! for test targets. Production builds hold `WorkspaceRuntime` directly and never see this
//! wrapper.
use std::ops::{Deref, DerefMut};

use lightcraft_engine::Session;
use lightcraft_workspace_runtime::WorkspaceRuntime;

/// Compatibility wrapper allowing unchanged upstream tests to keep using `LightcraftApp::session`.
///
/// `Deref`/`DerefMut` expose [`Session`] and [`Self::execute`] keeps the runtime's string-facing
/// error only for that test compatibility. Production code must call
/// [`crate::LightcraftApp::runtime`] / [`crate::LightcraftApp::runtime_mut`] and must not access
/// `LightcraftApp::session` directly.
pub struct CompatSession(WorkspaceRuntime);

impl CompatSession {
    pub fn runtime(&self) -> &WorkspaceRuntime {
        &self.0
    }

    pub fn runtime_mut(&mut self) -> &mut WorkspaceRuntime {
        &mut self.0
    }

    /// Run a command with the runtime's string-facing error, matching `WorkspaceRuntime::execute`.
    pub fn execute(&mut self, command: &str, params: &serde_json::Value) -> Result<serde_json::Value, String> {
        self.0.execute(command, params)
    }
}

impl From<WorkspaceRuntime> for CompatSession {
    fn from(runtime: WorkspaceRuntime) -> Self {
        Self(runtime)
    }
}

impl Deref for CompatSession {
    type Target = Session;

    fn deref(&self) -> &Self::Target {
        self.0.session()
    }
}

impl DerefMut for CompatSession {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.0.session_mut()
    }
}
