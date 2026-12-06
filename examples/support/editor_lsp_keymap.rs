//! The examples' LSP keys: Ctrl+Space (Cmd+Space on macOS) completion, F2
//! rename. Needs `bevscode`'s `lsp` feature. Shared through `#[path]`.

use bevscode::input::commands::{RenameSymbol, RequestCompletion};
use bevscode::prelude::CodeEditor;
use bevy::input::keyboard::KeyboardInput;
use bevy::input_focus::FocusedInput;
use bevy::prelude::*;

pub fn editor_lsp_keymap(
    input: On<FocusedInput<KeyboardInput>>,
    keys: Res<ButtonInput<KeyCode>>,
    editors: Query<(), With<CodeEditor>>,
    mut commands: Commands,
) {
    let entity = input.event().focused_entity;
    let key = &input.event().input;
    if !key.state.is_pressed() || !editors.contains(entity) {
        return;
    }
    let command = if cfg!(target_os = "macos") {
        [KeyCode::SuperLeft, KeyCode::SuperRight]
    } else {
        [KeyCode::ControlLeft, KeyCode::ControlRight]
    };
    match key.key_code {
        KeyCode::Space if keys.any_pressed(command) => {
            commands.trigger(RequestCompletion { entity })
        }
        KeyCode::F2 => commands.trigger(RenameSymbol { entity }),
        _ => {}
    }
}
