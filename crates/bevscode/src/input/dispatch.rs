//! `EditorAction` → typed event dispatch, in two halves.
//!
//! [`dispatch_action_events`] is the leafwing frontend: it polls `ActionState`,
//! picks the just-pressed-or-repeating action, and hands it on. It exists only
//! under the `leafwing` feature.
//!
//! [`execute_editor_action`] is everything after that decision — gating and
//! interception — and then either queues the editing command on the focused
//! editor ([`editing_command`]) or emits the IDE action's message. It is
//! always available; a host with its own input pipeline calls it directly.

use super::action_events::*;
#[cfg(feature = "lsp")]
use super::handlers::lsp_followup::PendingActionFollowup;
use super::keybindings::EditorAction;
// Both are key-repeat machinery, which only the leafwing frontend runs.
#[cfg(feature = "leafwing")]
use crate::plugin::EditorInputManager;
#[cfg(feature = "leafwing")]
use crate::settings::KeyRepeatSettings;
use crate::types::*;
use bevy::ecs::system::SystemParam;
use bevy::input_focus::InputFocus;
#[cfg(feature = "leafwing")]
use bevy::platform::time::Instant;
use bevy::prelude::*;
use bevy::text::TextEdit;
use bevy_instanced_text_editor::{CodeEdit, CodeEditQueue, RopeBuffer, TextEditQueue};
#[cfg(feature = "leafwing")]
use leafwing_input_manager::prelude::*;

/// Scan order for "which action was just pressed".
///
/// Only the leafwing frontend consults this — a host driving
/// [`execute_editor_action`] already knows its action.
#[cfg(feature = "leafwing")]
const ALL_ACTIONS: [EditorAction; 49] = [
    EditorAction::DeleteBackward,
    EditorAction::DeleteForward,
    EditorAction::DeleteWordBackward,
    EditorAction::DeleteWordForward,
    EditorAction::DeleteLine,
    EditorAction::InsertNewline,
    EditorAction::InsertTab,
    EditorAction::MoveCursorLeft,
    EditorAction::MoveCursorRight,
    EditorAction::MoveCursorUp,
    EditorAction::MoveCursorDown,
    EditorAction::MoveCursorWordLeft,
    EditorAction::MoveCursorWordRight,
    EditorAction::MoveCursorLineStart,
    EditorAction::MoveCursorLineEnd,
    EditorAction::MoveCursorDocumentStart,
    EditorAction::MoveCursorDocumentEnd,
    EditorAction::MoveCursorPageUp,
    EditorAction::MoveCursorPageDown,
    EditorAction::SelectLeft,
    EditorAction::SelectRight,
    EditorAction::SelectUp,
    EditorAction::SelectDown,
    EditorAction::SelectWordLeft,
    EditorAction::SelectWordRight,
    EditorAction::SelectLineStart,
    EditorAction::SelectLineEnd,
    EditorAction::SelectAll,
    EditorAction::ClearSelection,
    EditorAction::Copy,
    EditorAction::Cut,
    EditorAction::Paste,
    EditorAction::Undo,
    EditorAction::Redo,
    EditorAction::GotoLine,
    EditorAction::RequestCompletion,
    EditorAction::GotoDefinition,
    EditorAction::RenameSymbol,
    EditorAction::AddCursorAtNextOccurrence,
    EditorAction::AddCursorAbove,
    EditorAction::AddCursorBelow,
    EditorAction::ClearSecondaryCursors,
    EditorAction::ToggleFold,
    EditorAction::Fold,
    EditorAction::Unfold,
    EditorAction::FoldAll,
    EditorAction::UnfoldAll,
    EditorAction::Save,
    EditorAction::Open,
];

#[derive(SystemParam)]
pub struct ActionEventWriters<'w> {
    goto_line: MessageWriter<'w, GotoLineRequested>,

    request_completion: MessageWriter<'w, RequestCompletionRequested>,
    goto_definition: MessageWriter<'w, GotoDefinitionRequested>,
    rename_symbol: MessageWriter<'w, RenameSymbolRequested>,

    add_cursor_next: MessageWriter<'w, AddCursorAtNextOccurrenceRequested>,
    add_cursor_above: MessageWriter<'w, AddCursorAboveRequested>,
    add_cursor_below: MessageWriter<'w, AddCursorBelowRequested>,
    clear_secondary_cursors: MessageWriter<'w, ClearSecondaryCursorsRequested>,

    toggle_fold: MessageWriter<'w, ToggleFoldRequested>,
    fold: MessageWriter<'w, FoldRequested>,
    unfold: MessageWriter<'w, UnfoldRequested>,
    fold_all: MessageWriter<'w, FoldAllRequested>,
    unfold_all: MessageWriter<'w, UnfoldAllRequested>,

    save: MessageWriter<'w, SaveRequested>,
    open: MessageWriter<'w, OpenRequested>,
}

