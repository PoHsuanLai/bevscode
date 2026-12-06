//! Observers for the editor commands in [`super::commands`] (multi-cursor,
//! folding, goto-line, LSP requests).

pub mod folding;
pub mod goto_line;
#[cfg(feature = "lsp")]
pub mod lsp;
pub mod multi_cursor;

#[cfg(feature = "lsp")]
pub mod lsp_followup;
