//! Language-server adapter for [`bevy_code_editor`] (design D14).
//!
//! [`bevy_lsp`] speaks the protocol; this crate connects it to editors.
//! Edits become `didChange`. Responses fill the editor's models:
//! `Diagnostics`, `InlineAnnotations` from inlay hints, `RangeHighlights`
//! from document highlights, `FoldRanges`, the completion menu, and the
//! hover, signature-help, code-action and rename popups. Workspace edits
//! are applied through the editor's edit queue.
//!
//! ```rust,no_run
//! use bevy::prelude::*;
//! use bevy_code_editor::prelude::*;
//!
//! App::new()
//!     .add_plugins(DefaultPlugins)
//!     .add_plugins(bevy_instanced_text::InstancedTextPlugins)
//!     .add_plugins(bevy_instanced_text_editor::InstancedTextEditPlugin)
//!     .add_plugins(bevy_tree_sitter::TreeSitterPlugin)
//!     .add_plugins(CodeEditorPlugins)
//!     .add_plugins((bevy_lsp::LspPlugin, bevy_code_editor_lsp::EditorLspPlugin))
//!     .run();
//! ```
//!
//! Attach an editor to a server's document with
//! [`attach_lsp`](lsp_ui::attach_lsp). The app spawns the server: this
//! crate has no process or file policy.

pub mod commands;
pub mod completion;
pub mod lsp_ui;
mod plugin;
pub mod settings;

pub use plugin::EditorLspPlugin;

/// The adapter's common types.
pub mod prelude {
    pub use crate::commands::*;
    pub use crate::completion::{CompletionFilter, CompletionMenu, WordCompletion};
    pub use crate::lsp_ui::prelude::*;
    pub use crate::settings::{LspConfig, Suggest};
    pub use crate::EditorLspPlugin;
}