impl<'w> ActionEventWriters<'w> {
    /// Emit the event corresponding to `action`.
    /// Emit the message for an IDE `action`. Editing actions are queued on
    /// the editor instead (see [`editing_command`]).
    fn emit(&mut self, action: EditorAction) {
        match action {
            EditorAction::GotoLine => {
                self.goto_line.write(GotoLineRequested);
            }
            EditorAction::RequestCompletion => {
                self.request_completion.write(RequestCompletionRequested);
            }
            EditorAction::GotoDefinition => {
                // No default keybinding and no built-in reader: built-in
                // goto-definition is ctrl-click (`input::mouse`). This event is
                // a host extension point for hosts that bind a key to it.
                self.goto_definition.write(GotoDefinitionRequested);
            }
            EditorAction::RenameSymbol => {
                self.rename_symbol.write(RenameSymbolRequested);
            }
            EditorAction::AddCursorAtNextOccurrence => {
                self.add_cursor_next
                    .write(AddCursorAtNextOccurrenceRequested);
            }
            EditorAction::AddCursorAbove => {
                self.add_cursor_above.write(AddCursorAboveRequested);
            }
            EditorAction::AddCursorBelow => {
                self.add_cursor_below.write(AddCursorBelowRequested);
            }
            EditorAction::ClearSecondaryCursors => {
                self.clear_secondary_cursors
                    .write(ClearSecondaryCursorsRequested);
            }
            EditorAction::ToggleFold => {
                self.toggle_fold.write(ToggleFoldRequested);
            }
            EditorAction::Fold => {
                self.fold.write(FoldRequested);
            }
            EditorAction::Unfold => {
                self.unfold.write(UnfoldRequested);
            }
            EditorAction::FoldAll => {
                self.fold_all.write(FoldAllRequested);
            }
            EditorAction::UnfoldAll => {
                self.unfold_all.write(UnfoldAllRequested);
            }
            // Save and Open are emitted directly by the dispatcher because
            // they need editor-state context (the buffer content for Save).
            _ => {}
        }
    }
}

/// A command for the editor's queues.
#[derive(Clone, Debug, PartialEq)]
pub enum QueuedCommand {
    Text(TextEdit),
    Code(CodeEdit),
}

/// The editor command an editing `action` stands for, or `None` for the IDE
/// actions (which are messages, see [`ActionEventWriters`]).
pub fn editing_command(action: EditorAction) -> Option<QueuedCommand> {
    use EditorAction as A;
    use QueuedCommand::{Code, Text};
    Some(match action {
        A::DeleteBackward => Text(TextEdit::Backspace),
        A::DeleteForward => Text(TextEdit::Delete),
        A::DeleteWordBackward => Text(TextEdit::BackspaceWord),
        A::DeleteWordForward => Text(TextEdit::DeleteWord),
        A::DeleteLine => Code(CodeEdit::DeleteLine),
        A::InsertNewline => Text(TextEdit::Insert("\n".into())),
        A::InsertTab => Code(CodeEdit::Tab),
        A::MoveCursorLeft => Text(TextEdit::Left(false)),
        A::MoveCursorRight => Text(TextEdit::Right(false)),
        A::MoveCursorUp => Text(TextEdit::Up(false)),
        A::MoveCursorDown => Text(TextEdit::Down(false)),
        A::MoveCursorWordLeft => Text(TextEdit::WordLeft(false)),
        A::MoveCursorWordRight => Text(TextEdit::WordRight(false)),
        A::MoveCursorLineStart => Text(TextEdit::LineStart(false)),
        A::MoveCursorLineEnd => Text(TextEdit::LineEnd(false)),
        A::MoveCursorDocumentStart => Text(TextEdit::TextStart(false)),
        A::MoveCursorDocumentEnd => Text(TextEdit::TextEnd(false)),
        A::MoveCursorPageUp => Code(CodeEdit::PageUp(false)),
        A::MoveCursorPageDown => Code(CodeEdit::PageDown(false)),
        A::SelectLeft => Text(TextEdit::Left(true)),
        A::SelectRight => Text(TextEdit::Right(true)),
        A::SelectUp => Text(TextEdit::Up(true)),
        A::SelectDown => Text(TextEdit::Down(true)),
        A::SelectWordLeft => Text(TextEdit::WordLeft(true)),
        A::SelectWordRight => Text(TextEdit::WordRight(true)),
        A::SelectLineStart => Text(TextEdit::LineStart(true)),
        A::SelectLineEnd => Text(TextEdit::LineEnd(true)),
        A::SelectAll => Text(TextEdit::SelectAll),
        A::ClearSelection => Text(TextEdit::CollapseSelection),
        A::Copy => Text(TextEdit::Copy),
        A::Cut => Text(TextEdit::Cut),
        A::Paste => Text(TextEdit::Paste),
        A::Undo => Code(CodeEdit::Undo),
        A::Redo => Code(CodeEdit::Redo),
        _ => return None,
    })
}

