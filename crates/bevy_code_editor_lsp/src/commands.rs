//! The commands of the LSP-backed parts (`lsp` feature): completion, hover,
//! signature help, rename, navigation, formatting and code actions.

use bevy::prelude::*;

/// Open the [`CompletionMenu`](crate::completion::CompletionMenu) for the
/// word at the primary caret, asking its providers for entries. The editor
/// triggers this itself after a trigger character or a long enough word.
/// Ignored when the editor is read-only.
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct RequestCompletion {
    /// The editor the command is for.
    pub entity: Entity,
}

/// Start renaming the symbol at the primary caret. Ignored when the
/// editor is read-only.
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
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct ApplyCompletion {
    /// The editor the command is for.
    pub entity: Entity,
    /// Position in the menu's visible entries.
    pub item_index: usize,
}

/// Close the completion menu without accepting an entry.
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
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct FindReferences {
    /// The editor the command is for.
    pub entity: Entity,
    /// Char index into the editor's text; `None` for the primary caret.
    pub char_index: Option<usize>,
}

/// Format the whole document with the language server, using the editor's
/// [`Indentation`](bevy_code_editor::settings::Indentation). Ignored when the editor
/// is read-only.
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct FormatDocument {
    /// The editor the command is for.
    pub entity: Entity,
}

/// Ask the language server for code actions at the primary selection,
/// passing the diagnostics that overlap it, and list them in the code
/// actions popup. Ignored when the editor is read-only.
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct RequestCodeActions {
    /// The editor the command is for.
    pub entity: Entity,
}

/// Apply the code action at `index` in the code actions popup, resolving
/// it with the server first when it comes without an edit. Enter and a
/// click on a row apply through this.
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct ApplyCodeAction {
    /// The editor the command is for.
    pub entity: Entity,
    /// Position in the popup's actions.
    pub index: usize,
}

/// Close the code actions popup without applying an action.
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct DismissCodeActions {
    /// The editor the command is for.
    pub entity: Entity,
}

pub(crate) fn register(app: &mut App) {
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
