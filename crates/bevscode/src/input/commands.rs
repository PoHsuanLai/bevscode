//! Editor commands the app binds to keys (D9, D22).
//!
//! The editor maps only the keys it can't work without (typing, motion,
//! copy/paste, undo/redo, Tab, paging, Escape). Every other command is one of
//! these [`EntityEvent`]s, triggered on the editor it is for:
//!
//! ```rust,no_run
//! # use bevy::prelude::*;
//! # use bevy::input::keyboard::KeyboardInput;
//! # use bevy::input_focus::FocusedInput;
//! use bevscode::input::commands::ToggleFold;
//!
//! fn keymap(input: On<FocusedInput<KeyboardInput>>, keys: Res<ButtonInput<KeyCode>>, mut commands: Commands) {
//!     let ctrl = keys.pressed(KeyCode::ControlLeft);
//!     if ctrl && input.event().input.key_code == KeyCode::BracketLeft && input.event().input.state.is_pressed() {
//!         commands.trigger(ToggleFold { entity: input.event().focused_entity });
//!     }
//! }
//! ```
//!
//! Text commands Bevy and `bevy_instanced_text_editor` already have a word
//! for go on the editor's queues instead: `TextEditQueue` for a Bevy
//! `TextEdit`, `CodeEditQueue` for a `CodeEdit` (`DeleteLine`, `Indent`, …).

use bevy::prelude::*;

/// Fold the region at the primary caret, or unfold it if folded.
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct ToggleFold {
    /// The editor the command is for.
    pub entity: Entity,
}

/// Fold the region at the primary caret.
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct Fold {
    /// The editor the command is for.
    pub entity: Entity,
}

/// Unfold the region at the primary caret.
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct Unfold {
    /// The editor the command is for.
    pub entity: Entity,
}

/// Fold every region.
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct FoldAll {
    /// The editor the command is for.
    pub entity: Entity,
}

/// Unfold every region.
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct UnfoldAll {
    /// The editor the command is for.
    pub entity: Entity,
}

/// Add a caret at the next occurrence of the primary selection (or the
/// word under the caret).
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct AddCursorAtNextOccurrence {
    /// The editor the command is for.
    pub entity: Entity,
}

/// Add a caret on the line above the primary caret.
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct AddCursorAbove {
    /// The editor the command is for.
    pub entity: Entity,
}

/// Add a caret on the line below the primary caret.
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct AddCursorBelow {
    /// The editor the command is for.
    pub entity: Entity,
}

/// Keep only the primary selection.
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct ClearSecondaryCursors {
    /// The editor the command is for.
    pub entity: Entity,
}

/// Open or close the editor's go-to-line state ([`GotoLineState`](crate::types::GotoLineState)).
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct ToggleGotoLine {
    /// The editor the command is for.
    pub entity: Entity,
}

/// Open the [`CompletionMenu`](crate::completion::CompletionMenu) for the
/// word at the primary caret, asking its providers for entries. The editor
/// triggers this itself after a trigger character or a long enough word.
/// Ignored when the editor is read-only.
#[cfg(feature = "lsp")]
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct RequestCompletion {
    /// The editor the command is for.
    pub entity: Entity,
}

/// Start renaming the symbol at the primary caret. Ignored when the
/// editor is read-only.
#[cfg(feature = "lsp")]
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct RenameSymbol {
    /// The editor the command is for.
    pub entity: Entity,
}

/// Request hover information for the character at `char_index`, after the
/// editor's hover delay ([`LspConfig::hover`](crate::settings::LspConfig)).
/// Past the end of a line, the line's last char. Resting the pointer on a
/// char triggers this; a "show hover" key can too.
#[cfg(feature = "lsp")]
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct RequestHover {
    /// The editor the command is for.
    pub entity: Entity,
    /// Char index into the editor's text.
    pub char_index: usize,
}

