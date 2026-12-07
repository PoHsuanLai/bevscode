//! The examples' LSP keys, VS Code's defaults. Needs the examples' `lsp`
//! feature (`bevy_code_editor_lsp`). Shared through `#[path]`.
//!
//! - Ctrl+Space: completion (Ctrl on every platform: Cmd+Space is
//!   Spotlight on macOS)
//! - Ctrl+Shift+Space: signature help
//! - Ctrl+Shift+I: hover (VS Code's Ctrl+K Ctrl+I is a chord)
//! - F2: rename
//! - F12 / Shift+F12: go to definition / find references
//! - Shift+Alt+F: format document
//! - Ctrl+. (Cmd+. on macOS): code actions

use bevy::input::keyboard::KeyboardInput;
use bevy::input_focus::FocusedInput;
use bevy::prelude::*;
use bevy_code_editor::input::commands::RequestCompletion;
use bevy_code_editor::prelude::CodeEditor;
use bevy_code_editor::types::CursorState;
use bevy_code_editor_lsp::commands::{
    FindReferences, FormatDocument, GotoDefinition, RenameSymbol, RequestCodeActions, RequestHover,
    RequestSignatureHelp,
};

pub fn editor_lsp_keymap(
    input: On<FocusedInput<KeyboardInput>>,
    keys: Res<ButtonInput<KeyCode>>,
    editors: Query<&CursorState, With<CodeEditor>>,
    mut commands: Commands,
) {
    let entity = input.event().focused_entity;
    let key = &input.event().input;
    if !key.state.is_pressed() {
        return;
    }
    let Ok(cursor) = editors.get(entity) else {
        return;
    };
    let caret = cursor.position.0;
    let ctrl = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let alt = keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]);
    let command = if cfg!(target_os = "macos") {
        keys.any_pressed([KeyCode::SuperLeft, KeyCode::SuperRight])
    } else {
        ctrl
    };
    match key.key_code {
        KeyCode::Space if ctrl && shift => commands.trigger(RequestSignatureHelp {
            entity,
            char_index: caret,
        }),
        KeyCode::Space if ctrl => commands.trigger(RequestCompletion { entity }),
        KeyCode::KeyI if ctrl && shift => commands.trigger(RequestHover {
            entity,
            char_index: caret,
        }),
        KeyCode::F2 => commands.trigger(RenameSymbol { entity }),
        KeyCode::F12 if shift => commands.trigger(FindReferences {
            entity,
            char_index: None,
        }),
        KeyCode::F12 => commands.trigger(GotoDefinition {
            entity,
            char_index: None,
        }),
        KeyCode::KeyF if shift && alt => commands.trigger(FormatDocument { entity }),
        KeyCode::Period if command => commands.trigger(RequestCodeActions { entity }),
        _ => {}
    }
}
