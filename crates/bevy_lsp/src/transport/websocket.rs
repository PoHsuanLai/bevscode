//! WebSocket transport for `wasm32` Bevy builds. Each message carries raw LSP
//! wire bytes; the host-side bridge pipes them verbatim to/from the server's
//! stdio.

use std::io;

use futures::io::{AsyncReadExt, ReadHalf, WriteHalf};
use futures::FutureExt;
use gloo_net::websocket::futures::WebSocket;

use super::{BoxedFuture, LspTransport, TransportHandle};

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
    type Connect = BoxedFuture<io::Result<(Self::Reader, Self::Writer, TransportHandle)>>;

    fn connect(self) -> Self::Connect {
        async move {
            let ws = WebSocket::open(&self.url).map_err(|err| io::Error::other(err.to_string()))?;
            let (reader, writer) = AsyncReadExt::split(ws);

            Ok((
                reader,
                writer,
                TransportHandle {
                    auxiliary_tasks: Vec::new(),
                    // Resolves immediately: `exited` is only awaited after `run_buffered` has
                    // consumed and dropped both halves (see `client/mod.rs`), which closes the
                    // socket via `WebSocket`'s `PinnedDrop`. If a half is ever kept alive past
                    // the main loop, this must become a real close signal, or the crash
                    // watchdog will fire while the socket is still open.
                    exited: futures::future::ready(()).boxed_local(),
                    client_process_id: None,
                },
            ))
        }
        .boxed_local()
    }
}
