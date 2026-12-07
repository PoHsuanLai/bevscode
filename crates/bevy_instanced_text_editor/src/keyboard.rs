//! The keys a code editor can't work without and Bevy's text input doesn't
//! map (D9): undo/redo, Tab/Shift+Tab, PageUp/PageDown and Escape.
//!
//! Plain editing keys (typing, arrows, Backspace, copy/paste, …) are
//! upstream's keyboard observer's. Everything else — fold, add cursor, go to
//! line, save — is the app's keymap, which queues commands on the editor.

use bevy::input::keyboard::{Key, KeyCode, KeyboardInput};
use bevy::input::ButtonInput;
use bevy::input_focus::FocusedInput;
use bevy::prelude::*;
use bevy::text::TextEdit;
use bevy_instanced_text::{ImePreedit, Modifier, TextEditQueue, TextInteractionBindings};

use crate::commands::{CodeEdit, CodeEditQueue};
use crate::text_state::TextEditor;

/// Tab and Shift+Tab move focus instead of indenting (Monaco's tab focus
/// mode): the editor leaves the key to Bevy's tab navigation.
#[derive(Component, Clone, Copy, Debug, Default, Reflect)]
#[reflect(Component, Default, Debug)]
pub struct TabMovesFocus;

/// Map one key press to the [`CodeEdit`] the editor gives it, if any.
/// `command` is the platform's shortcut modifier (Ctrl, or Cmd on macOS).
pub fn key_to_code_edit(
    input: &KeyboardInput,
    keys: &ButtonInput<Key>,
    bindings: &TextInteractionBindings,
) -> Option<CodeEdit> {
    if !input.state.is_pressed() {
        return None;
    }
    let shift = Modifier::Shift.pressed(keys);
    let alt = Modifier::Alt.pressed(keys);
    let command = bindings.command_pressed(keys);
    match &input.logical_key {
        // The letter, or on a non-Latin layout the physical key.
        Key::Character(c) if command && !alt => {
            let letter = c.to_lowercase();
            let latin = letter.chars().all(|ch| ch.is_ascii_alphabetic());
            match (letter.as_str(), latin, input.key_code) {
                ("z", true, _) | (_, false, KeyCode::KeyZ) if shift => Some(CodeEdit::Redo),
                ("z", true, _) | (_, false, KeyCode::KeyZ) => Some(CodeEdit::Undo),
                ("y", true, _) | (_, false, KeyCode::KeyY) if !shift => Some(CodeEdit::Redo),
                _ => None,
            }
        }
        Key::Undo => Some(CodeEdit::Undo),
        Key::Redo => Some(CodeEdit::Redo),
        Key::Tab if !command && !alt => Some(if shift {
            CodeEdit::Outdent
        } else {
            CodeEdit::Tab
        }),
        Key::PageUp if !command && !alt => Some(CodeEdit::PageUp(shift)),
        Key::PageDown if !command && !alt => Some(CodeEdit::PageDown(shift)),
        _ => None,
    }
}

type KeyboardEditorQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut CodeEditQueue,
        &'static mut TextEditQueue,
        &'static ImePreedit,
        Has<TabMovesFocus>,
        Option<&'static bevy::text::TextReadWriteMode>,
    ),
    With<TextEditor>,
>;

/// Focused-keyboard observer for [`TextEditor`]s.
///
/// Keys bubbling up from a descendant (a text field in a popup) are
/// ignored. A mapped key is queued and stops bubbling. Escape collapses the selection
/// to the primary caret and keeps bubbling, so the app can also close its
/// popups on it; the editor keeps focus (`TextEditor` requires upstream's
/// `KeepFocusOnEscape`).
pub fn on_editor_keyboard(
    mut trigger: On<FocusedInput<KeyboardInput>>,
    mut editors: KeyboardEditorQuery,
    keys: Option<Res<ButtonInput<Key>>>,
    bindings: Option<Res<TextInteractionBindings>>,
) {
    // Only keys aimed at the editor: one bubbling up from a text field in
    // its popup (Bevy retargets it to each ancestor, the editor too) is
    // the field's, or Enter there would also break the editor's line.
    if trigger.original_event_target() != trigger.event_target() {
        return;
    }
    let Ok((mut code, mut text, preedit, tab_moves_focus, mode)) =
        editors.get_mut(trigger.event().focused_entity)
    else {
        return;
    };
    if preedit.is_composing() {
        return;
    }
    let input = &trigger.event().input;
    if !input.state.is_pressed() {
        return;
    }
    if input.logical_key == Key::Escape {
        text.queue_edit(TextEdit::CollapseSelection);
        return;
    }
    let default_keys = ButtonInput::<Key>::default();
    let keys = keys.as_deref().unwrap_or(&default_keys);
    let platform = TextInteractionBindings::platform();
    let bindings = bindings.as_deref().unwrap_or(&platform);
    let Some(edit) = key_to_code_edit(input, keys, bindings) else {
        return;
    };
    // In tab focus mode, and on a read-only view where it would do
    // nothing, Tab is left to focus navigation.
    let editable = mode.is_none_or(|m| *m == bevy::text::TextReadWriteMode::Editable);
    if (tab_moves_focus || !editable) && matches!(edit, CodeEdit::Tab | CodeEdit::Outdent) {
        return;
    }
    code.push(edit);
    trigger.propagate(false);
}
