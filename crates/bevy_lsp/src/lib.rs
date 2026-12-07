//! UI-agnostic Language Server Protocol transport for Bevy.
//!
//! Attach [`LspClient`] to a service entity (which automatically requires
//! [`LspServerCapabilities`] and [`LspRequestOrigins`]), and attach
//! [`LspDocument`] + [`LspDocumentOf`] to each document entity. [`LspPlugin`]
//! drains the async transport each frame, writing high-frequency feeds to
//! Bevy `Message` streams and triggering targeted responses and lifecycle events
//! as Bevy `EntityEvent`s.
//!
//! The [`pos`] module converts between `ropey` rope offsets and LSP
//! `Position` in UTF-8 / UTF-16 / UTF-32. This crate provides no UI.

pub mod capabilities;
pub mod client;
mod dispatch;
pub mod document;
pub mod error;
pub mod messages;
pub mod plugin;
pub mod pos;
pub mod prelude;
pub mod routing;
pub mod transport;
pub mod types;

#[cfg(all(not(target_arch = "wasm32"), any(test, feature = "test-support")))]
pub mod test_support;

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
#[cfg(not(target_arch = "wasm32"))]
pub use crate::transport::StdioTransport;
#[cfg(target_arch = "wasm32")]
pub use crate::transport::WebSocketTransport;
pub use crate::transport::{LspTransport, StderrTail, TransportHandle};
pub use crate::types::{
    ByteOffset, CharOffset, JsonRpcErrorCode, LspDocumentVersion, LspInboundRequestId,
    LspLanguageId, LspMethod, LspRequestId,
};

pub use ::lsp_types;
