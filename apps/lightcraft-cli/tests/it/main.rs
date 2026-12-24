//! The integration tests, one module per file, linked into one test binary.

mod cli;
mod mcp_shutdown;
#[cfg(feature = "snapshot")]
mod workspace_auto;

/// Nextest archives relocate the executable; plain Cargo uses its compile-time path.
fn binary() -> std::ffi::OsString {
    std::env::var_os("NEXTEST_BIN_EXE_craftone_cli").unwrap_or_else(|| env!("CARGO_BIN_EXE_craftone-cli").into())
}

fn mcp_command() -> std::process::Command {
    let root = std::env::temp_dir().join(format!("craftone-cli-test-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let mut command = std::process::Command::new(binary());
    command.arg("mcp").arg("--automation-read-root").arg(&root).arg("--automation-write-root").arg(&root);
    command
}
