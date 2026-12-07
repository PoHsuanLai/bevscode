//! The smallest editor: the plugins `bevy_code_editor` needs, listed, and
//! one editor filling the window. No theme, no keymap beyond the editor's
//! own keys (typing, motion, clipboard, undo), no language server. The
//! other examples add these through `examples_common::ExamplePlugins`.
//!
//! Run: `cargo run --example editor_min`

use bevy::input_focus::{FocusCause, InputFocus};
use bevy::prelude::*;
use bevy_code_editor::prelude::*;
use bevy_code_editor::text_view::InstancedText;
use bevy_instanced_text_editor::RopeBuffer;

fn main() {
    App::new()
        // `headless_from_env` is only for headless screenshots
        // (`BEVSCODE_SCREENSHOT`); an app adds `DefaultPlugins` itself.
        .add_plugins(examples_common::screenshot::headless_from_env(
            DefaultPlugins,
        ))
        // bevy_code_editor adds no other crate's plugins: these are what it
        // needs. Each must be added once, by the app.
        .add_plugins((
            bevy_instanced_text::InstancedTextPlugins,
            bevy_instanced_text_editor::InstancedTextEditPlugin,
            bevy_tree_sitter::TreeSitterPlugin,
            bevy::picking::cursor::CursorIconPlugin,
            CodeEditorPlugins,
        ))
        .add_systems(Startup, setup)
        .run();
}

fn setup(mut commands: Commands, mut focus: ResMut<InputFocus>) {
    commands.spawn(Camera2d);
    let editor = bevy_code_editor::gutter::spawn_code_editor(
        &mut commands,
        Node {
            width: percent(100),
            height: percent(100),
            ..default()
        },
        (
            CodeEditor,
            InstancedText::<RopeBuffer>::new(RopeBuffer::new(
                "fn main() {\n    println!(\"hello\");\n}\n",
            )),
        ),
    )
    .editor;
    focus.set(editor, FocusCause::Navigated);
}
