//! Rope-backed text editor on top of [`bevy_instanced_text`].
//!
//! Input is upstream's: a [`TextEditor`] is a `TextEditable` view, so keys,
//! IME and the pointer queue Bevy [`TextEdit`](bevy::text::TextEdit)s on its
//! `TextEditQueue`. The few keys a code editor needs on top (undo/redo,
//! Tab/Shift+Tab, PageUp/PageDown, Escape dropping extra carets) are
//! [`on_editor_keyboard`]'s; anything else is the app's keymap, which queues
//! a [`CodeEdit`] or a `TextEdit`. This crate adds the editing policy around them: the
//! typing rewrite ([`AutoEdits`]), applying each command to every selection,
//! [`CodeEdit`]s Bevy has no word for (undo, indent, ...), undo history, and
//! one [`OnEdit`] per frame listing every change, journaled by [`RopeBuffer`].
//!
//! ```rust,no_run
//! use bevy::prelude::*;
//! use bevy_instanced_text::prelude::*;
//! use bevy_instanced_text_editor::{InstancedTextEditPlugin, RopeBuffer, TextEditor};
//!
//! App::new()
//!     .add_plugins(DefaultPlugins)
//!     .add_plugins(InstancedTextPlugins)
//!     .add_plugins(InstancedTextEditPlugin)
//!     .add_systems(Startup, |mut commands: Commands| {
//!         commands.spawn((
//!             TextEditor,
//!             InstancedText::<RopeBuffer>::new(RopeBuffer::new("edit me")),
//!             TextFont::default(),
//!         ));
//!     })
//!     .run();
//! ```

pub mod apply;
pub mod commands;
pub mod editing;
pub mod history;
pub mod keyboard;
pub mod line_index;
pub mod plugin;
pub mod rewrite;
pub mod text;
pub mod text_state;
pub mod words;

pub use apply::EditorSystems;
pub use commands::{CodeEdit, CodeEditQueue, PendingPaste, TextSource};
pub use editing::EditOutcome;
pub use history::{EditHistory, EditKind, EditOperation, EditTransaction};
pub use keyboard::{key_to_code_edit, on_editor_keyboard, TabMovesFocus};
pub use line_index::{shift_line, LineShift};
pub use plugin::InstancedTextEditPlugin;
pub use rewrite::{AutoClose, AutoEdits, AutoIndentMode, PairAction};
pub use text::{map_char_offset, point_at_byte, ByteEdit, EditPoint, RopeBuffer, TextRevision};
pub use text_state::{is_auto_pair_neighbor, EditHistoryState, IndentConfig, OnEdit, TextEditor};

pub use bevy_instanced_text::{
    caret_overlay, copy_selection, selection_text, AnchorBias, AnchorId, AnchorSet, CharAnchor,
    CharOffset, Clipboard, CursorBlink, CursorSettings, CursorState, CursorStyle, SelectableText,
    Selection, SelectionCollection, SelectionHighlight, SelectionMode, SelectionState,
    TextCursorColor, TextEditQueue, TextSelectionColor, DEFAULT_SEMANTIC_ESCAPE_CHARS,
};

pub mod prelude {
    //! Common types for spawning editable text views.
    pub use crate::{
        AutoEdits, ByteEdit, CodeEdit, CodeEditQueue, EditHistoryState, EditKind, EditOperation,
        EditOutcome, EditPoint, EditTransaction, EditorSystems, IndentConfig,
        InstancedTextEditPlugin, OnEdit, RopeBuffer, TextEditor, TextSource,
    };
    pub use bevy_instanced_text::prelude::*;
}
