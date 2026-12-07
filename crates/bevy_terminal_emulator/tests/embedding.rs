//! Embedding harness (design D2): a host adds `TerminalPlugins` to a
//! headless app, then every prerequisite *after* it, and builds the app the
//! way `App::run` does. The terminal must add none of those plugins itself
//! (a second add panics), must not depend on their order, and must not need
//! a window.

use std::sync::Arc;

use bevy::picking::cursor::EntityCursor;
use bevy::prelude::*;
use bevy::window::SystemCursorIcon;
use bevy_instanced_text::InstancedText;
use bevy_terminal_emulator::backend::{DefaultConfig, TerminalSize};
use bevy_terminal_emulator::prelude::*;
use bevy_terminal_emulator::{TerminalScreen, TerminalSession};
use crossbeam_channel::Sender;

/// `TerminalPlugins` first, then what it needs, then `finish`/`cleanup`.
fn host_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(TerminalPlugins);
    app.add_plugins((
        bevy::input::InputPlugin,
        bevy::asset::AssetPlugin::default(),
        bevy::image::ImagePlugin::default(),
        bevy::text::TextPlugin,
        bevy::input_focus::InputFocusPlugin,
        bevy::input_focus::InputDispatchPlugin,
    ));
    app.add_plugins(bevy_instanced_text::InstancedTextPlugins);
    app.add_plugins(bevy_instanced_text::InstancedTextWidgetsPlugin::<String>::default());
    app.finish();
    app.cleanup();
    app
}

/// A view with a screen and a session of the host's (no PTY, no window):
/// the sender feeds it.
fn spawn_terminal(app: &mut App) -> (Entity, Sender<Vec<u8>>) {
    let size = TerminalSize {
        rows: 4,
        cols: 20,
        ..Default::default()
    };
    let (screen, input) = TerminalScreen::new(
        size,
        Arc::new(DefaultConfig::default()),
        Box::new(std::io::sink()),
    );
    let (tx, output) = crossbeam_channel::unbounded();
    let entity = app
        .world_mut()
        .spawn((TerminalView, screen, TerminalSession { input, output }))
        .id();
    (entity, tx)
}

#[test]
fn output_reaches_the_view_with_no_window() {
    let mut app = host_app();
    let (entity, tx) = spawn_terminal(&mut app);
    tx.send(b"hello\r\nworld".to_vec()).unwrap();
    app.update();
    let text: &str = app.world().get::<InstancedText<String>>(entity).unwrap();
    let mut lines = text.lines();
    assert_eq!(lines.next().map(str::trim_end), Some("hello"));
    assert_eq!(lines.next().map(str::trim_end), Some("world"));
    let snapshot = app.world().get::<TerminalGridSnapshot>(entity).unwrap();
    assert_eq!((snapshot.cols, snapshot.rows), (20, 4));
    assert_eq!((snapshot.cursor_row, snapshot.cursor_col), (1, 5));
}

/// The screen alone, without the view or any plugin: feed bytes, read the
/// grid.
#[test]
fn a_screen_is_testable_headless() {
    let size = TerminalSize {
        rows: 3,
        cols: 10,
        ..Default::default()
    };
    let (screen, _input) = TerminalScreen::new(
        size,
        Arc::new(DefaultConfig::default()),
        Box::new(std::io::sink()),
    );
    let mut vt = screen.vt.lock();
    vt.advance_bytes(b"ab\x1b[1;5Hc");
    let mut lines = Vec::new();
    vt.screen()
        .for_each_phys_line(|_, line| lines.push(line.as_str().trim_end().to_string()));
    assert_eq!(lines[0], "ab  c");
    assert_eq!(vt.cursor_pos().x, 5);
}

/// The pointer over a terminal is an I-beam, resolved by the host's
/// `CursorIconPlugin`; the terminal writes no window.
#[test]
fn a_view_has_a_text_cursor() {
    let mut app = host_app();
    let (entity, _tx) = spawn_terminal(&mut app);
    assert!(matches!(
        app.world().get::<EntityCursor>(entity),
        Some(EntityCursor::System(SystemCursorIcon::Text))
    ));
}

/// Tab order (and with it the accessibility node) comes from upstream's
/// `SelectableText`, not from the terminal.
#[test]
fn a_view_is_in_tab_order() {
    let mut app = host_app();
    let (entity, _tx) = spawn_terminal(&mut app);
    assert!(app
        .world()
        .get::<bevy::input_focus::tab_navigation::TabIndex>(entity)
        .is_some());
}
