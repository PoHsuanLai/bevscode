//! Basic code editor example
//!
//! Demonstrates the bevy_code_editor plugin with built-in input handling.
//!
//! The plugin automatically handles:
//! - Text input (typing characters)
//! - Backspace/Delete
//! - Arrow keys for navigation
//! - Selection (Shift + arrows)
//! - Copy/Paste (Ctrl+C/V)
//! - Undo/Redo (Ctrl+Z/Y)
//! - And more!
//!
//! You can customize keybindings via the Keybindings resource.

use bevy::prelude::*;
use bevy_code_editor::prelude::*;

#[path = "support/editor_keymap.rs"]
mod editor_keymap;
#[cfg(feature = "lsp")]
#[path = "support/editor_lsp_keymap.rs"]
mod editor_lsp_keymap;
#[path = "support/open_link.rs"]
mod open_link;

fn main() {
    App::new()
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "Bevy Code Editor".to_string(),
                        resolution: (1400, 900).into(),
                        ..default()
                    }),
                    ..default()
                })
                .set(bevy::asset::AssetPlugin {
                    file_path: "assets".into(),
                    ..default()
                }),
        )
        // bevy_code_editor adds no other crate's plugins: these are what it needs.
        .add_plugins(bevy_instanced_text::InstancedTextPlugins)
        .add_plugins(bevy_instanced_text_editor::InstancedTextEditPlugin)
        .add_plugins(bevy_tree_sitter::TreeSitterPlugin)
        .add_plugins(bevy::picking::cursor::CursorIconPlugin)
        .add_observer(editor_keymap::editor_keymap)
        .add_observer(open_link::open_link)
        .add_plugins(CodeEditorPlugins)
        // Draws the gutter's icons and fold chevrons.
        .add_plugins(bevscode::BevscodePlugin)
        .add_plugins(lsp_prerequisites)
        .add_systems(Startup, (setup_camera, spawn_editor))
        .add_systems(PostStartup, setup_editor)
        .run();
}

fn spawn_editor(mut commands: Commands) {
    bevy_code_editor::gutter::spawn_code_editor(
        &mut commands,
        Node {
            width: percent(100),
            height: percent(100),
            ..default()
        },
        CodeEditor,
    );
}

fn setup_camera(mut commands: Commands) {
    commands.spawn((
        Camera2d,
        Camera {
            clear_color: ClearColorConfig::Custom(bevy_code_editor::settings::DEFAULT_BACKGROUND),
            ..default()
        },
    ));
}

fn setup_editor(
    mut commands: Commands,
    editor_query: Query<Entity, With<CodeEditor>>,
    asset_server: Res<AssetServer>,
    mut input_focus: ResMut<bevy::input_focus::InputFocus>,
    mut edit_queues: Query<&mut CodeEditQueue>,
) {
    let Ok(entity) = editor_query.single() else {
        return;
    };

    commands.entity(entity).insert((
        TextFont::from_font_size(14.0).with_font(asset_server.load("fonts/FiraMono-Regular.ttf")),
        MonoFontFaces::default().with_bold(asset_server.load("fonts/FiraMono-Medium.ttf")),
        bevy::text::LineHeight::Px(20.0),
    ));

    input_focus.set(entity, bevy::input_focus::FocusCause::Navigated);

    // Set initial Python code
    let initial_text = r#"#!/usr/bin/env python3
"""
Example Python script demonstrating the Bevy Code Editor.

This editor features:
- GPU-accelerated rendering
- Efficient rope data structure
- Built-in keybindings (customizable!)
- Selection support
- Syntax highlighting (optional)
"""

def fibonacci(n):
    """Calculate the nth Fibonacci number using recursion."""
    if n <= 1:
        return n
    return fibonacci(n - 1) + fibonacci(n - 2)

def main():
    # Calculate and print first 10 Fibonacci numbers
    print("First 10 Fibonacci numbers:")
    for i in range(10):
        result = fibonacci(i)
        print(f"F({i}) = {result}")

    # Dictionary example
    config = {
        "name": "Bevy Code Editor",
        "version": "0.1.0",
        "features": ["fast", "customizable", "gpu-accelerated"]
    }

    # List comprehension
    squares = [x**2 for x in range(10)]
    print(f"Squares: {squares}")

    # Try these:
    # - Type to insert text
    # - Backspace/Delete to remove
    # - Arrow keys to navigate
    # - Shift+Arrow to select
    # - Ctrl+A to select all
    # - Ctrl+C to copy, Ctrl+V to paste
    # - Ctrl+Z to undo, Ctrl+Y to redo

if __name__ == "__main__":
    main()
"#;

    if let Ok(mut queue) = edit_queues.get_mut(entity) {
        queue.push(CodeEdit::SetText(initial_text.to_string()));
    }
}

/// With the examples' `lsp` feature: the language-server adapter and its
/// keys (inert until an editor is attached to a server).
fn lsp_prerequisites(_app: &mut App) {
    #[cfg(feature = "lsp")]
    _app.add_plugins((bevy_lsp::LspPlugin, bevy_code_editor_lsp::EditorLspPlugin))
        .add_observer(editor_lsp_keymap::editor_lsp_keymap);
}
