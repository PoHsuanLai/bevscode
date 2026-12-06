//! [`EditorAction`] — the editor's action vocabulary — and the default
//! keybindings that produce it.
//!
//! The enum is deliberately leafwing-free: it is the *vocabulary*, and a host
//! that binds keys some other way still needs every variant to talk about. Only
//! the `Actionlike` derive and [`default_input_map`] — the parts that are about
//! *keybindings* rather than *actions* — sit behind the `leafwing` feature.

#[cfg(feature = "leafwing")]
use bevy::input::keyboard::KeyCode;
use bevy::prelude::*;
#[cfg(feature = "leafwing")]
use leafwing_input_manager::prelude::*;

/// The default keymap: a conventional desktop-editor layout over
/// [`EditorAction`].
///
/// Spawned onto the `EditorInputManager` entity by
/// [`EditorDispatchPlugin`](crate::plugin::EditorDispatchPlugin). A host that
/// wants different bindings but still wants leafwing can build its own
/// `InputMap` and skip that plugin.
#[cfg(feature = "leafwing")]
pub fn default_input_map() -> InputMap<EditorAction> {
    let mut input_map = InputMap::default();

    // Typing, Enter, Backspace/Delete (and their word variants), arrows,
    // Home/End (and Ctrl+Home/End), their Shift-selecting forms, Ctrl+A and
    // Ctrl+C/X/V are queued by `bevy_instanced_text`'s own keyboard observer.
    // Binding them here too would apply each of those keys twice.
    input_map.insert(EditorAction::InsertTab, KeyCode::Tab);
    input_map.insert(EditorAction::MoveCursorPageUp, KeyCode::PageUp);
    input_map.insert(EditorAction::MoveCursorPageDown, KeyCode::PageDown);
    // Upstream leaves Escape alone on a `KeepFocusOnEscape` editor, so it is
    // bevscode's: popups and goto-line close on it before the selection does.
    input_map.insert(EditorAction::ClearSelection, KeyCode::Escape);

    input_map.insert(
        EditorAction::Undo,
        ButtonlikeChord::new([KeyCode::ControlLeft, KeyCode::KeyZ]),
    );
    input_map.insert(
        EditorAction::Redo,
        ButtonlikeChord::new([KeyCode::ControlLeft, KeyCode::KeyY]),
    );
    input_map.insert(
        EditorAction::Redo,
        ButtonlikeChord::new([KeyCode::ControlLeft, KeyCode::ShiftLeft, KeyCode::KeyZ]),
    );

    input_map.insert(
        EditorAction::GotoLine,
        ButtonlikeChord::new([KeyCode::ControlLeft, KeyCode::KeyG]),
    );

    input_map.insert(
        EditorAction::RequestCompletion,
        ButtonlikeChord::new([KeyCode::ControlLeft, KeyCode::Space]),
    );
    input_map.insert(EditorAction::RenameSymbol, KeyCode::F2);

    input_map.insert(
        EditorAction::AddCursorAtNextOccurrence,
        ButtonlikeChord::new([KeyCode::ControlLeft, KeyCode::KeyD]),
    );
    input_map.insert(
        EditorAction::AddCursorAbove,
        ButtonlikeChord::new([KeyCode::ControlLeft, KeyCode::AltLeft, KeyCode::ArrowUp]),
    );
    input_map.insert(
        EditorAction::AddCursorBelow,
        ButtonlikeChord::new([KeyCode::ControlLeft, KeyCode::AltLeft, KeyCode::ArrowDown]),
    );

    input_map.insert(
        EditorAction::ToggleFold,
        ButtonlikeChord::new([
            KeyCode::ControlLeft,
            KeyCode::ShiftLeft,
            KeyCode::BracketLeft,
        ]),
    );
    input_map.insert(
        EditorAction::Fold,
        ButtonlikeChord::new([
            KeyCode::ControlLeft,
            KeyCode::ShiftLeft,
            KeyCode::BracketLeft,
        ]),
    );
    input_map.insert(
        EditorAction::Unfold,
        ButtonlikeChord::new([
            KeyCode::ControlLeft,
            KeyCode::ShiftLeft,
            KeyCode::BracketRight,
        ]),
    );
    input_map.insert(
        EditorAction::FoldAll,
        ButtonlikeChord::new([KeyCode::ControlLeft, KeyCode::AltLeft, KeyCode::BracketLeft]),
    );
    input_map.insert(
        EditorAction::UnfoldAll,
        ButtonlikeChord::new([
            KeyCode::ControlLeft,
            KeyCode::AltLeft,
            KeyCode::BracketRight,
        ]),
    );

    input_map.insert(
        EditorAction::Save,
        ButtonlikeChord::new([KeyCode::ControlLeft, KeyCode::KeyS]),
    );
    input_map.insert(
        EditorAction::Open,
        ButtonlikeChord::new([KeyCode::ControlLeft, KeyCode::KeyO]),
    );

    input_map
}

