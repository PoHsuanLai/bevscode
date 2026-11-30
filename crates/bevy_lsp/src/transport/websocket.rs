//! WebSocket transport for `wasm32` Bevy builds. Each message carries raw LSP
//! wire bytes; the host-side bridge pipes them verbatim to/from the server's
//! stdio.

use std::collections::VecDeque;
use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

use bevy_log::warn;
use futures::channel::oneshot;
use futures::io::{AsyncRead, AsyncWrite};
use futures::stream::StreamExt;
use futures::FutureExt;
use futures::SinkExt;
use gloo_net::websocket::futures::WebSocket;
use gloo_net::websocket::Message;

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
    type Reader = WsReader;
    type Writer = WsWriter;
    type Connect = BoxedFuture<io::Result<(Self::Reader, Self::Writer, TransportHandle)>>;

    fn connect(self) -> Self::Connect {
        async move {
            let ws = WebSocket::open(&self.url)
                .map_err(|err| io::Error::other(err.to_string()))?;

            let (sink, stream) = ws.split();

            let buffer = Arc::new(Mutex::new(SharedReadBuffer::default()));
            let (exit_tx, exit_rx) = oneshot::channel::<()>();
            let exit_tx = Arc::new(Mutex::new(Some(exit_tx)));
            let (write_tx, write_rx) = async_channel::unbounded::<WsWriteOp>();

            let reader = WsReader {
                buffer: buffer.clone(),
            };
            let writer = WsWriter {
                tx: write_tx,
                pending_flush: None,
                pending_close: None,
            };

            wasm_bindgen_futures::spawn_local({
                let buffer = buffer.clone();
                let exit_tx = exit_tx.clone();
                async move {
                    let mut stream = stream;
                    while let Some(msg) = stream.next().await {
                        match msg {
                            Ok(Message::Bytes(bytes)) => buffer.lock().unwrap().push(bytes),
                            Ok(Message::Text(text)) => {
                                buffer.lock().unwrap().push(text.into_bytes())
                            }
                            Err(err) => {
                                warn!("[LSP] websocket recv error: {err}");
                                break;
                            }
                        }
                    }
                    buffer.lock().unwrap().close();
                    if let Some(tx) = exit_tx.lock().unwrap().take() {
                        let _ = tx.send(());
                    }
                }
            });

            // Single serialized writer task prevents overlapping Mutex contention
            // and guarantees WebSocket frame ordering.
            wasm_bindgen_futures::spawn_local(async move {
                let mut sink = sink;
                let mut closed = false;
                while let Ok(op) = write_rx.recv().await {
                    match op {
                        WsWriteOp::Bytes(bytes) => {
                            if let Err(err) = sink.send(Message::Bytes(bytes)).await {
                                warn!("[LSP] websocket send error: {err}");
                                break;
                            }
                        }
                        WsWriteOp::Flush(ack) => {
                            let res = sink
                                .flush()
                                .await
                                .map_err(|err| io::Error::new(io::ErrorKind::BrokenPipe, err.to_string()));
                            let _ = ack.send(res);
                        }
                        WsWriteOp::Close(ack) => {
                            let res = sink
                                .close()
                                .await
                                .map_err(|err| io::Error::new(io::ErrorKind::BrokenPipe, err.to_string()));
                            let _ = ack.send(res);
                            closed = true;
                            break;
                        }
                    }
                }
                if !closed {
                    let _ = sink.close().await;
                }
            });

            let exited = async move {
                let _ = exit_rx.await;
            }
            .boxed_local();

            Ok((
                reader,
                writer,
                TransportHandle {
                    auxiliary_tasks: Vec::new(),
                    exited,
                    client_process_id: None,
                },
            ))
        }
        .boxed_local()
    }
}

#[derive(Default)]
pub(crate) struct SharedReadBuffer {
    queue: VecDeque<u8>,
    closed: bool,
    waker: Option<Waker>,
}

impl SharedReadBuffer {
    pub(crate) fn push(&mut self, bytes: Vec<u8>) {
        self.queue.extend(bytes);
        if let Some(w) = self.waker.take() {
            w.wake();
        }
    }

    pub(crate) fn close(&mut self) {
        self.closed = true;
        if let Some(w) = self.waker.take() {
            w.wake();
        }
    }
}

