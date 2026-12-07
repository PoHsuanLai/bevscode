//! Go-to-line: the toggle, and the field's keys.

use crate::input::commands::ToggleGotoLine;
use crate::text_view::InstancedText;
use crate::types::*;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input_focus::{FocusCause, FocusLost, FocusedInput, InputFocus};
use bevy::prelude::*;
use bevy::text::{EditableText, EditableTextFilter};
use bevy_instanced_text_editor::RopeBuffer;

pub fn on_toggle_goto_line(
    trigger: On<ToggleGotoLine>,
    mut q: Query<&mut GotoLineState, With<CodeEditor>>,
    modal: super::ModalGuard,
) {
    if modal.blocks(trigger.event().entity) {
        return;
    }
    let Ok(mut goto_line_state) = q.get_mut(trigger.event().entity) else {
        return;
    };
    goto_line_state.active = !goto_line_state.active;
    if goto_line_state.active {
        goto_line_state.input.clear();
    }
}

/// A go-to-line field takes focus as it appears, and takes only digits.
pub fn on_goto_line_field_added(
    added: On<Add<GotoLineField>>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    commands
        .entity(added.entity)
        .insert(EditableTextFilter::new(|c| c.is_ascii_digit()));
    focus.set(added.entity, FocusCause::Navigated);
}

/// Enter goes to the typed line; Enter and Escape close the prompt and give
/// focus back to the editor.
pub fn on_goto_line_field_key(
    mut input: On<FocusedInput<KeyboardInput>>,
    fields: Query<(&GotoLineField, &EditableText)>,
    mut editors: Query<
        (
            &mut GotoLineState,
            &mut SelectionState,
            &mut CursorState,
            &InstancedText<RopeBuffer>,
        ),
        With<CodeEditor>,
    >,
    mut commands: Commands,
) {
    // Only the key aimed at the field, not one bubbling up past it.
    if input.original_event_target() != input.event_target() {
        return;
    }
    let Ok((field, text)) = fields.get(input.event().focused_entity) else {
        return;
    };
    let key = &input.event().input;
    if !key.state.is_pressed() || !matches!(key.logical_key, Key::Enter | Key::Escape) {
        return;
    }
    let enter = key.logical_key == Key::Enter;
    input.propagate(false);
    let Ok((mut state, mut selection, mut cursor, buffer)) = editors.get_mut(field.editor) else {
        return;
    };
    if enter {
        state.input = text.value().to_string();
        state.goto(&mut selection, &mut cursor, buffer);
    }
    state.clear();
    crate::input::focus_after_input(&mut commands, field.editor);
}

/// Clicking away from the field closes the prompt, as in VS Code.
pub fn on_goto_line_field_blur(
    lost: On<FocusLost>,
    fields: Query<&GotoLineField>,
    mut states: Query<&mut GotoLineState>,
) {
    let Ok(field) = fields.get(lost.event_target()) else {
        return;
    };
    if let Ok(mut state) = states.get_mut(field.editor) {
        if state.active {
            state.clear();
        }
    }
}
