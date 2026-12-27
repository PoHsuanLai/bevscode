//! The app's keymap, with leafwing-input-manager. The editor binds only
//! the keys it can't work without (typing, motion, clipboard, undo); every
//! other command is the app's to bind. The defaults are VS Code's.
//!
//! One keymap entity holds the [`InputMap`]; [`run_actions`] sends each
//! pressed action to the focused editor, so the editor's keys do nothing
//! while the terminal has focus (and Ctrl+D still reaches the shell).

use bevy::input_focus::{FocusCause, InputFocus};
use bevy::prelude::*;
use bevy_code_editor::context_menu::{EditorContextMenuEntries, OpenContextMenu};
use bevy_code_editor::input::commands::{
    AddCursorAbove, AddCursorAtNextOccurrence, AddCursorBelow, FoldAll, RequestCompletion,
    ToggleFold, ToggleGotoLine, Unfold, UnfoldAll,
};
use bevy_code_editor::types::{CodeEditor, CursorState};
use bevy_code_editor_lsp::commands::{
    FindReferences, FormatDocument, GotoDefinition, RenameSymbol, RequestCodeActions, RequestHover,
    RequestSignatureHelp,
};
use bevy_code_editor_lsp::lsp_ui::HoverText;
use bevy_instanced_text_editor::{CodeEdit, CodeEditQueue};
use bevy_terminal_emulator::prelude::TerminalView;
use leafwing_input_manager::prelude::*;

use crate::files::SaveFile;

/// What the keymap can bind.
#[derive(Actionlike, PartialEq, Eq, Hash, Clone, Copy, Debug, Reflect)]
pub enum IdeAction {
    Save,
    GotoLine,
    AddCursorAtNextOccurrence,
    AddCursorAbove,
    AddCursorBelow,
    Fold,
    Unfold,
    FoldAll,
    UnfoldAll,
    DeleteLine,
    Completion,
    SignatureHelp,
    Hover,
    Rename,
    GotoDefinition,
    FindReferences,
    Format,
    CodeActions,
    /// Open the editor's context menu at the caret.
    ContextMenu,
    /// Focus the terminal, or back to the editor from it.
    ToggleTerminal,
}

/// Marks the entity holding the keymap's [`InputMap`] and [`ActionState`].
#[derive(Component, Default)]
#[require(ActionState<IdeAction>)]
pub struct Keymap;

/// VS Code's default keys. Cmd stands in for Ctrl on macOS, except where
/// macOS keeps Cmd for itself (Ctrl+Space, Ctrl+`).
pub fn default_keymap() -> InputMap<IdeAction> {
    use IdeAction::*;
    let command = if cfg!(target_os = "macos") {
        ModifierKey::Super
    } else {
        ModifierKey::Control
    };
    let cmd = |key: KeyCode| ButtonlikeChord::modified(command, key);
    let ctrl = |key: KeyCode| ButtonlikeChord::modified(ModifierKey::Control, key);
    InputMap::default()
        .with(Save, cmd(KeyCode::KeyS))
        .with(GotoLine, cmd(KeyCode::KeyG))
        .with(AddCursorAtNextOccurrence, cmd(KeyCode::KeyD))
        .with(AddCursorAbove, cmd(KeyCode::ArrowUp).with(ModifierKey::Alt))
        .with(
            AddCursorBelow,
            cmd(KeyCode::ArrowDown).with(ModifierKey::Alt),
        )
        .with(Fold, cmd(KeyCode::BracketLeft).with(ModifierKey::Shift))
        .with(Unfold, cmd(KeyCode::BracketRight).with(ModifierKey::Shift))
        .with(FoldAll, cmd(KeyCode::BracketLeft).with(ModifierKey::Alt))
        .with(UnfoldAll, cmd(KeyCode::BracketRight).with(ModifierKey::Alt))
        .with(DeleteLine, cmd(KeyCode::KeyK).with(ModifierKey::Shift))
        .with(Completion, ctrl(KeyCode::Space))
        .with(SignatureHelp, ctrl(KeyCode::Space).with(ModifierKey::Shift))
        // VS Code's Ctrl+K Ctrl+I is a two-key sequence.
        .with(Hover, ctrl(KeyCode::KeyI).with(ModifierKey::Shift))
        .with(Rename, KeyCode::F2)
        .with(GotoDefinition, KeyCode::F12)
        .with(
            FindReferences,
            ButtonlikeChord::modified(ModifierKey::Shift, KeyCode::F12),
        )
        .with(
            Format,
            ButtonlikeChord::modified(ModifierKey::Shift, KeyCode::KeyF).with(ModifierKey::Alt),
        )
        .with(CodeActions, cmd(KeyCode::Period))
        .with(
            ContextMenu,
            ButtonlikeChord::modified(ModifierKey::Shift, KeyCode::F10),
        )
        .with(ToggleTerminal, ctrl(KeyCode::Backquote))
}