pub struct WsReader {
    buffer: Arc<Mutex<SharedReadBuffer>>,
}

impl WsReader {
    #[cfg(test)]
    pub(crate) fn from_buffer(buffer: Arc<Mutex<SharedReadBuffer>>) -> Self {
        Self { buffer }
    }
}

impl AsyncRead for WsReader {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        out: &mut [u8],
    ) -> Poll<io::Result<usize>> {
        let mut guard = self.buffer.lock().unwrap();
        if guard.queue.is_empty() {
            if guard.closed {
                return Poll::Ready(Ok(0));
            }
            guard.waker = Some(cx.waker().clone());
            return Poll::Pending;
        }
        let (first, second) = guard.queue.as_slices();
        let n1 = first.len().min(out.len());
        out[..n1].copy_from_slice(&first[..n1]);
        let n2 = second.len().min(out.len() - n1);
        if n2 > 0 {
            out[n1..n1 + n2].copy_from_slice(&second[..n2]);
        }
        let n = n1 + n2;
        guard.queue.drain(..n);
        Poll::Ready(Ok(n))
    }
}

enum WsWriteOp {
    Bytes(Vec<u8>),
    Flush(oneshot::Sender<io::Result<()>>),
    Close(oneshot::Sender<io::Result<()>>),
}

pub struct WsWriter {
    tx: async_channel::Sender<WsWriteOp>,
    pending_flush: Option<oneshot::Receiver<io::Result<()>>>,
    pending_close: Option<oneshot::Receiver<io::Result<()>>>,
}

fn poll_ack_slot(
    slot: &mut Option<oneshot::Receiver<io::Result<()>>>,
    tx: &async_channel::Sender<WsWriteOp>,
    cx: &mut Context<'_>,
    make_op: impl FnOnce(oneshot::Sender<io::Result<()>>) -> WsWriteOp,
) -> Poll<io::Result<()>> {
    if slot.is_none() {
        let (ack_tx, ack_rx) = oneshot::channel();
        if tx.try_send(make_op(ack_tx)).is_err() {
            return Poll::Ready(Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "websocket writer closed",
            )));
        }
        *slot = Some(ack_rx);
    }
    let rx = slot.as_mut().unwrap();
    match rx.poll_unpin(cx) {
        Poll::Pending => Poll::Pending,
        Poll::Ready(Ok(res)) => {
            *slot = None;
            Poll::Ready(res)
        }
        Poll::Ready(Err(_)) => {
            *slot = None;
            Poll::Ready(Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "websocket writer dropped",
            )))
        }
    }
}

impl AsyncWrite for WsWriter {
    fn poll_write(
        self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let len = buf.len();
        self.tx
            .try_send(WsWriteOp::Bytes(buf.to_vec()))
            .map(|()| Poll::Ready(Ok(len)))
            .unwrap_or_else(|_| {
                Poll::Ready(Err(io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    "websocket writer closed",
                )))
            })
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let tx = self.tx.clone();
        poll_ack_slot(&mut self.pending_flush, &tx, cx, WsWriteOp::Flush)
    }

    fn poll_close(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let tx = self.tx.clone();
        poll_ack_slot(&mut self.pending_close, &tx, cx, WsWriteOp::Close)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::io::AsyncReadExt;
    use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    async fn ws_reader_round_trips_pushed_bytes() {
        let buffer = Arc::new(Mutex::new(SharedReadBuffer::default()));
        buffer.lock().unwrap().push(b"Conte".to_vec());
        buffer
            .lock()
            .unwrap()
            .push(b"nt-Length: 2\r\n\r\nok".to_vec());
        buffer.lock().unwrap().close();

        let mut reader = WsReader::from_buffer(buffer);
        let mut out = Vec::new();
        reader.read_to_end(&mut out).await.expect("read failed");

        assert_eq!(out, b"Content-Length: 2\r\n\r\nok");
    }

    #[wasm_bindgen_test]
    async fn ws_reader_terminates_on_close() {
        let buffer = Arc::new(Mutex::new(SharedReadBuffer::default()));
        buffer.lock().unwrap().push(b"hi".to_vec());
        buffer.lock().unwrap().close();

        let mut reader = WsReader::from_buffer(buffer);
        let mut out = Vec::new();
        reader.read_to_end(&mut out).await.expect("read failed");
        assert_eq!(out, b"hi");
    }
}
