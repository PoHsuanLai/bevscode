//! Side by side: a `CodeEditor` on the left and a `TerminalView` on the
//! right, with a 1-px divider between them.
//!
//! Layout is plain Bevy UI: one camera and a row node holding both panes.
//! (UI nodes ignore `RenderLayers`, and every root node is laid out over
//! the whole window, so per-pane cameras would need `UiTargetCamera`.)
//!
//! Run with: `cargo run --example terminal_editor`

use bevy::prelude::*;
use bevy_code_editor::prelude::*;
use bevy_terminal_emulator::prelude::*;

const DIVIDER_PX: f32 = 1.0;

fn main() {
    App::new()
        .add_plugins(examples_common::default_plugins(
            "bevy_terminal_emulator — editor + terminal",
            [1280u32, 720u32],
        ))
        .add_plugins(examples_common::ExamplePlugins {
            lsp: cfg!(feature = "lsp"),
        })
        // The terminal's read-only selection on its `String` grid.
        .add_plugins(bevy_instanced_text::widgets::InstancedTextWidgetsPlugin::<
            String,
        >::default())
        .add_plugins((TerminalPlugins, bevscode_terminal::BevscodeTerminalPlugin))
        // bevscode's dark theme; the `ThemedTerminal` takes its colours from it.
        .insert_resource(bevy::feathers::theme::UiTheme(bevscode::dark_theme()))
        .add_systems(Startup, layout_panes)
        .add_systems(PostStartup, setup_editor_content)
        .run();
}

fn layout_panes(
    asset_server: Res<AssetServer>,
    mut input_focus: ResMut<bevy::input_focus::InputFocus>,
    mut commands: Commands,
) {
    commands.spawn(Camera2d);
    let (font, faces) = examples_common::fira_mono(&asset_server, 14.0);

    let split = commands
        .spawn((
            Node {
                width: percent(100),
                height: percent(100),
                column_gap: px(DIVIDER_PX),
                ..default()
            },
            // The gap between the panes shows through as the divider.
            BackgroundColor(Color::srgb(0.3, 0.3, 0.3)),
            Name::new("Split"),
        ))
        .id();
    let pane = || Node {
        flex_basis: px(0),
        flex_grow: 1.0,
        height: percent(100),
        ..default()
    };

    let editor = bevy_code_editor::gutter::spawn_code_editor(
        &mut commands,
        (pane(), ChildOf(split)),
        // Themed like the terminal, so the two panes match.
        (
            CodeEditor,
            bevscode::ThemedEditor,
            bevscode::LINE_HEIGHT,
            font.clone(),
            faces.clone(),
            Name::new("Editor"),
        ),
    )
    .editor;
    input_focus.set(editor, bevy::input_focus::FocusCause::Navigated);

    // `bevscode_terminal::terminal(config)` is the scene form; spawned with
    // a bundle here because the font (`TextFont` with a loaded handle, and
    // its faces) isn't a scene value.
    commands.spawn((
        TerminalView,
        bevscode_terminal::ThemedTerminal,
        examples_common::terminal::user_shell(),
        font,
        faces,
        Node {
            padding: UiRect::left(px(12)),
            ..pane()
        },
        ChildOf(split),
        Name::new("Terminal"),
    ));
}

fn setup_editor_content(
    mut commands: Commands,
    editor_query: Query<Entity, With<CodeEditor>>,
    mut edit_queues: Query<&mut CodeEditQueue>,
) {
    let Ok(entity) = editor_query.single() else {
        return;
    };

    let text = r#"use bevy::prelude::*;

fn main() {
    App::new()
        .add_plugins(DefaultPlugins)
        .add_systems(Startup, setup)
        .run();
}

fn setup(mut commands: Commands) {
    commands.spawn(Camera2d);

    commands.spawn((
        Text::new("Hello, Bevy!"),
        TextFont {
            font_size: 64.0,
            ..default()
        },
        TextColor(Color::WHITE),
    ));
}
"#;

    if let Ok(mut queue) = edit_queues.get_mut(entity) {
        queue.push(CodeEdit::SetText(text.to_string()));
    }

    commands
        .entity(entity)
        .insert(bevy_tree_sitter::GrammarName::from("rust"));
}