/// Send the actions pressed this frame to the focused editor. With focus in
/// its hover's text, they are the editor's too, which gets focus back.
pub fn run_actions(
    keymap: Query<&ActionState<IdeAction>, With<Keymap>>,
    mut focus: ResMut<InputFocus>,
    mut editors: Query<(Entity, &CursorState, &mut CodeEditQueue), With<CodeEditor>>,
    terminals: Query<Entity, With<TerminalView>>,
    hovers: Query<&HoverText>,
    mut commands: Commands,
) {
    let Ok(actions) = keymap.single() else {
        return;
    };
    for action in actions.get_just_pressed() {
        if action == IdeAction::ToggleTerminal {
            let focused = focus.get();
            let target = if focused.is_some_and(|f| terminals.contains(f)) {
                editors.iter().next().map(|(e, ..)| e)
            } else {
                terminals.iter().next()
            };
            if let Some(target) = target {
                focus.set(target, FocusCause::Navigated);
            }
            continue;
        }
        if let Some(hover) = focus.get().and_then(|f| hovers.get(f).ok()) {
            focus.set(hover.editor, FocusCause::Navigated);
        }
        let Some((entity, cursor, mut queue)) = focus.get().and_then(|f| editors.get_mut(f).ok())
        else {
            continue;
        };
        let caret = cursor.position.0;
        match action {
            IdeAction::Save => commands.trigger(SaveFile { entity }),
            IdeAction::GotoLine => commands.trigger(ToggleGotoLine { entity }),
            IdeAction::AddCursorAtNextOccurrence => {
                commands.trigger(AddCursorAtNextOccurrence { entity })
            }
            IdeAction::AddCursorAbove => commands.trigger(AddCursorAbove { entity }),
            IdeAction::AddCursorBelow => commands.trigger(AddCursorBelow { entity }),
            IdeAction::Fold => commands.trigger(ToggleFold { entity }),
            IdeAction::Unfold => commands.trigger(Unfold { entity }),
            IdeAction::FoldAll => commands.trigger(FoldAll { entity }),
            IdeAction::UnfoldAll => commands.trigger(UnfoldAll { entity }),
            IdeAction::DeleteLine => queue.push(CodeEdit::DeleteLine),
            IdeAction::Completion => commands.trigger(RequestCompletion { entity }),
            IdeAction::SignatureHelp => commands.trigger(RequestSignatureHelp {
                entity,
                char_index: caret,
            }),
            IdeAction::Hover => commands.trigger(RequestHover {
                entity,
                char_index: caret,
            }),
            IdeAction::Rename => commands.trigger(RenameSymbol { entity }),
            IdeAction::GotoDefinition => commands.trigger(GotoDefinition {
                entity,
                char_index: None,
            }),
            IdeAction::FindReferences => commands.trigger(FindReferences {
                entity,
                char_index: None,
            }),
            IdeAction::Format => commands.trigger(FormatDocument { entity }),
            IdeAction::CodeActions => commands.trigger(RequestCodeActions { entity }),
            IdeAction::ContextMenu => commands.trigger(OpenContextMenu { entity }),
            IdeAction::ToggleTerminal => {}
        }
    }
}

/// Show [`default_keymap`]'s keys beside the context menu's entries, as
/// VS Code writes them. Fixed labels: a keymap rebound at run time sets its
/// own with `EditorContextMenuEntries::set_keys`.
pub fn label_context_menu_keys(entries: Option<ResMut<EditorContextMenuEntries>>) {
    let Some(mut entries) = entries else {
        return;
    };
    let cmd = if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    };
    for (id, keys) in [
        ("lsp.goto_definition", "F12".to_string()),
        ("lsp.find_references", "Shift+F12".to_string()),
        ("lsp.rename", "F2".to_string()),
        ("lsp.format_document", "Shift+Alt+F".to_string()),
        ("lsp.quick_fix", format!("{cmd}+.")),
        ("editor.cut", format!("{cmd}+X")),
        ("editor.copy", format!("{cmd}+C")),
        ("editor.paste", format!("{cmd}+V")),
    ] {
        entries.set_keys(id, keys);
    }
}