/// The LSP-side query [`execute_editor_action`] takes.
///
/// Public because a host driving `execute_editor_action` from its own system
/// has to name this type in that system's signature.
#[cfg(feature = "lsp")]
pub type DispatchLspQuery<'w, 's> = Query<
    'w,
    's,
    (
        Option<&'static mut bevy_lsp::LspDocument>,
        Option<&'static mut crate::lsp_ui::completion::LspCompletionPopup>,
        Option<&'static mut crate::lsp_ui::state::CompletionLifecycle>,
        Option<&'static crate::lsp_ui::state::LspRenamePopup>,
        &'static crate::settings::LspConfig,
        Option<&'static crate::settings::Suggest>,
    ),
    With<CodeEditor>,
>;

/// Everything [`execute_editor_action`] needs, and nothing about keybindings.
///
/// Deliberately free of leafwing types so the execution half compiles with the
/// `leafwing` feature off. The selection half's extra state lives in
/// [`ActionSelectionParams`] instead of here.
#[derive(SystemParam)]
pub struct DispatchParams<'w, 's> {
    input_focus: Res<'w, InputFocus>,
    misc_query: Query<'w, 's, &'static mut crate::settings::Misc, With<CodeEditor>>,
    queues:
        Query<'w, 's, (&'static mut TextEditQueue, &'static mut CodeEditQueue), With<CodeEditor>>,
    writers: ActionEventWriters<'w>,
}

/// The leafwing half: the `ActionState` to poll and the key-repeat clock.
///
/// `cursor_settings_query` is here rather than in [`DispatchParams`] because the
/// only thing that reads it is key repeat, which is a property of how the key
/// is *held* — a keybinding concern.
#[cfg(feature = "leafwing")]
#[derive(SystemParam)]
pub struct ActionSelectionParams<'w, 's> {
    action_query: Query<
        'w,
        's,
        (
            &'static ActionState<EditorAction>,
            &'static mut KeyRepeatState,
        ),
        With<EditorInputManager>,
    >,
    key_repeat_settings: Query<'w, 's, &'static KeyRepeatSettings, With<CodeEditor>>,
}

/// Leafwing keybinding frontend: `ActionState<EditorAction>` → one action per
/// frame → [`execute_editor_action`].
///
/// Owns exactly two things — picking the just-pressed action, and key repeat.
/// Everything downstream of "which action" is [`execute_editor_action`]'s, and
/// this function is a thin shim over it.
///
/// [`EditorDispatchPlugin`](crate::plugin::EditorDispatchPlugin) registers it in
/// `Update` inside `InputSet ∩ ActionDispatchSet`. Hosts that disable that
/// plugin but keep the `leafwing` feature can register it themselves with a
/// custom run condition; hosts that turn the feature off call
/// [`execute_editor_action`] from their own input pipeline instead.
#[cfg(feature = "leafwing")]
pub fn dispatch_action_events(
    mut selection: ActionSelectionParams,
    mut params: DispatchParams,
    #[cfg(feature = "lsp")] pending: ResMut<PendingActionFollowup>,
    #[cfg(feature = "lsp")] editor_query: Query<
        (
            &mut CursorState,
            &mut crate::text_view::InstancedText<RopeBuffer>,
            &mut GotoLineState,
        ),
        With<CodeEditor>,
    >,
    #[cfg(not(feature = "lsp"))] editor_query: Query<
        (
            &CursorState,
            &crate::text_view::InstancedText<RopeBuffer>,
            &mut GotoLineState,
        ),
        With<CodeEditor>,
    >,
    #[cfg(feature = "lsp")] lsp_query: DispatchLspQuery,
) {
    let Some(focused) = params.input_focus.get() else {
        return;
    };
    let Ok((action_state, mut key_repeat_state)) = selection.action_query.single_mut() else {
        warn!("No EditorInputManager entity found with ActionState");
        return;
    };

    let now = Instant::now();
    let mut action_to_execute: Option<EditorAction> = None;

    for action in ALL_ACTIONS {
        if action_state.just_pressed(&action) {
            action_to_execute = Some(action);
            if action.is_repeatable() {
                key_repeat_state.arm(action, now);
            }
            break;
        }
    }

    if action_to_execute.is_none() {
        if let Some(current_action) = key_repeat_state.current_action {
            if action_state.pressed(&current_action) {
                let default = KeyRepeatSettings::default();
                let settings = selection
                    .key_repeat_settings
                    .get(focused)
                    .unwrap_or(&default);
                if let Some(action) = key_repeat_state.tick(now, settings) {
                    action_to_execute = Some(action);
                }
            } else {
                key_repeat_state.release();
            }
        }
    }

    let Some(action) = action_to_execute else {
        return;
    };

    execute_editor_action(
        action,
        &mut params,
        #[cfg(feature = "lsp")]
        pending,
        editor_query,
        #[cfg(feature = "lsp")]
        lsp_query,
    );
}

