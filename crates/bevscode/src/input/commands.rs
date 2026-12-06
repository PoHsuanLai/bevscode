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

macro_rules! editor_command {
    ($($(#[$doc:meta])* $name:ident),* $(,)?) => {
        $(
            $(#[$doc])*
            #[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
            #[reflect(Clone, Debug, PartialEq)]
            pub struct $name {
                /// The editor the command is for.
                pub entity: Entity,
            }
        )*
    };
}

editor_command!(
    /// Fold the region at the primary caret, or unfold it if folded.
    ToggleFold,
    /// Fold the region at the primary caret.
    Fold,
    /// Unfold the region at the primary caret.
    Unfold,
    /// Fold every region.
    FoldAll,
    /// Unfold every region.
    UnfoldAll,
    /// Add a caret at the next occurrence of the primary selection (or the
    /// word under the caret).
    AddCursorAtNextOccurrence,
    /// Add a caret on the line above the primary caret.
    AddCursorAbove,
    /// Add a caret on the line below the primary caret.
    AddCursorBelow,
    /// Keep only the primary selection.
    ClearSecondaryCursors,
    /// Open or close the editor's go-to-line state ([`GotoLineState`](crate::types::GotoLineState)).
    ToggleGotoLine,
);

#[cfg(feature = "lsp")]
editor_command!(
    /// Open completion at the primary caret.
    RequestCompletion,
    /// Start renaming the symbol at the primary caret. Ignored when the
    /// editor is read-only.
    RenameSymbol,
);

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
        .register_type::<RenameSymbol>();
}
