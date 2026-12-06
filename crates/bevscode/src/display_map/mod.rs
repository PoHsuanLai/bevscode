//! Display map — wires the editor's fold / syntax / wrap state into the
//! engine's per-frame layout system via plain-data Components.
//!
//! Layout itself is `bevy_instanced_text`'s `produce_layouts`, which folds and
//! wraps into a `DisplayLayout`. This module's [`DisplayMapPlugin`] inserts
//! the engine's `HiddenLines` / `LineStyles` / `TextWrap` Components on each
//! `CodeEditor` entity and refreshes them from `FoldState`, the per-entity
//! `EditorSyntaxState`, `Wrapping`, etc. via producer systems in
//! [`plugin::LayoutSyncSet`]. Everything that needs to know where a line
//! was drawn reads the `DisplayLayout`, not `FoldState`.
//! The engine's `produce_layouts` reads those Components on each layout pass.
//!
//! Cursor/selection systems map buffer positions to display rows via
//! `DisplayLayout::buffer_to_display`, which scans the visible window's
//! rows directly — there is no separate transform-stack abstraction.

pub mod plugin;
pub mod styling;

#[cfg(test)]
mod plugin_tests;

pub use plugin::{DisplayMapPlugin, LayoutSyncSet};
