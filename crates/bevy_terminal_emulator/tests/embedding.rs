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
fn a_view_is_in_tab_order_with_an_accessibility_node() {
    let mut app = host_app();
    let (entity, _tx) = spawn_terminal(&mut app);
    assert!(app
        .world()
        .get::<bevy::input_focus::tab_navigation::TabIndex>(entity)
        .is_some());
    app.update();
    assert!(app
        .world()
        .get::<bevy::a11y::AccessibilityNode>(entity)
        .is_some());
}

/// B8 end to end: a view laid out at a 1.5 scale factor sizes its VT in
/// physical pixels with a matching dpi.
#[test]
fn a_view_at_a_fractional_scale_sizes_its_screen() {
    let mut app = host_app();
    let (entity, _tx) = spawn_terminal(&mut app);
    app.world_mut()
        .entity_mut(entity)
        .insert(bevy::ui::ComputedNode {
            size: Vec2::new(1200.0, 900.0),
            inverse_scale_factor: 1.0 / 1.5,
            ..default()
        });
    app.update();
    let size = app.world().get::<TerminalScreen>(entity).unwrap().size;
    assert_eq!(size.dpi, 108);
    assert!(size.cols > 20, "resized to the node: {size:?}");
    assert_eq!(size.pixel_width % size.cols, 0);
}

/// Review of #62: `TerminalResize` multiplied in u16, which overflows with
/// physical cell sizes.
#[test]
fn a_wide_resize_does_not_overflow() {
    let mut app = host_app();
    let (entity, _tx) = spawn_terminal(&mut app);
    {
        let mut screen = app.world_mut().get_mut::<TerminalScreen>(entity).unwrap();
        screen.size.pixel_width = 20 * 16;
        screen.size.pixel_height = 4 * 32;
    }
    app.world_mut().trigger(TerminalResize {
        entity,
        cols: 4096,
        rows: 4,
    });
    app.update();
    let size = app.world().get::<TerminalScreen>(entity).unwrap().size;
    assert_eq!((size.cols, size.pixel_width), (4096, 4096 * 16));
}

/// Press `key` on the focused terminal, the way `InputDispatchPlugin` does,
/// and count the key events it turned into.
fn press(
    app: &mut App,
    entity: Entity,
    key: KeyCode,
    logical: bevy::input::keyboard::Key,
) -> usize {
    use bevy::input::keyboard::KeyboardInput;
    #[derive(Resource, Default)]
    struct Keys(usize);
    app.init_resource::<Keys>();
    app.world_mut().resource_mut::<Keys>().0 = 0;
    let observer = app
        .world_mut()
        .add_observer(|_: On<TerminalKeyInput>, mut keys: ResMut<Keys>| keys.0 += 1)
        .id();
    let input = KeyboardInput {
        key_code: key,
        logical_key: logical,
        state: bevy::input::ButtonState::Pressed,
        text: None,
        repeat: false,
        window: Entity::PLACEHOLDER,
    };
    app.world_mut()
        .trigger(bevy::input_focus::FocusedInput::new(
            entity,
            input,
            Entity::PLACEHOLDER,
        ));
    app.world_mut().flush();
    app.world_mut().despawn(observer);
    app.world().resource::<Keys>().0
}

/// D18: typing reaches a terminal by default; a read-only view (no
/// `TerminalInput`) takes no keys.
#[test]
fn a_view_without_terminal_input_takes_no_keys() {
    use bevy::input::keyboard::Key;
    let mut app = host_app();
    let (entity, _tx) = spawn_terminal(&mut app);
    assert_eq!(
        press(&mut app, entity, KeyCode::KeyA, Key::Character("a".into())),
        1
    );
    app.world_mut().entity_mut(entity).remove::<TerminalInput>();
    assert_eq!(
        press(&mut app, entity, KeyCode::KeyA, Key::Character("a".into())),
        0
    );
}

