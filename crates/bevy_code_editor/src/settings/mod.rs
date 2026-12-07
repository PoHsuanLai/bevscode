//! Per-editor settings Components for the code editor.
//!
//! All settings are `Component`s cascaded onto every `CodeEditor` entity
//! via `#[require]`, so each editor in a multi-editor app carries its own
//! independent copy. Override any subset at spawn time:
//!
//! ```rust,ignore
//! commands.spawn((
//!     CodeEditor,
//!     Folding { show_controls: ShowFoldingControls::Always, ..default() },
//!     Indentation { insert_spaces: false, tab_size: 2, ..default() },
//! ));
//! ```
//!
//! Or mutate at runtime via `Query<&mut Folding, With<CodeEditor>>`.
//!
//! Field names follow Monaco's `IEditorOptions` for parity.

mod appearance;
mod auto_edit;
mod cursor;
mod folding;
mod guides;
mod misc;
mod render_settings;
mod rulers;
mod scroll;
mod selection_config;
mod syntax;
mod ui;
mod views;

#[cfg(feature = "lsp")]
mod lsp;
#[cfg(feature = "lsp")]
mod suggest;

/// Moved to [`crate::diagnostics`]; kept here for the old path.
pub use crate::diagnostics::DiagnosticColors;
pub use appearance::*;
pub use auto_edit::*;
pub use cursor::*;
pub use folding::*;
pub use guides::*;
pub use misc::*;
pub use render_settings::*;
pub use rulers::*;
pub use scroll::*;
pub use selection_config::*;
pub use syntax::*;
pub use ui::*;
pub use views::*;

#[cfg(feature = "lsp")]
pub use lsp::*;
#[cfg(feature = "lsp")]
pub use suggest::*;