/// Request signature help at `char_index`. Ignored when
/// [`Suggest::parameter_hints`](crate::settings::Suggest) is off. The editor
/// triggers this itself after typing one of the server's signature-help
/// trigger characters.
#[cfg(feature = "lsp")]
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct RequestSignatureHelp {
    /// The editor the command is for.
    pub entity: Entity,
    /// Char index into the editor's text.
    pub char_index: usize,
}

/// Accept the entry at position `item_index` of the completion menu's
/// [`visible`](crate::completion::CompletionMenu::visible) entries. Enter,
/// Tab, a commit character and a click on a row all accept through this.
#[cfg(feature = "lsp")]
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct ApplyCompletion {
    /// The editor the command is for.
    pub entity: Entity,
    /// Position in the menu's visible entries.
    pub item_index: usize,
}

/// Close the completion menu without accepting an entry.
#[cfg(feature = "lsp")]
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct DismissCompletion {
    /// The editor the command is for.
    pub entity: Entity,
}

/// Go to the definition of the symbol at `char_index`, or at the primary
/// caret when `None`. Ctrl+click triggers this. A definition in the same
/// file moves the caret there; one elsewhere triggers
/// [`NavigateToFile`](crate::lsp_ui::NavigateToFile), and several trigger
/// [`MultipleLocations`](crate::lsp_ui::MultipleLocations), for the app.
#[cfg(feature = "lsp")]
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct GotoDefinition {
    /// The editor the command is for.
    pub entity: Entity,
    /// Char index into the editor's text; `None` for the primary caret.
    pub char_index: Option<usize>,
}

/// Find the references to the symbol at `char_index`, or at the primary
/// caret when `None`. The answer arrives as
/// [`MultipleLocations`](crate::lsp_ui::MultipleLocations) for the app to
/// list.
#[cfg(feature = "lsp")]
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct FindReferences {
    /// The editor the command is for.
    pub entity: Entity,
    /// Char index into the editor's text; `None` for the primary caret.
    pub char_index: Option<usize>,
}

/// Format the whole document with the language server, using the editor's
/// [`Indentation`](crate::settings::Indentation). Ignored when the editor
/// is read-only.
#[cfg(feature = "lsp")]
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct FormatDocument {
    /// The editor the command is for.
    pub entity: Entity,
}

/// Ask the language server for code actions at the primary selection,
/// passing the diagnostics that overlap it, and list them in the code
/// actions popup. Ignored when the editor is read-only.
#[cfg(feature = "lsp")]
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct RequestCodeActions {
    /// The editor the command is for.
    pub entity: Entity,
}

/// Apply the code action at `index` in the code actions popup, resolving
/// it with the server first when it comes without an edit. Enter and a
/// click on a row apply through this.
#[cfg(feature = "lsp")]
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct ApplyCodeAction {
    /// The editor the command is for.
    pub entity: Entity,
    /// Position in the popup's actions.
    pub index: usize,
}

/// Close the code actions popup without applying an action.
#[cfg(feature = "lsp")]
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct DismissCodeActions {
    /// The editor the command is for.
    pub entity: Entity,
}

pub(crate) fn register(app: &mut App) {
    app.register_type::<ToggleFold>()
        .register_type::<Fold>()
        .register_type::<Unfold>()
        .register_type::<FoldAll>()
        .register_type::<UnfoldAll>()
        .register_type::<AddCursorAtNextOccurrence>()
        .register_type::<AddCursorAbove>()
        .register_type::<AddCursorBelow>()
        .register_type::<ClearSecondaryCursors>()
        .register_type::<ToggleGotoLine>();
    #[cfg(feature = "lsp")]
    app.register_type::<RequestCompletion>()
        .register_type::<RenameSymbol>()
        .register_type::<RequestHover>()
        .register_type::<RequestSignatureHelp>()
        .register_type::<ApplyCompletion>()
        .register_type::<DismissCompletion>()
        .register_type::<GotoDefinition>()
        .register_type::<FindReferences>()
        .register_type::<FormatDocument>()
        .register_type::<RequestCodeActions>()
        .register_type::<ApplyCodeAction>()
        .register_type::<DismissCodeActions>();
}
