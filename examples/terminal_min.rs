//! The smallest terminal: the plugins `bevy_terminal_emulator` needs,
//! listed, and one terminal filling the window. The terminal ships no
//! default shell (design D9), so the app names one.
//!
//! Run: `cargo run --example terminal_min`

use bevy::input_focus::{FocusCause, InputFocus};
use bevy::prelude::*;
use bevy_terminal_emulator::prelude::*;

fn main() {
    App::new()
        // `headless_from_env` is only for headless screenshots
        // (`BEVSCODE_SCREENSHOT`); an app adds `DefaultPlugins` itself.
        .add_plugins(examples_common::screenshot::headless_from_env(
            DefaultPlugins,
        ))
        // The terminal adds no other crate's plugins: these are what it needs.
        .add_plugins((
            bevy_instanced_text::InstancedTextPlugins,
            bevy_instanced_text::widgets::InstancedTextWidgetsPlugin::<String>::default(),
            TerminalPlugins,
        ))
        .add_systems(Startup, setup)
        .run();
}

fn setup(mut commands: Commands, mut focus: ResMut<InputFocus>) {
    commands.spawn(Camera2d);
    let shell = if cfg!(windows) {
        "powershell.exe".to_string()
    } else {
        std::env::var("SHELL")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "/bin/sh".into())
    };
    let terminal = commands
        .spawn((
            TerminalView,
            TerminalConfig {
                shell: Some(shell),
                ..default()
            },
            Node {
                width: percent(100),
                height: percent(100),
                padding: UiRect::all(px(8)),
                ..default()
            },
        ))
        .id();
    focus.set(terminal, FocusCause::Navigated);
}
