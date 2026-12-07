#![allow(clippy::too_many_arguments)]

//! Single-pane terminal demo. Spawns a `TerminalView`, fills the
//! window. Type into it; resize it; drag-select; Cmd+C / Cmd+V (or
//! Ctrl+Shift+C / Ctrl+Shift+V on Linux/Windows).
//!
//! Run with: `cargo run -p examples --example terminal`

use bevy::prelude::*;
use bevy_terminal_emulator::prelude::*;

fn main() {
    let mut app = App::new();
    app.add_plugins(examples_common::default_plugins(
        "bevy_terminal_emulator — basic",
        (960, 600),
    ))
    // Feathers' Fira Mono (`examples_common::fira_mono`).
    .add_plugins(bevy::feathers::FeathersPlugins)
    // The terminal adds no other crate's plugins: these are what it needs.
    .add_plugins(bevy_instanced_text::InstancedTextPlugins)
    .add_plugins(bevy_instanced_text::widgets::InstancedTextWidgetsPlugin::<
        String,
    >::default())
    .add_plugins(TerminalPlugins)
    .add_systems(Startup, (setup_camera, spawn_terminal))
    .add_observer(focus_when_ready)
    .add_observer(|ev: On<TerminalTitleChanged>| info!("title({:?}): {:?}", ev.entity, ev.title))
    .add_observer(|ev: On<TerminalBell>| info!("bell({:?})", ev.entity))
    .add_observer(|ev: On<TerminalExited>| info!("exit: {:?}", ev.event()))
    .add_observer(|ev: On<TerminalCwdChanged>| info!("cwd({:?}): {}", ev.entity, ev.cwd))
    .add_observer(|ev: On<TerminalBlockFinished>| {
        info!(
            "block_finished({:?}): id={} exit={:?}",
            ev.entity, ev.block_id, ev.exit_code
        )
    })
    .add_observer(|ev: On<TerminalBlockSelected>| {
        info!("block_selected({:?}): id={}", ev.entity, ev.block_id)
    });

    #[cfg(feature = "profile")]
    app.add_plugins(examples_common::PerfOverlayPlugin);

    app.run();
}

fn setup_camera(mut commands: Commands) {
    commands.spawn(Camera2d);
}

fn spawn_terminal(mut commands: Commands, asset_server: Res<AssetServer>, windows: Query<&Window>) {
    let Ok(window) = windows.single() else { return };
    let w = window.width();
    let h = window.height();

    commands.spawn((
        TerminalView,
        examples_common::terminal::user_shell(),
        // Opt in to OSC 133 command blocks (logged below).
        CommandBlocks::default(),
        examples_common::fira_mono(&asset_server, 14.0),
        // Val::Px so Bevy UI layout can resolve size without a UI camera.
        Node {
            width: Val::Px(w),
            height: Val::Px(h),
            padding: UiRect::left(Val::Px(12.0)),
            ..default()
        },
    ));

    info!("Spawned TerminalView");
}

/// Focus the terminal once its shell is up.
fn focus_when_ready(ev: On<TerminalReady>, mut input_focus: ResMut<bevy::input_focus::InputFocus>) {
    info!("ready({:?}): {}x{}", ev.entity, ev.cols, ev.rows);
    input_focus.set(ev.entity, bevy::input_focus::FocusCause::Pressed);
}
