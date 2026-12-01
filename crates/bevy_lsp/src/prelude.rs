//! Convenient re-exports for typical consumer use.

pub use crate::capabilities::LspServerCapabilities;
pub use crate::client::LspClient;
pub use crate::document::LspDocument;
pub use crate::error::{LspCrashReason, LspProtocolError, LspTransportError, StdioStream};
pub use crate::messages::*;
pub use crate::plugin::{LspPlugin, LspSystems};
pub use crate::pos::{
    lsp_position_to_rope_byte, lsp_position_to_rope_char, rope_byte_to_lsp_position,
    rope_char_to_lsp_position, rope_range_to_lsp_range, PositionEncoding,
};
pub use crate::routing::{LspAttachedDocuments, LspDocumentOf, LspRequestOrigins};
pub use crate::types::{
    ByteOffset, CharOffset, JsonRpcErrorCode, LspDocumentVersion, LspInboundRequestId,
    LspLanguageId, LspMethod, LspRequestId,
};