/// Execute one [`EditorAction`] against the focused editor, whatever selected it.
///
/// This is the half that has nothing to do with keybindings, and it is the entry
/// point for a host that owns its own input pipeline: decide an `EditorAction`
/// however you like, then call this. It handles, in order — LSP rename-popup
/// suppression, read-only gating, tab-focus mode, completion-popup and goto-line
/// interception and the save/open special cases — and finally queues the
/// editing command on the focused editor or emits the IDE action's message.
///
/// Available with the `leafwing` feature off; nothing in its signature names a
/// leafwing type.
pub fn execute_editor_action(
    action: EditorAction,
    params: &mut DispatchParams,
    #[cfg(feature = "lsp")] mut pending: ResMut<PendingActionFollowup>,
    #[cfg(feature = "lsp")] mut editor_query: Query<
        (
            &mut CursorState,
            &mut crate::text_view::InstancedText<RopeBuffer>,
            &mut GotoLineState,
        ),
        With<CodeEditor>,
    >,
    #[cfg(not(feature = "lsp"))] mut editor_query: Query<
        (
            &CursorState,
            &crate::text_view::InstancedText<RopeBuffer>,
            &mut GotoLineState,
        ),
        With<CodeEditor>,
    >,
    #[cfg(feature = "lsp")] mut lsp_query: DispatchLspQuery,
) {
    let Some(focused) = params.input_focus.get() else {
        return;
    };

    // A visible rename popup owns the keyboard outright. Checked here rather
    // than in the selection half so it holds for any frontend, not just
    // leafwing's.
    #[cfg(feature = "lsp")]
    if let Ok((_, _, _, Some(rename_state), _, _)) = lsp_query.get(focused) {
        if rename_state.is_visible() {
            return;
        }
    }

    if action.is_mutating() {
        if let Ok(misc) = params.misc_query.get(focused) {
            if misc.read_only {
                return;
            }
        }
    }

    if matches!(action, EditorAction::InsertTab) {
        if let Ok(misc) = params.misc_query.get(focused) {
            if misc.tab_focus_mode {
                return;
            }
        }
    }
    if matches!(action, EditorAction::ClearSelection) {
        if let Ok(mut misc) = params.misc_query.get_mut(focused) {
            if misc.tab_focus_mode {
                misc.tab_focus_mode = false;
            }
        }
    }

    #[cfg(feature = "lsp")]
    if let Ok((
        _lsp_document,
        Some(mut completion_state),
        Some(mut completion_lifecycle),
        _,
        lsp_settings,
        suggest,
    )) = lsp_query.get_mut(focused)
    {
        let popup_cfg =
            crate::lsp_ui::interceptors::CompletionPopupConfig::new(lsp_settings, suggest);
        let cursor_pos = editor_query
            .get(focused)
            .map(|(cursor, _, _)| cursor.position.0)
            .unwrap_or_default();
        if let Ok((_, mut code_queue)) = params.queues.get_mut(focused) {
            if crate::lsp_ui::interceptors::completion_popup_intercept(
                action,
                cursor_pos,
                &mut completion_state,
                &mut completion_lifecycle,
                &popup_cfg,
                &mut code_queue,
            ) {
                return;
            }
        }
    }

    if let Ok((_, _, mut goto_line_state)) = editor_query.get_mut(focused) {
        if crate::types::goto_line::goto_line_intercept(action, &mut goto_line_state) {
            return;
        }
    }

    match action {
        EditorAction::Save => {
            if let Ok((_cursor, buffer, _)) = editor_query.get(focused) {
                let content: String = buffer.chars().collect();
                params.writers.save.write(SaveRequested { content });
            }
            return;
        }
        EditorAction::Open => {
            params.writers.open.write(OpenRequested);
            return;
        }
        _ => {}
    }

    #[cfg(feature = "lsp")]
    {
        *pending = if matches!(action, EditorAction::DeleteBackward) {
            PendingActionFollowup::DeleteBackward
        } else {
            PendingActionFollowup::Action
        };
    }

    let Some(command) = editing_command(action) else {
        params.writers.emit(action);
        return;
    };
    if let Ok((mut text_queue, mut code_queue)) = params.queues.get_mut(focused) {
        match command {
            QueuedCommand::Text(edit) => text_queue.queue_edit(edit),
            QueuedCommand::Code(edit) => code_queue.push(edit),
        }
    }
}
