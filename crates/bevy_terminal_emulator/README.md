# bevy_terminal_emulator

> **Not yet published to crates.io.**
> `bevy_terminal_emulator` depends on `wezterm-term` and `wezterm-surface`, which are only available as git
> dependencies (not published to crates.io). crates.io does not allow git deps, so this crate
> cannot be published until the wezterm project publishes those crates.
> Tracked upstream at [wezterm/wezterm#6663](https://github.com/wezterm/wezterm/issues/6663).
> This restriction will be lifted as soon as `wezterm-term` is available on crates.io.

Embeddable PTY-backed terminal for Bevy. Spawn `TerminalView` into any app and it runs as a normal ECS entity.

**Scope:** `bevy_terminal_emulator` is a widget, not a standalone terminal emulator application. Shell session management, tabs, and window chrome are left to the host application.

## Quick start

```rust
use bevy::prelude::*;
use bevy_instanced_text::{widgets::InstancedTextWidgetsPlugin, InstancedTextPlugins};
use bevy_terminal_emulator::prelude::*;

fn main() {
    App::new()
        .add_plugins((
            DefaultPlugins,
            // What the terminal needs; it adds no other crate's plugins, and
            // names a missing one when the app starts.
            InstancedTextPlugins,
            InstancedTextWidgetsPlugin::<String>::default(),
            // The terminal, and the native PTY backend (`pty` feature).
            TerminalPlugins,
        ))
        .add_systems(Startup, |mut commands: Commands| {
            // The shell is the app's to choose; there is no default.
            commands.spawn((
                TerminalView,
                TerminalConfig { shell: Some("/bin/bash".into()), ..default() },
            ));
        })
        .run();
}
```

## Features

Real PTY, VT100/VT220 + xterm extensions, 256-color + truecolor, drag-select, copy/paste, per-entity theme.

## Reading state

```rust
fn tab_bar(terminals: Query<(&TerminalShellInfo, &TerminalGridSnapshot), With<TerminalView>>) {
    for (info, grid) in &terminals {
        // info.title, info.cwd, grid.cols, grid.rows, grid.cursor_row
    }
}
```

The terminal reads no window: it sizes itself from its node, so it works
in any window, on a render target, or headless. Its pointer is an I-beam
`EntityCursor`; add Bevy's `CursorIconPlugin` (Feathers does) to show it.

A terminal is three parts: `TerminalScreen` (the VT: grid, scrollback,
modes, size), `TerminalSession` (the byte transport: output to feed the
screen, a writer for input) and `TerminalView` (draws the screen). The
`pty` feature supplies the screen and session; for a WebSocket or replay,
insert your own, made with `TerminalScreen::new`.

| Component | What it holds |
|---|---|
| `TerminalGridSnapshot` | Grid dimensions and cursor position. |
| `TerminalShellInfo` | Title and CWD from OSC 0/1/2/7. |
| `CommandBlocks` | OSC 133 command blocks with exit codes (opt-in: insert it). |
| `TerminalScrollFollow` | Whether the view is pinned to the bottom. |
| `TerminalPalette` | 16 ANSI colors — mutate to retheme at runtime. |
| `TerminalInput` | The view takes keyboard input (required; remove for a read-only view). |

## Events

Each event names the terminal it is about (`entity`). Outbound ones are
triggered on the terminal; observe them globally or on the entity:

```rust,ignore
app.add_observer(|ev: On<TerminalTitleChanged>| info!("{:?}: {}", ev.entity, ev.title));
```

Inbound ones are commands to one terminal:

```rust,ignore
commands.trigger(TerminalRunCommand { entity, command: "ls".into() });
```

A PTY or shell that fails to start triggers `TerminalSpawnFailed` and leaves
`TerminalSessionFailed { error }` on the entity; remove it to try again.

- **Outbound:** `TerminalReady`, `TerminalSpawnFailed`, `TerminalExited` (with the exit code), `TerminalTitleChanged`, `TerminalBell`, `TerminalCwdChanged`, `TerminalBlockFinished`, `TerminalBlockSelected`, `TerminalScrollFollowChanged`.
- **Inbound:** `TerminalWriteBytes`, `TerminalRunCommand`, `TerminalResize`, `TerminalScrollTo`, `TerminalScrollToTop`, `TerminalScrollToBottom`, `TerminalClear`, `TerminalCopySelection`, `TerminalPaste`, `TerminalKeyInput`, `TerminalSendSignal`, `TerminalFocus`.

## License

MIT OR Apache-2.0
