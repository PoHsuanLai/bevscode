//! Structured, named error types for `bevy_lsp` transport and protocol layers.

use std::fmt;

use crate::types::JsonRpcErrorCode;

/// Which standard stream of a spawned child server process was unexpectedly missing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StdioStream {
    Stdin,
    Stdout,
    Stderr,
}

impl fmt::Display for StdioStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Stdin => "stdin",
            Self::Stdout => "stdout",
            Self::Stderr => "stderr",
        };
        f.write_str(name)
    }
}

/// Errors produced when establishing an [`crate::LspTransport`] connection.
#[derive(Debug)]
pub enum LspTransportError {
    /// OS-level I/O failure (spawning child process, pipe setup, etc.).
    Io(std::io::Error),
    /// Child process spawned without an expected stdio pipe.
    MissingStdioStream(StdioStream),
    /// Browser WebSocket handshake/open failed.
    WebSocketOpen { url: String, message: String },
}

impl From<std::io::Error> for LspTransportError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

impl fmt::Display for LspTransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "transport I/O error: {err}"),
            Self::MissingStdioStream(stream) => {
                write!(f, "child process missing {stream} pipe")
            }
            Self::WebSocketOpen { url, message } => {
                write!(f, "failed to open WebSocket '{url}': {message}")
            }
        }
    }
}

impl std::error::Error for LspTransportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            _ => None,
        }
    }
}

/// Structured error returned by the LSP JSON-RPC protocol or `async_lsp` loop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LspProtocolError {
    /// Explicit JSON-RPC error response returned by the language server.
    Rpc {
        code: JsonRpcErrorCode,
        message: String,
        data: Option<serde_json::Value>,
    },
    /// Request was cancelled (by client or server).
    Cancelled,
    /// Transport channel closed before a reply arrived.
    ConnectionClosed,
    /// JSON serialization/deserialization error.
    Serialization(String),
    /// JSON-RPC framing or protocol violation.
    Protocol(String),
    /// Other backend error.
    Other(String),
}

impl LspProtocolError {
    /// Returns the JSON-RPC error code when the server sent an explicit error response.
    pub fn code(&self) -> Option<JsonRpcErrorCode> {
        match self {
            Self::Rpc { code, .. } => Some(*code),
            _ => None,
        }
    }

    /// Returns `true` if this error represents request cancellation or content invalidation.
    pub fn is_cancellation(&self) -> bool {
        match self {
            Self::Cancelled => true,
            Self::Rpc { code, .. } => code.is_cancellation(),
            _ => false,
        }
    }
}

impl From<async_lsp::Error> for LspProtocolError {
    fn from(err: async_lsp::Error) -> Self {
        match err {
            async_lsp::Error::Response(resp) => {
                let code = JsonRpcErrorCode::new(resp.code.0);
                if code == JsonRpcErrorCode::REQUEST_CANCELLED {
                    Self::Cancelled
                } else {
                    Self::Rpc {
                        code,
                        message: resp.message,
                        data: resp.data,
                    }
                }
            }
            async_lsp::Error::Eof | async_lsp::Error::Routing(_) => Self::ConnectionClosed,
            other => {
                let msg = other.to_string();
                if matches!(other, async_lsp::Error::Deserialize(_)) {
                    Self::Serialization(msg)
                } else if matches!(other, async_lsp::Error::Protocol(_)) {
                    Self::Protocol(msg)
                } else {
                    Self::Other(msg)
                }
            }
        }
    }
}

impl fmt::Display for LspProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rpc { code, message, .. } => write!(f, "JSON-RPC error ({code}): {message}"),
            Self::Cancelled => f.write_str("request cancelled"),
            Self::ConnectionClosed => f.write_str("LSP connection closed"),
            Self::Serialization(msg) => write!(f, "LSP serialization error: {msg}"),
            Self::Protocol(msg) => write!(f, "LSP protocol error: {msg}"),
            Self::Other(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for LspProtocolError {}

/// Why an [`crate::LspClient`] session terminated unexpectedly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LspCrashReason {
    /// Connecting the underlying transport failed.
    ConnectFailed { message: String },
    /// The JSON-RPC main loop exited with a protocol/I/O error.
    MainLoopFailed(LspProtocolError),
    /// The transport or server exited unexpectedly without shutting down.
    UnexpectedExit,
}

impl fmt::Display for LspCrashReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ConnectFailed { message } => write!(f, "transport connect failed: {message}"),
            Self::MainLoopFailed(err) => write!(f, "main loop exited unexpectedly: {err}"),
            Self::UnexpectedExit => f.write_str("language server exited unexpectedly"),
        }
    }
}

impl std::error::Error for LspCrashReason {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::MainLoopFailed(err) => Some(err),
            _ => None,
        }
    }
}
