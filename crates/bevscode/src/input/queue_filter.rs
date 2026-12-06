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
/// copy on the clipboard after the editor's plain one. A message rather than
/// an `EntityEvent` because the reader must run after the editor applies its
/// queue, not when the copy is queued.
#[derive(Message, Clone, Copy, Debug)]
pub(crate) struct CopyRequested {
    pub(crate) entity: Entity,
}

/// Editors that got an Escape press this frame. The editor queues
/// `CollapseSelection` for it, but other code may queue that edit too, so the
/// Escape side effects (closing popups and go-to-line, leaving tab focus
/// mode) key on the press, not the edit.
#[derive(Resource, Default)]
pub struct EscapePressed(pub(crate) Vec<Entity>);

/// Note Escape presses on editors for [`filter_focused_queue`].
pub fn note_escape(
    trigger: On<bevy::input_focus::FocusedInput<bevy::input::keyboard::KeyboardInput>>,
    editors: Query<(), With<CodeEditor>>,
    mut escapes: ResMut<EscapePressed>,
) {
    let event = trigger.event();
    if event.input.state.is_pressed()
        && event.input.logical_key == bevy::input::keyboard::Key::Escape
        && editors.contains(event.focused_entity)
    {
        escapes.0.push(event.focused_entity);
    }
}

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
        Option<&'static mut crate::completion::CompletionMenu>,
        Option<&'static crate::lsp_ui::state::LspRenamePopup>,
        &'static crate::settings::LspConfig,
        Option<&'static crate::settings::Suggest>,
        Option<&'static mut crate::lsp_ui::state::LspCodeActionsPopup>,
        Option<(
            &'static mut crate::lsp_ui::state::LspSignatureHelpPopup,
            &'static mut crate::lsp_ui::state::SignatureLifecycle,
        )>,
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
/// - a shown code actions popup takes Up, Down, Enter, Tab and Escape;
/// - a shown completion menu takes Up, Down, Enter, Tab and Escape, and a
///   typed commit character accepts its selected entry;
/// - shown signature help closes on Escape;
/// - an open go-to-line closes on Escape, which then does nothing else;
/// - Escape leaves tab focus mode;
/// - Ctrl+Alt+Up/Down (Cmd+Alt on macOS) add cursors in the conventional
///   keymap, so the plain caret motion upstream also queues for them is
///   dropped;
/// - a queued `Copy` also requests the syntax-highlighted copy.
#[allow(clippy::too_many_arguments)]
pub(crate) fn filter_focused_queue(
    input_focus: Res<InputFocus>,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    mut queues: FilterQueues,
    mut copy: MessageWriter<CopyRequested>,
    mut escapes: ResMut<EscapePressed>,
    #[cfg(feature = "lsp")] mut lsp: FilterLspQuery,
    #[cfg(feature = "lsp")] mut rename_keys: ResMut<crate::input::keyboard::RenameOwnedKeys>,
    #[cfg(feature = "lsp")] mut commands: Commands,
) {
    #[cfg(feature = "lsp")]
    for entity in rename_keys.0.drain(..) {
        if let Ok((mut text, mut code, _, _)) = queues.get_mut(entity) {
            text.clear();
            code.retain(|_| false);
        }
    }
    let escaped = std::mem::take(&mut escapes.0);
    let Some(focused) = input_focus.get() else {
        return;
    };
    let escaped = escaped.contains(&focused);
    let Ok((mut queue, code_queue, mut goto_line, mut misc)) = queues.get_mut(focused) else {
        return;
    };
    #[cfg(feature = "lsp")]
    let mut code_queue = code_queue;
    if queue.is_empty() && code_queue.is_empty() && !escaped {
        return;
    }

    #[cfg(feature = "lsp")]
    let mut lsp = lsp.get_mut(focused).ok();
    #[cfg(feature = "lsp")]
    if lsp
        .as_ref()
        .and_then(|row| row.1)
        .is_some_and(|rename| rename.is_visible())
    {
        queue.clear();
        code_queue.retain(|_| false);
        return;
    }

    // Offers `key` to the visible popups, the code actions list first, then
    // the completion menu, then (Escape only) signature help; `true` if one
    // took it.
    #[cfg(feature = "lsp")]
    let mut popup_takes = |key: crate::lsp_ui::interceptors::PopupKey| {
        use crate::lsp_ui::interceptors::*;
        let Some((menu, _, lsp_settings, suggest, actions, signature)) = lsp.as_mut() else {
            return false;
        };
        if let Some(actions) = actions {
            if code_actions_popup_intercept(focused, key, actions, &mut commands) {
                return true;
            }
        }
        if let Some(menu) = menu {
            let config = CompletionPopupConfig::new(lsp_settings, *suggest);
            if completion_popup_intercept(focused, key, menu, &config, &mut commands) {
                return true;
            }
        }
        match signature {
            // Escape also cancels signature help still waiting for its
            // first answer, but only a shown popup takes the key.
            Some((popup, lifecycle))
                if key == PopupKey::Escape && (popup.is_visible() || popup.anchor.is_some()) =>
            {
                let shown = popup.is_visible();
                popup.dismiss();
                lifecycle.dismiss();
                shown
            }
            _ => false,
        }
    };

    // Escape goes to the first thing open: a popup, then go-to-line. Either way the editor's `CollapseSelection` is dropped.
    let mut drop_collapse = false;
    if escaped {
        if misc.tab_focus_mode {
            misc.tab_focus_mode = false;
        }
        #[cfg(feature = "lsp")]
        {
            drop_collapse = popup_takes(crate::lsp_ui::interceptors::PopupKey::Escape);
        }
        if !drop_collapse && goto_line.active {
            goto_line.clear();
            drop_collapse = true;
        }
    }

    let held = |codes: [KeyCode; 2]| keys.as_ref().is_some_and(|k| k.any_pressed(codes));
    let command = held(if cfg!(target_os = "macos") {
        [KeyCode::SuperLeft, KeyCode::SuperRight]
    } else {
        [KeyCode::ControlLeft, KeyCode::ControlRight]
    });
    let alt = held([KeyCode::AltLeft, KeyCode::AltRight]);
    let queued = queue.pending().to_vec();
    let mut kept = Vec::with_capacity(queued.len());
    for edit in queued {
        if command && alt && matches!(edit, TextEdit::Up(_) | TextEdit::Down(_)) {
            continue;
        }
        if drop_collapse && matches!(edit, TextEdit::CollapseSelection) {
            drop_collapse = false;
            continue;
        }
        #[cfg(feature = "lsp")]
        {
            use crate::lsp_ui::interceptors::PopupKey;
            let key = match &edit {
                TextEdit::Up(false) => Some(PopupKey::Up),
                TextEdit::Down(false) => Some(PopupKey::Down),
                TextEdit::Insert(text) if text.as_str() == "\n" => Some(PopupKey::Enter),
                TextEdit::Insert(text) => {
                    let mut chars = text.chars();
                    match (chars.next(), chars.next()) {
                        (Some(c), None) => Some(PopupKey::Char(c)),
                        _ => None,
                    }
                }
                _ => None,
            };
            if key.is_some_and(&mut popup_takes) {
                continue;
            }
        }
        if matches!(edit, TextEdit::Copy) {
            copy.write(CopyRequested { entity: focused });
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
            if edit == CodeEdit::Tab && popup_takes(crate::lsp_ui::interceptors::PopupKey::Tab) {
                continue;
            }
            code_queue.push(edit);
        }
    }
}
