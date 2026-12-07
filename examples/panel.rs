//! An editor and a terminal as parts of a host's layout: a sidebar, then a
//! flex column with the editor over a terminal panel, all under one camera.
//! The widgets size themselves from their nodes, so resizing the window
//! re-lays them out. F6 / Shift+F6 move focus between the parts, as in
//! VS Code (Tab is the editor's indent and the shell's completion), with
//! Bevy's `TabNavigation` over a `TabGroup`. From the terminal, the shell
//! also receives the F6 (`ESC [17~`): the terminal takes every key while
//! focused, and has no way yet for an app to reserve one.
//!
//! Run: `cargo run --example panel`

use bevy::input::keyboard::KeyboardInput;
use bevy::input_focus::tab_navigation::{NavAction, TabGroup, TabNavigation};
use bevy::input_focus::{FocusCause, InputFocus};
use bevy::prelude::*;
use bevy_code_editor::prelude::*;
use bevy_terminal_emulator::prelude::*;

fn main() {
    App::new()
        .add_plugins(examples_common::default_plugins(
            "bevscode — panel",
            (1200, 760),
        ))
        .add_plugins(examples_common::ExamplePlugins {
            lsp: cfg!(feature = "lsp"),
        })
        .add_plugins((
            bevy_instanced_text::widgets::InstancedTextWidgetsPlugin::<String>::default(),
            TerminalPlugins,
        ))
        .add_systems(Startup, (examples_common::spawn_camera, layout))
        .add_systems(Update, cycle_focus)
        .run();
}

fn layout(asset_server: Res<AssetServer>, mut focus: ResMut<InputFocus>, mut commands: Commands) {
    let font = examples_common::fira_mono(&asset_server, 14.0);
    let root = commands
        .spawn((
            Node {
                width: percent(100),
                height: percent(100),
                ..default()
            },
            // F6 cycles through this group's focusable parts.
            TabGroup::default(),
        ))
        .id();
    commands.spawn((
        Node {
            width: px(220),
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(px(12)),
            row_gap: px(6),
            ..default()
        },
        BackgroundColor(Color::srgb(0.11, 0.11, 0.13)),
        ChildOf(root),
        children![
            (Text::new("EXPLORER"), TextFont::from_font_size(12.0)),
            (Text::new("main.rs"), TextFont::from_font_size(14.0)),
            (Text::new("lib.rs"), TextFont::from_font_size(14.0)),
        ],
    ));
    let column = commands
        .spawn((
            Node {
                flex_grow: 1.0,
                min_width: px(0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ChildOf(root),
        ))
        .id();
    let row = bevy_code_editor::gutter::spawn_code_editor(
        &mut commands,
        Node {
            flex_grow: 1.0,
            min_height: px(0),
            ..default()
        },
        (CodeEditor, font.clone()),
    );
    commands.entity(row.row).insert(ChildOf(column));
    commands.spawn((
        TerminalView,
        examples_common::terminal::user_shell(),
        font,
        Node {
            height: percent(35),
            flex_shrink: 0.0,
            padding: UiRect::axes(px(12), px(6)),
            border: UiRect::top(px(1)),
            ..default()
        },
        BorderColor::all(Color::srgb(0.25, 0.25, 0.28)),
        ChildOf(column),
    ));
    focus.set(row.editor, FocusCause::Navigated);
}

/// F6 / Shift+F6: the next / previous part.
fn cycle_focus(
    mut keys: MessageReader<KeyboardInput>,
    held: Res<ButtonInput<KeyCode>>,
    navigation: TabNavigation,
    mut focus: ResMut<InputFocus>,
) {
    for key in keys.read() {
        if key.key_code != KeyCode::F6 || !key.state.is_pressed() {
            continue;
        }
        let action = if held.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
            NavAction::Previous
        } else {
            NavAction::Next
        };
        if let Ok(next) = navigation.navigate(&focus, action) {
            focus.set(next, FocusCause::Navigated);
        }
    }
}
