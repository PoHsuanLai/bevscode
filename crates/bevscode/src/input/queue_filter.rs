//! bevscode's say over the commands queued on the focused editor before the
//! editor applies them.
//!
//! The editor's keys (typing, motion, copy/paste, undo/redo, Tab, paging,
//! Escape) are queued straight onto its `TextEditQueue` / `CodeEditQueue` by
//! `bevy_instanced_text`'s and `bevy_instanced_text_editor`'s keyboard
//! observers. Popups and the go-to-line state that own some of those keys
//! take them back here.

use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::text::TextEdit;
#[cfg(feature = "lsp")]
use bevy_instanced_text_editor::CodeEdit;
use bevy_instanced_text_editor::{CodeEditQueue, TextEditQueue};

use crate::types::{CodeEditor, GotoLineState};

/// A queued `Copy` on an editor, so bevscode can put the syntax-highlighted
/// copy on the clipboard after the editor's plain one.
#[derive(Message, Clone, Copy, Debug, Default, Reflect)]
#[reflect(Clone, Debug, Default)]
pub struct CopyRequested;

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
        Option<&'static mut crate::lsp_ui::completion::LspCompletionPopup>,
        Option<&'static mut crate::lsp_ui::state::CompletionLifecycle>,
        Option<&'static crate::lsp_ui::state::LspRenamePopup>,
        &'static crate::settings::LspConfig,
        Option<&'static crate::settings::Suggest>,
    ),
    With<CodeEditor>,
>;

type FilterQueues<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut TextEditQueue,
        &'static mut CodeEditQueue,
        &'static mut GotoLineState,
        &'static mut crate::settings::Misc,
    ),
    With<CodeEditor>,
>;

/// Filter the focused editor's queued commands:
/// - a visible rename popup owns the keyboard: drop everything, including
///   the key that closed it;
/// - a visible completion popup takes Up, Down, Enter, Tab and Escape;
/// - an open go-to-line closes on Escape, which then does nothing else;
/// - Escape leaves tab focus mode;
/// - Ctrl+Alt+Up/Down add cursors in the usual keymaps, so their plain caret
///   motion is dropped;
/// - a queued `Copy` also requests the syntax-highlighted copy;
/// - a queued `Backspace` arms the completion refilter.
pub fn filter_focused_queue(
    input_focus: Res<InputFocus>,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    mut queues: FilterQueues,
    mut copy: MessageWriter<CopyRequested>,
    #[cfg(feature = "lsp")] mut lsp: FilterLspQuery,
    #[cfg(feature = "lsp")] mut rename_keys: ResMut<crate::input::keyboard::RenameOwnedKeys>,
    #[cfg(feature = "lsp")] mut pending: ResMut<
        crate::input::handlers::lsp_followup::PendingActionFollowup,
    >,
) {
    #[cfg(feature = "lsp")]
    for entity in rename_keys.0.drain(..) {
        if let Ok((mut text, mut code, _, _)) = queues.get_mut(entity) {
            text.clear();
            code.retain(|_| false);
        }
    }
    let Some(focused) = input_focus.get() else {
        return;
    };
    let Ok((mut queue, code_queue, mut goto_line, mut misc)) = queues.get_mut(focused) else {
        return;
    };
    #[cfg(feature = "lsp")]
    let mut code_queue = code_queue;
    if queue.is_empty() && code_queue.is_empty() {
        return;
    }

    #[cfg(feature = "lsp")]
    let mut lsp = lsp.get_mut(focused).ok();
    #[cfg(feature = "lsp")]
    if lsp
        .as_ref()
        .and_then(|row| row.2)
        .is_some_and(|rename| rename.is_visible())
    {
        queue.clear();
        code_queue.retain(|_| false);
        return;
    }

    // Offers `key` to a visible completion popup; `true` if it took it.
    #[cfg(feature = "lsp")]
    let mut popup_takes = |key: crate::lsp_ui::interceptors::PopupKey,
                           code_queue: &mut CodeEditQueue| {
        let Some((Some(completion), Some(lifecycle), _, lsp_settings, suggest)) = lsp.as_mut()
        else {
            return false;
        };
        let config =
            crate::lsp_ui::interceptors::CompletionPopupConfig::new(lsp_settings, *suggest);
        crate::lsp_ui::interceptors::completion_popup_intercept(
            key, completion, lifecycle, &config, code_queue,
        )
    };

    let held = |codes: [KeyCode; 2]| keys.as_ref().is_some_and(|k| k.any_pressed(codes));
    let ctrl = held([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let alt = held([KeyCode::AltLeft, KeyCode::AltRight]);
    let queued = queue.pending().to_vec();
    let mut kept = Vec::with_capacity(queued.len());
    for edit in queued {
        if ctrl && alt && matches!(edit, TextEdit::Up(_) | TextEdit::Down(_)) {
            continue;
        }
        #[cfg(feature = "lsp")]
        {
            use crate::lsp_ui::interceptors::PopupKey;
            let key = match &edit {
                TextEdit::Up(false) => Some(PopupKey::Up),
                TextEdit::Down(false) => Some(PopupKey::Down),
                TextEdit::Insert(text) if text.as_str() == "\n" => Some(PopupKey::Enter),
                TextEdit::CollapseSelection => Some(PopupKey::Escape),
                _ => None,
            };
            if key.is_some_and(|key| popup_takes(key, &mut code_queue)) {
                continue;
            }
        }
        if matches!(edit, TextEdit::CollapseSelection) {
            if misc.tab_focus_mode {
                misc.tab_focus_mode = false;
            }
            if goto_line.active {
                goto_line.clear();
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

    #[cfg(feature = "lsp")]
    if code_queue.pending().contains(&CodeEdit::Tab) {
        let queued = code_queue.pending().to_vec();
        code_queue.retain(|_| false);
        for edit in queued {
            if edit == CodeEdit::Tab
                && popup_takes(crate::lsp_ui::interceptors::PopupKey::Tab, &mut code_queue)
            {
                continue;
            }
            code_queue.push(edit);
        }
    }
}