/// Everything the editor can be asked to do, independent of how it was asked.
///
/// One variant per user-visible editing operation.
/// [`execute_editor_action`](super::execute_editor_action) is the only thing
/// that consumes these: editing actions are queued on the focused editor
/// (see [`editing_command`](super::dispatch::editing_command)), IDE actions become
/// their `*Requested` message.
///
/// `Actionlike` is derived only under the `leafwing` feature — it is what lets
/// a variant sit in an `InputMap`, which is a statement about keybindings, not
/// about the action itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Reflect)]
#[cfg_attr(feature = "leafwing", derive(Actionlike))]
#[reflect(Debug, Hash, PartialEq)]
pub enum EditorAction {
    DeleteBackward,
    DeleteForward,
    DeleteWordBackward,
    DeleteWordForward,
    DeleteLine,

    InsertNewline,
    InsertTab,

    MoveCursorLeft,
    MoveCursorRight,
    MoveCursorUp,
    MoveCursorDown,
    MoveCursorWordLeft,
    MoveCursorWordRight,
    MoveCursorLineStart,
    MoveCursorLineEnd,
    MoveCursorDocumentStart,
    MoveCursorDocumentEnd,
    MoveCursorPageUp,
    MoveCursorPageDown,

    SelectLeft,
    SelectRight,
    SelectUp,
    SelectDown,
    SelectWordLeft,
    SelectWordRight,
    SelectLineStart,
    SelectLineEnd,
    SelectAll,
    ClearSelection,

    Copy,
    Cut,
    Paste,

    Undo,
    Redo,

    GotoLine,

    RequestCompletion,
    GotoDefinition,
    RenameSymbol,

    AddCursorAtNextOccurrence,
    AddCursorAbove,
    AddCursorBelow,
    ClearSecondaryCursors,

    ToggleFold,
    Fold,
    Unfold,
    FoldAll,
    UnfoldAll,

    Save,
    Open,
}

impl EditorAction {
    pub fn is_repeatable(&self) -> bool {
        matches!(
            self,
            EditorAction::DeleteBackward
                | EditorAction::DeleteForward
                | EditorAction::DeleteWordBackward
                | EditorAction::DeleteWordForward
                | EditorAction::MoveCursorLeft
                | EditorAction::MoveCursorRight
                | EditorAction::MoveCursorUp
                | EditorAction::MoveCursorDown
                | EditorAction::MoveCursorWordLeft
                | EditorAction::MoveCursorWordRight
                | EditorAction::SelectLeft
                | EditorAction::SelectRight
                | EditorAction::SelectUp
                | EditorAction::SelectDown
                | EditorAction::SelectWordLeft
                | EditorAction::SelectWordRight
                | EditorAction::Undo
                | EditorAction::Redo
                | EditorAction::InsertNewline
        )
    }

    /// Actions that mutate buffer contents. Suppressed when `Misc::read_only`
    /// is set; navigation, selection, copy, search, and fold actions stay
    /// available so the editor still behaves like a usable viewer.
    pub fn is_mutating(&self) -> bool {
        matches!(
            self,
            EditorAction::DeleteBackward
                | EditorAction::DeleteForward
                | EditorAction::DeleteWordBackward
                | EditorAction::DeleteWordForward
                | EditorAction::DeleteLine
                | EditorAction::InsertNewline
                | EditorAction::InsertTab
                | EditorAction::Cut
                | EditorAction::Paste
                | EditorAction::Undo
                | EditorAction::Redo
                | EditorAction::RenameSymbol
        )
    }
}
