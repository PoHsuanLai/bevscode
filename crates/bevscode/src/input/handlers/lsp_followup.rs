//! Post-action LSP follow-up: backspace refilter and popup dismiss.

use crate::types::*;
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;

/// Set by `filter_focused_queue` when a `Backspace` is queued, for
/// `lsp_followup` to refilter completion once it is applied. Reset at the
/// start of `lsp_followup` so it never leaks into the next frame.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingActionFollowup {
    #[default]
    Idle,
    DeleteBackward,
}

pub fn lsp_followup(
    mut pending: ResMut<PendingActionFollowup>,
    input_focus: Res<InputFocus>,
    editor_query: Query<
        (&CursorState, &crate::text_view::InstancedText<RopeBuffer>),
        With<CodeEditor>,
    >,
    mut lsp_query: Query<
        (
            Option<&mut bevy_lsp::LspDocument>,
            &mut crate::lsp_ui::completion::LspCompletionPopup,
            &mut crate::lsp_ui::state::CompletionLifecycle,
        ),
        With<CodeEditor>,
    >,
) {
    let snapshot = std::mem::take(&mut *pending);
    if snapshot != PendingActionFollowup::DeleteBackward {
        return;
    }

    let Some(entity) = input_focus.get() else {
        return;
    };
    let Ok((cursor, buffer)) = editor_query.get(entity) else {
        return;
    };
    let Ok((lsp_document, mut completion_state, mut completion_lifecycle)) =
        lsp_query.get_mut(entity)
    else {
        return;
    };

    // Backspace inside an active completion popup refilters or hides
    // the popup based on whether the cursor is still past the popup's
    // anchor position.
    if completion_state.visible {
        if cursor.position.0 > completion_state.start_char_index {
            crate::input::actions::update_completion_filter(
                cursor,
                buffer.rope(),
                &mut completion_state,
            );
        } else {
            // Empty prefix or cursor moved before anchor: hide.
            completion_state.dismiss();
            completion_lifecycle.dismiss();
        }
    }

    let _ = (buffer, lsp_document);
}
