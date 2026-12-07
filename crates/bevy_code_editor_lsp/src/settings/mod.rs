//! Per-editor settings of the language-server parts: request timing and
//! the completion, hover, signature-help and inlay-hint behaviour.

mod lsp;
mod suggest;

pub use lsp::*;
pub use suggest::*;