/// D18: command blocks are opt-in data on the screen, filled from OSC 133.
#[test]
fn command_blocks_are_opt_in_and_filled_from_osc_133() {
    #[derive(Resource, Default)]
    struct Finished(Vec<Option<i32>>);
    let mut app = host_app();
    app.init_resource::<Finished>().add_observer(
        |ev: On<TerminalBlockFinished>, mut finished: ResMut<Finished>| {
            finished.0.push(ev.exit_code)
        },
    );
    let (plain, plain_tx) = spawn_terminal(&mut app);
    let (blocks, blocks_tx) = spawn_terminal(&mut app);
    app.world_mut()
        .entity_mut(blocks)
        .insert(CommandBlocks::default());
    // Opted in before the output, as at spawn.
    app.update();
    let session = b"\x1b]133;A\x07$ \x1b]133;B\x07ls\r\n\x1b]133;C\x07out\r\n\x1b]133;D;0\x07\x1b]133;A\x07$ ";
    plain_tx.send(session.to_vec()).unwrap();
    blocks_tx.send(session.to_vec()).unwrap();
    app.update();
    assert!(app.world().get::<CommandBlocks>(plain).is_none());
    let state = app.world().get::<CommandBlocks>(blocks).unwrap();
    assert_eq!(state.blocks.len(), 2, "a finished block and the new prompt");
    assert_eq!(app.world().resource::<Finished>().0.len(), 1);
}

/// Review of #65: a terminal opted in to command blocks after it had output
/// reported every old finished block at once.
#[test]
fn a_late_opt_in_to_command_blocks_reports_no_old_blocks() {
    #[derive(Resource, Default)]
    struct Finished(usize);
    let mut app = host_app();
    app.init_resource::<Finished>()
        .add_observer(|_: On<TerminalBlockFinished>, mut f: ResMut<Finished>| f.0 += 1);
    let (entity, tx) = spawn_terminal(&mut app);
    let block = |code: u8| {
        format!("\x1b]133;A\x07$ \x1b]133;B\x07x\r\n\x1b]133;C\x07out\r\n\x1b]133;D;{code}\x07")
    };
    tx.send(format!("{}{}\x1b]133;A\x07$ ", block(0), block(1)).into_bytes())
        .unwrap();
    app.update();
    app.world_mut()
        .entity_mut(entity)
        .insert(CommandBlocks::default());
    app.update();
    assert_eq!(
        app.world()
            .get::<CommandBlocks>(entity)
            .unwrap()
            .blocks
            .len(),
        3
    );
    assert_eq!(
        app.world().resource::<Finished>().0,
        0,
        "old blocks not reported"
    );
    // A block finished after opting in is.
    tx.send(b"\x1b]133;B\x07x\r\n\x1b]133;C\x07out\r\n\x1b]133;D;0\x07\x1b]133;A\x07$ ".to_vec())
        .unwrap();
    app.update();
    assert_eq!(app.world().resource::<Finished>().0, 1);
}

/// Review of #65: a read-only view (no `TerminalInput`) couldn't copy its
/// selection with the keyboard either.
#[test]
fn a_read_only_view_still_copies() {
    use bevy::input::keyboard::{Key, KeyboardInput};
    #[derive(Resource, Default)]
    struct Copies(usize);
    let mut app = host_app();
    app.init_resource::<Copies>()
        .add_observer(|_: On<TerminalCopySelection>, mut c: ResMut<Copies>| c.0 += 1);
    let (entity, _tx) = spawn_terminal(&mut app);
    app.world_mut().entity_mut(entity).remove::<TerminalInput>();
    {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::ControlLeft);
        keys.press(KeyCode::ShiftLeft);
    }
    let input = KeyboardInput {
        key_code: KeyCode::KeyC,
        logical_key: Key::Character("C".into()),
        state: bevy::input::ButtonState::Pressed,
        text: None,
        repeat: false,
        window: Entity::PLACEHOLDER,
    };
    app.world_mut()
        .trigger(bevy::input_focus::FocusedInput::new(
            entity,
            input,
            Entity::PLACEHOLDER,
        ));
    app.world_mut().flush();
    assert_eq!(app.world().resource::<Copies>().0, 1);
}

/// Review of #66: the grid's styled lines were cached by the screen's
/// sequence number alone, so a new palette left visible text in the old
/// colours until the screen changed.
#[test]
fn a_new_palette_recolours_visible_text() {
    let mut app = host_app();
    let (entity, tx) = spawn_terminal(&mut app);
    tx.send(b"\x1b[31mred".to_vec()).unwrap();
    app.update();
    let red_of = |app: &App| {
        app.world()
            .get::<bevy_instanced_text::LineStyles>(entity)
            .unwrap()
            .get(0u32)
            .unwrap()
            .iter()
            .find(|span| span.text.starts_with("red"))
            .unwrap()
            .style
            .fg
    };
    assert_eq!(red_of(&app), TerminalPalette::default().ansi[1]);
    let new_red = Color::srgb(0.9, 0.3, 0.3);
    app.world_mut()
        .get_mut::<TerminalPalette>(entity)
        .unwrap()
        .ansi[1] = new_red;
    app.update();
    assert_eq!(red_of(&app), new_red);
}

