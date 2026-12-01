//! Convenient re-exports for typical consumer use.

pub use crate::capabilities::ServerCapabilities;
pub use crate::client::LspClient;
pub use crate::document::LspDocument;
pub use crate::messages::*;
pub use crate::plugin::{LspPlugin, LspSystems};
pub use crate::pos::{
    lsp_position_to_rope_byte, lsp_position_to_rope_char, rope_byte_to_lsp_position,
    rope_char_to_lsp_position, rope_range_to_lsp_range, PositionEncoding,
};
pub use crate::routing::{LspAttachedDocuments, LspRequestOrigins, LspServiceRef};
