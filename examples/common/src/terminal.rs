//! The terminal's app-side job: its shell (the terminal ships no default).
//! Its colours come from `bevscode_terminal`.

use bevy::prelude::*;
use bevy_terminal_emulator::prelude::*;

/// The user's shell: `$SHELL`, else `/bin/sh`; PowerShell on Windows.
pub fn user_shell() -> TerminalConfig {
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
        ..default()
    }
}