/// Selected text is drawn as selected: upstream paints a selection only on
/// a view with `SelectionHighlight`, which the terminal lacked, so dragging
/// over output showed nothing.
#[test]
fn a_selection_is_drawn() {
    use bevy_instanced_text::{SelectionState, SelectionUnderlays};

    let mut app = host_app();
    let (entity, tx) = spawn_terminal(&mut app);
    app.world_mut().entity_mut(entity).insert(ComputedNode {
        size: Vec2::new(200.0, 100.0),
        inverse_scale_factor: 1.0,
        ..default()
    });
    tx.send(b"hello\r\nworld".to_vec()).unwrap();
    app.update();
    app.update();
    let painted = |app: &App| {
        app.world()
            .get::<SelectionUnderlays>(entity)
            .map_or(0, |rects| rects.0.len())
    };
    assert_eq!(painted(&app), 0);
    app.world_mut()
        .get_mut::<SelectionState>(entity)
        .unwrap()
        .selections
        .set_selection(4usize, 0usize);
    app.update();
    assert_eq!(painted(&app), 1, "one row is selected");
}

/// Selected output stays selected, to copy, once focus is elsewhere.
#[test]
fn a_selection_outlasts_focus() {
    use bevy::input_focus::{FocusCause, InputFocus};
    use bevy_instanced_text::SelectionState;

    let mut app = host_app();
    let (entity, tx) = spawn_terminal(&mut app);
    tx.send(b"hello".to_vec()).unwrap();
    app.world_mut()
        .resource_mut::<InputFocus>()
        .set(entity, FocusCause::Pressed);
    app.update();
    app.world_mut()
        .get_mut::<SelectionState>(entity)
        .unwrap()
        .selections
        .set_selection(4usize, 0usize);
    app.world_mut().resource_mut::<InputFocus>().clear();
    app.update();
    app.update();
    let selection = app.world().get::<SelectionState>(entity).unwrap();
    assert!(selection.selections.primary().has_selection());
}

/// Every character is at its column, as the caret is, whatever its glyph's
/// own width: after a wide one, an emoji, or an accent in the same cell.
#[test]
fn glyphs_are_on_the_grid() {
    use bevy::ui::ComputedNode;
    use bevy_instanced_text::{DisplayLayout, SourceByte};

    let mut app = host_app();
    let (entity, tx) = spawn_terminal(&mut app);
    app.world_mut()
        .get_mut::<ComputedNode>(entity)
        .unwrap()
        .size = Vec2::new(400.0, 200.0);
    let row = "\u{4f60}\u{597d} a\u{1f600}b e\u{301}c";
    tx.send(row.as_bytes().to_vec()).unwrap();
    app.update();
    app.update();

    let text: &str = app.world().get::<InstancedText<String>>(entity).unwrap();
    let line = text.lines().next().unwrap();
    assert_eq!(line.trim_end(), row, "a cell's accents are kept");
    let layout = app.world().get::<DisplayLayout>(entity).unwrap();
    for (letter, col) in [("a", 5.0), ("b", 8.0), ("e", 10.0), ("c", 11.0)] {
        let byte = SourceByte(line.find(letter).unwrap());
        let x = layout.x_at_byte(0, byte).unwrap();
        let expected = col * layout.char_width;
        assert!((x - expected).abs() < 0.01, "{letter}: {x}, not {expected}");
    }
    let snapshot = app.world().get::<TerminalGridSnapshot>(entity).unwrap();
    assert_eq!(snapshot.cursor_col, 12);
}

/// A right-to-left word is one run: its glyphs don't come in the order of
/// its cells, so cut up it would lose its background, or draw on itself.
#[test]
fn right_to_left_text_is_not_cut_up() {
    use bevy_instanced_text::LineStyles;

    let mut app = host_app();
    let (entity, tx) = spawn_terminal(&mut app);
    tx.send("\u{1b}[41m\u{5d0}\u{5d1}\u{5d2}".as_bytes().to_vec())
        .unwrap();
    app.update();
    let styles = app.world().get::<LineStyles>(entity).unwrap();
    let first = styles
        .get(bevy_instanced_text::BufferLine(0))
        .unwrap()
        .first()
        .unwrap();
    assert_eq!(first.text, "\u{5d0}\u{5d1}\u{5d2}");
}
