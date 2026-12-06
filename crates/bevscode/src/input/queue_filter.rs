//! bevscode's say over the commands queued on the focused editor before the
//! editor applies them.
//!
//! Keys the editor maps itself (arrows, Enter, Backspace, typing, copy and
//! paste) are queued straight onto its `TextEditQueue` by
//! `bevy_instanced_text`'s keyboard observer, without passing through
//! [`execute_editor_action`](super::execute_editor_action). Popups that own
//! some of those keys take them back here.

use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::text::TextEdit;
use bevy_instanced_text_editor::TextEditQueue;

use crate::input::action_events::CopyRequested;
use crate::types::CodeEditor;
#[cfg(feature = "lsp")]
use crate::types::CursorState;

/// Runs in `PostUpdate`, before the editor applies its queue
/// ([`EditorSystems::Apply`](bevy_instanced_text_editor::EditorSystems)).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct QueueFilterSet;

/// Runs in `PostUpdate`, after the editor applied its queue: the text and
/// selections are this frame's.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct AfterEditSet;

#[cfg(feature = "lsp")]
type FilterLspQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static CursorState,
        Option<&'static mut crate::lsp_ui::completion::LspCompletionPopup>,
        Option<&'static mut crate::lsp_ui::state::CompletionLifecycle>,
        Option<&'static crate::lsp_ui::state::LspRenamePopup>,
        &'static crate::settings::LspConfig,
        Option<&'static crate::settings::Suggest>,
        &'static mut bevy_instanced_text_editor::CodeEditQueue,
    ),
    With<CodeEditor>,
>;

/// Filter the focused editor's queued `TextEdit`s:
/// - a visible rename popup owns the keyboard: drop everything, including
///   the key that closed it;
/// - a visible completion popup takes Up, Down and Enter;
/// - Ctrl+Alt+Up/Down add cursors, so their plain caret motion is dropped;
/// - a queued `Copy` also requests the syntax-highlighted copy;
/// - a queued `Backspace` arms the completion refilter.
pub fn filter_focused_queue(
    input_focus: Res<InputFocus>,
    keys: Res<ButtonInput<KeyCode>>,
    mut queues: Query<&mut TextEditQueue, With<CodeEditor>>,
    mut copy: MessageWriter<CopyRequested>,
    #[cfg(feature = "lsp")] mut lsp: FilterLspQuery,
    #[cfg(feature = "lsp")] mut rename_keys: ResMut<crate::input::keyboard::RenameOwnedKeys>,
    #[cfg(feature = "lsp")] mut pending: ResMut<
        crate::input::handlers::lsp_followup::PendingActionFollowup,
    >,
) {
    #[cfg(feature = "lsp")]
    for entity in rename_keys.0.drain(..) {
        if let Ok(mut queue) = queues.get_mut(entity) {
            queue.clear();
        }
    }
    let Some(focused) = input_focus.get() else {
        return;
    };
    let Ok(mut queue) = queues.get_mut(focused) else {
        return;
    };
    if queue.is_empty() {
        return;
    }
    let queued = queue.pending().to_vec();

    #[cfg(feature = "lsp")]
    let mut lsp = lsp.get_mut(focused).ok();
    #[cfg(feature = "lsp")]
    if lsp
        .as_ref()
        .and_then(|row| row.3)
        .is_some_and(|rename| rename.is_visible())
    {
        queue.clear();
        return;
    }

    let ctrl = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let alt = keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]);
    let mut kept = Vec::with_capacity(queued.len());
    for edit in queued {
        if ctrl && alt && matches!(edit, TextEdit::Up(_) | TextEdit::Down(_)) {
            continue;
        }
        #[cfg(feature = "lsp")]
        if let Some((
            cursor,
            Some(completion),
            Some(lifecycle),
            _,
            lsp_settings,
            suggest,
            code_queue,
        )) = lsp.as_mut()
        {
            let action = match &edit {
                TextEdit::Up(false) => Some(super::EditorAction::MoveCursorUp),
                TextEdit::Down(false) => Some(super::EditorAction::MoveCursorDown),
                TextEdit::Insert(text) if text.as_str() == "\n" => {
                    Some(super::EditorAction::InsertNewline)
                }
                _ => None,
            };
            let config =
                crate::lsp_ui::interceptors::CompletionPopupConfig::new(lsp_settings, *suggest);
            if action.is_some_and(|action| {
                crate::lsp_ui::interceptors::completion_popup_intercept(
                    action,
                    cursor.position.0,
                    completion,
                    lifecycle,
                    &config,
                    code_queue,
                )
            }) {
                continue;
            }
        }
        if matches!(edit, TextEdit::Copy) {
            copy.write(CopyRequested);
        }
        #[cfg(feature = "lsp")]
        if matches!(edit, TextEdit::Backspace) {
            *pending = crate::input::handlers::lsp_followup::PendingActionFollowup::DeleteBackward;
        }
        kept.push(edit);
    }
    queue.clear();
    for edit in kept {
        queue.queue_edit(edit);
    }
}
