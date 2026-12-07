//! WebSocket transport for `wasm32` Bevy builds. Each message carries raw LSP
//! wire bytes; the host-side bridge pipes them verbatim to/from the server's
//! stdio.

use futures::io::{AsyncReadExt, ReadHalf, WriteHalf};
use futures::FutureExt;
use gloo_net::websocket::futures::WebSocket;

use super::{BoxedFuture, LspTransport, TransportHandle};
use crate::error::LspTransportError;

pub struct WebSocketTransport {
    url: String,
}

impl WebSocketTransport {
    pub fn new(url: impl Into<String>) -> Self {
        Self { url: url.into() }
    }
}

impl LspTransport for WebSocketTransport {
    type Reader = ReadHalf<WebSocket>;
    type Writer = WriteHalf<WebSocket>;
    type Connect =
        BoxedFuture<Result<(Self::Reader, Self::Writer, TransportHandle), LspTransportError>>;

    fn connect(self) -> Self::Connect {
        async move {
            let ws =
                WebSocket::open(&self.url).map_err(|err| LspTransportError::WebSocketOpen {
                    url: self.url,
                    message: err.to_string(),
                })?;
            let (reader, writer) = AsyncReadExt::split(ws);

            Ok((
                reader,
                writer,
                TransportHandle {
                    auxiliary_tasks: Vec::new(),
                    // Dropping both halves invokes `WebSocket`'s `PinnedDrop`, closing the socket.
                    // Resolves immediately: `exited` is only awaited after `run_buffered` has
                    // consumed and dropped both halves (see `client/mod.rs`), which closes the
                    // socket via `WebSocket`'s `PinnedDrop`. If a half is ever kept alive past
                    // the main loop, this must become a real close signal, or the crash
                    // watchdog will fire while the socket is still open.
                    exited: futures::future::ready(()).boxed_local(),
                    client_process_id: None,
                    stderr: None,
                },
            ))
        }
        .boxed_local()
    }
}
