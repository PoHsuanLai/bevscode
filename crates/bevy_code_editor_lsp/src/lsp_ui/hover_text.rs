//! The observers of a hover's selectable text ([`HoverText`]): focus in it
//! keeps the hover open, Escape and leaving it close the hover.

use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input_focus::{FocusGained, FocusLost, FocusedInput};
use bevy::prelude::*;

use crate::lsp_ui::state::{HoverLifecycle, HoverText, LspHoverPopup};

/// Selecting in a hover's text keeps the hover open, wherever the pointer
/// goes.
pub fn on_hover_text_focus(
    gained: On<FocusGained>,
    texts: Query<&HoverText>,
    mut editors: Query<&mut HoverLifecycle>,
) {
    let Ok(text) = texts.get(gained.event_target()) else {
        return;
    };
    if let Ok(mut lifecycle) = editors.get_mut(text.editor) {
        lifecycle.focused = true;
    }
}

/// Focus leaving a hover's text closes the hover, unless the pointer is
/// still on it (a press on another of its texts).
pub fn on_hover_text_blur(
    lost: On<FocusLost>,
    texts: Query<&HoverText>,
    focus: Res<bevy::input_focus::InputFocus>,
    mut editors: Query<(&mut LspHoverPopup, &mut HoverLifecycle)>,
) {
    let Ok(text) = texts.get(lost.event_target()) else {
        return;
    };
    // On to another text of the same hover: that one holds it now.
    let still_in = focus
        .get()
        .and_then(|e| texts.get(e).ok())
        .is_some_and(|now| now.editor == text.editor);
    if still_in {
        return;
    }
    if let Ok((mut popup, mut lifecycle)) = editors.get_mut(text.editor) {
        lifecycle.focused = false;
        if popup.is_visible() && !lifecycle.pointer_in_popup {
            popup.dismiss();
            lifecycle.dismiss();
        }
    }
}

/// A hover rebuilt for new content takes its focused text with it.
pub fn on_hover_text_removed(
    removed: On<Remove<HoverText>>,
    texts: Query<&HoverText>,
    focus: Res<bevy::input_focus::InputFocus>,
    mut editors: Query<&mut HoverLifecycle>,
) {
    if focus.get() != Some(removed.entity) {
        return;
    }
    if let Ok(mut lifecycle) = texts
        .get(removed.entity)
        .and_then(|text| editors.get_mut(text.editor))
    {
        lifecycle.focused = false;
    }
}

/// Escape closes the hover and gives focus back to the editor.
pub fn on_hover_text_key(
    mut input: On<FocusedInput<KeyboardInput>>,
    texts: Query<&HoverText>,
    mut editors: Query<(&mut LspHoverPopup, &mut HoverLifecycle)>,
    mut commands: Commands,
) {
    // Only the key aimed at the text, not one bubbling up past it.
    if input.original_event_target() != input.event_target() {
        return;
    }
    let Ok(text) = texts.get(input.event().focused_entity) else {
        return;
    };
    let key = &input.event().input;
    if !key.state.is_pressed() || key.logical_key != Key::Escape {
        return;
    }
    input.propagate(false);
    if let Ok((mut popup, mut lifecycle)) = editors.get_mut(text.editor) {
        popup.dismiss();
        lifecycle.dismiss();
    }
    bevy_code_editor::input::focus_after_input(&mut commands, text.editor);
}
