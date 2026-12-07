//! The examples' editor keymap. The editor maps only the keys it can't work
//! without (typing, motion, copy/paste, undo/redo, Tab, paging, Escape); an
//! app binds every other command itself. This is one way to do that, with a
//! plain Bevy observer (`apps/bevscode` uses leafwing-input-manager).

use bevy::input::keyboard::KeyboardInput;
use bevy::input_focus::FocusedInput;
use bevy::prelude::*;
use bevy_code_editor::input::commands::{
    AddCursorAbove, AddCursorAtNextOccurrence, AddCursorBelow, FoldAll, ToggleFold, ToggleGotoLine,
    Unfold, UnfoldAll,
};
use bevy_code_editor::prelude::{CodeEdit, CodeEditQueue, CodeEditor};

/// Held modifiers, with Cmd standing in for Ctrl on macOS.
pub struct Chord {
    pub command: bool,
    pub shift: bool,
    pub alt: bool,
}

impl Chord {
    pub fn of(keys: &ButtonInput<KeyCode>) -> Self {
        let command = if cfg!(target_os = "macos") {
            [KeyCode::SuperLeft, KeyCode::SuperRight]
        } else {
            [KeyCode::ControlLeft, KeyCode::ControlRight]
        };
        Self {
            command: keys.any_pressed(command),
            shift: keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]),
            alt: keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]),
        }
    }
}

/// Ctrl/Cmd+G go to line, +D next occurrence, +Alt+Up/Down add a caret,
/// +Shift+[ / ] fold / unfold, +Alt+[ / ] fold / unfold all, +Shift+K delete
/// line.
pub fn editor_keymap(
    input: On<FocusedInput<KeyboardInput>>,
    keys: Res<ButtonInput<KeyCode>>,
    mut editors: Query<&mut CodeEditQueue, With<CodeEditor>>,
    mut commands: Commands,
) {
    let entity = input.event().focused_entity;
    let key = &input.event().input;
    if !key.state.is_pressed() || !editors.contains(entity) {
        return;
    }
    let chord = Chord::of(&keys);
    if !chord.command {
        return;
    }
    match (key.key_code, chord.shift, chord.alt) {
        (KeyCode::KeyG, false, false) => commands.trigger(ToggleGotoLine { entity }),
        (KeyCode::KeyD, false, false) => commands.trigger(AddCursorAtNextOccurrence { entity }),
        (KeyCode::ArrowUp, false, true) => commands.trigger(AddCursorAbove { entity }),
        (KeyCode::ArrowDown, false, true) => commands.trigger(AddCursorBelow { entity }),
        (KeyCode::BracketLeft, true, false) => commands.trigger(ToggleFold { entity }),
        (KeyCode::BracketRight, true, false) => commands.trigger(Unfold { entity }),
        (KeyCode::BracketLeft, false, true) => commands.trigger(FoldAll { entity }),
        (KeyCode::BracketRight, false, true) => commands.trigger(UnfoldAll { entity }),
        (KeyCode::KeyK, true, false) => {
            if let Ok(mut queue) = editors.get_mut(entity) {
                queue.push(CodeEdit::DeleteLine);
            }
        }
        _ => {}
    }
}
