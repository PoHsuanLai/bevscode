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

fn main() {
    App::new()
        .add_plugins(examples_common::default_plugins(
            "Bevy Code Editor",
            (1400, 900),
        ))
        .add_plugins(examples_common::ExamplePlugins {
            lsp: cfg!(feature = "lsp"),
        })
        .add_systems(
            Startup,
            (examples_common::spawn_camera, examples_common::spawn_editor),
        )
        .add_systems(PostStartup, setup_editor)
        .run();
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
        examples_common::fira_mono(&asset_server, 14.0),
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
