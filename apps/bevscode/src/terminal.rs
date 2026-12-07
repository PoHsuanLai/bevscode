//! The terminal's program, which the terminal leaves to the app (it ships
//! no default shell).

use std::path::Path;

use bevy_terminal_emulator::prelude::TerminalConfig;

/// The user's shell (`$SHELL`, else `/bin/sh`; PowerShell on Windows),
/// started in `cwd`.
pub fn user_shell(cwd: &Path) -> TerminalConfig {
    let shell = if cfg!(windows) {
        "powershell.exe".to_string()
    } else {
        std::env::var("SHELL")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "/bin/sh".into())
    };
    TerminalConfig {
        shell: Some(shell),
        cwd: Some(cwd.to_string_lossy().into_owned()),
        ..Default::default()
    }
}
