//! LSP client transport over Bevy's `AsyncComputeTaskPool`, bridged into ECS
//! by [`crate::LspPlugin`].

mod router;

use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use async_lsp::concurrency::ConcurrencyLayer;
use async_lsp::panic::CatchUnwindLayer;
use async_lsp::tracing::TracingLayer;
use async_lsp::ServerSocket;
use bevy_ecs::lifecycle::HookContext;
use bevy_ecs::prelude::*;
use bevy_ecs::world::DeferredWorld;
use bevy_log::{debug, info, warn};
use bevy_tasks::{AsyncComputeTaskPool, Task};
use futures::channel::oneshot;
use futures::future::{abortable, AbortHandle, FutureExt, Shared};
use lsp_types::notification::{
    Exit as ExitNotif, Initialized as InitializedNotif, Notification as LspNotificationTrait,
};
use lsp_types::request::{
    Initialize as InitializeRequest, Request as LspRequestTrait, Shutdown as ShutdownRequest,
};
use lsp_types::*;
use tower::ServiceBuilder;

use router::build_router;
pub(crate) use router::{fulfill_slot, InboundReplySlots};

use crate::capabilities::ServerCapabilities as LspServerCapabilities;
use crate::dispatch::dispatch;
use crate::messages::{
    LspMessage, LspRequestFailed, LspResponse, LspServerCrashed, LspShutdownAck,
};
use crate::routing::LspRequestOrigins;
#[cfg(not(target_arch = "wasm32"))]
use crate::transport::StdioTransport;
use crate::transport::{LspTransport, MaybeSend};

/// Spawn on Bevy's compute pool: `spawn_local` on wasm32 (`!Send` handles),
/// thread-pooled `spawn` elsewhere.
fn spawn_task<Fut>(future: Fut) -> Task<()>
where
    Fut: Future<Output = ()> + MaybeSend + 'static,
{
    let pool = AsyncComputeTaskPool::get();
    #[cfg(not(target_arch = "wasm32"))]
    {
        pool.spawn(future)
    }
    #[cfg(target_arch = "wasm32")]
    {
        pool.spawn_local(future)
    }
}

pub(crate) type Tx = async_channel::Sender<LspResponse>;
pub(crate) type InflightAborts = Arc<Mutex<HashMap<u64, AbortHandle>>>;

#[derive(Component)]
#[require(LspServerCapabilities, LspRequestOrigins)]
#[component(on_remove = on_lsp_client_removed)]
pub struct LspClient {
    server: Option<ServerSocket>,
    response_tx: async_channel::Sender<LspResponse>,
    response_rx: async_channel::Receiver<LspResponse>,
    initialized: bool,
    init_started: bool,
    _tasks: Vec<Task<()>>,
    pre_init_queue: Vec<LspMessage>,
    shutting_down: Arc<AtomicBool>,
    next_inbound_request_id: Arc<AtomicU64>,
    inbound_slots: Arc<InboundReplySlots>,
    inflight_aborts: InflightAborts,
    connect_rx: Option<Shared<oneshot::Receiver<Option<u32>>>>,
}

fn on_lsp_client_removed(mut world: DeferredWorld, ctx: HookContext) {
    if let Some(client) = world.get_mut::<LspClient>(ctx.entity) {
        client.shutting_down.store(true, Ordering::Release);
        client.abort_all_inflight();
    }
}

impl Default for LspClient {
    fn default() -> Self {
        Self::new()
    }
}

impl LspClient {
    pub fn new() -> Self {
        let (response_tx, response_rx) = async_channel::unbounded();
        Self {
            server: None,
            response_tx,
            response_rx,
            initialized: false,
            init_started: false,
            _tasks: Vec::new(),
            pre_init_queue: Vec::new(),
            shutting_down: Arc::new(AtomicBool::new(false)),
            next_inbound_request_id: Arc::new(AtomicU64::new(1)),
            inbound_slots: Arc::new(InboundReplySlots::default()),
            inflight_aborts: Arc::new(Mutex::new(HashMap::new())),
            connect_rx: None,
        }
    }

    /// Convenience for [`Self::start_with`] with a [`StdioTransport`].
    /// Transport-side failures surface as [`LspServerCrashed`](crate::LspServerCrashed).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn start(&mut self, command: &str, args: &[&str]) {
        self.start_with(StdioTransport::new(command, args.iter().copied()));
    }

    /// Spawn the language server using `transport`. Transport-side failures
    /// surface as [`LspServerCrashed`](crate::LspServerCrashed).
    ///
    /// If already started, tears down the previous session cleanly before
    /// launching the new transport.
    pub fn start_with<T: LspTransport>(&mut self, transport: T) {
        // Retire any previous session without letting its exiting driver emit a spurious crash.
        self.shutting_down.store(true, Ordering::Release);
        self._tasks.clear();
        self.abort_all_inflight();
        self.pre_init_queue.clear();
        self.initialized = false;
        self.init_started = false;
        self.shutting_down = Arc::new(AtomicBool::new(false));
        // Fresh channel and inbound slots per session: detached tasks from the old session
        // keep the old (now unread) channel, so their late responses can't reach this one.
        let (response_tx, response_rx) = async_channel::unbounded();
        self.response_tx = response_tx;
        self.response_rx = response_rx;
        self.inbound_slots = Arc::new(InboundReplySlots::default());

        let bridge_tx = self.response_tx.clone();
        let next_id = self.next_inbound_request_id.clone();
        let slots = self.inbound_slots.clone();
        let (mainloop, server) = async_lsp::MainLoop::new_client(move |_server| {
            let router = build_router(bridge_tx.clone(), next_id.clone(), slots.clone());
            ServiceBuilder::new()
                .layer(TracingLayer::default())
                .layer(CatchUnwindLayer::default())
                .layer(ConcurrencyLayer::default())
                .service(router)
        });

        self.server = Some(server);

        let watchdog_tx = self.response_tx.clone();
        let watchdog_flag = self.shutting_down.clone();
        let (connect_tx, connect_rx) = oneshot::channel();
        self.connect_rx = Some(connect_rx.shared());

        info!("[LSP] start_with: scheduling driver task on AsyncComputeTaskPool");
        let driver = spawn_task(async move {
            info!("[LSP] driver task started; calling transport.connect()");
            let (reader, writer, handle) = match transport.connect().await {
                Ok(t) => {
                    info!("[LSP] transport.connect() succeeded");
                    t
                }
                Err(err) => {
                    warn!("[LSP] transport connect failed: {err}");
                    drop(connect_tx);
                    if !watchdog_flag.load(Ordering::Acquire) {
                        let _ = watchdog_tx.try_send(
                            LspServerCrashed {
                                entity: Entity::PLACEHOLDER,
                            }
                            .into(),
                        );
                    }
                    return;
                }
            };
            let pid = handle.client_process_id;
            let _ = connect_tx.send(pid);
            info!(
                "[LSP] transport pid={:?}; entering MainLoop::run_buffered",
                pid,
            );
            let _aux = handle.auxiliary_tasks;

            let outcome = mainloop.run_buffered(reader, writer).await;
            info!(
                "[LSP] MainLoop::run_buffered returned outcome={:?}",
                outcome.as_ref().map(|_| ()).map_err(|e| e.to_string())
            );
            handle.exited.await;
            info!("[LSP] transport handle exited");

            if !watchdog_flag.load(Ordering::Acquire) {
                if let Err(err) = outcome {
                    warn!("[LSP] main loop exited unexpectedly: {err}");
                } else {
                    warn!("[LSP] main loop exited unexpectedly");
                }
                let _ = watchdog_tx.try_send(
                    LspServerCrashed {
                        entity: Entity::PLACEHOLDER,
                    }
                    .into(),
                );
            }
        });

        self._tasks.push(driver);
    }

    pub fn started(&self) -> bool {
        self.server.is_some()
    }

    pub fn send(&mut self, message: LspMessage) {
        let Some(server) = self.server.clone() else {
            #[cfg(debug_assertions)]
            debug!("[LSP] send() called before start(); dropping message");
            return;
        };

        match message {
            LspMessage::Initialize {
                root_uri,
                capabilities,
            } => {
                self.start_initialize(server, root_uri, capabilities);
            }
            LspMessage::CancelRequest { id } => {
                if let Some(handle) = self.inflight_aborts.lock().unwrap().remove(&id) {
                    handle.abort();
                }
                self.pre_init_queue.retain(|m| m.request_id() != Some(id));
            }
            LspMessage::Shutdown => self.shutdown(),
            LspMessage::Exit => {
                // `shutdown()` already sends `exit`; don't send it twice.
                let already_exiting = self.shutting_down.swap(true, Ordering::AcqRel);
                self.initialized = false;
                self.pre_init_queue.clear();
                self.abort_all_inflight();
                if !already_exiting {
                    fire::<ExitNotif>(&server, ());
                }
            }
            other if !self.initialized => {
                self.pre_init_queue.push(other);
            }
            other => dispatch(
                &server,
                &self.response_tx,
                &self.inbound_slots,
                &self.inflight_aborts,
                other,
            ),
        }
    }

    fn start_initialize(
        &mut self,
        server: ServerSocket,
        root_uri: Url,
        capabilities: Box<ClientCapabilities>,
    ) {
        if self.init_started {
            debug!("[LSP] ignoring duplicate Initialize request");
            return;
        }
        self.init_started = true;

        let tx = self.response_tx.clone();
        // Shared (clonable) so a retry after InitFailed/Crashed can await the same connect result.
        let connect_rx = self.connect_rx.clone();
        spawn_task(async move {
            // Wait for transport.connect() so process_id is populated before initialize.
            let pid = match connect_rx {
                Some(rx) => match rx.await {
                    Ok(pid) => pid,
                    Err(_) => return,
                },
                None => return,
            };
            #[allow(deprecated)]
            let params = InitializeParams {
                process_id: pid,
                root_uri: Some(root_uri),
                capabilities: *capabilities,
                client_info: Some(ClientInfo {
                    name: "bevy_lsp".into(),
                    version: Some(env!("CARGO_PKG_VERSION").into()),
                }),
                ..InitializeParams::default()
            };
            info!("[LSP] sending initialize request");
            match server.request::<InitializeRequest>(params).await {
                Ok(result) => {
                    info!("[LSP] initialize response received");
                    if let Err(err) = server.notify::<InitializedNotif>(InitializedParams {}) {
                        warn!("[LSP] initialized notify failed: {err}");
                    }
                    emit(
                        &tx,
                        LspResponse::Initialized {
                            capabilities: Box::new(result.capabilities),
                        },
                    );
                }
                Err(err) => {
                    warn!("[LSP] {} failed: {err}", InitializeRequest::METHOD);
                    emit(
                        &tx,
                        LspResponse::InitFailed {
                            message: err.to_string(),
                        },
                    );
                }
            }
        })
        .detach();
    }

    pub(crate) fn try_recv(&self) -> Option<LspResponse> {
        self.response_rx.try_recv().ok()
    }

    pub(crate) fn complete_initialize(&mut self) {
        // A late `Initialized` from an init that raced with shutdown must not revive the client.
        if self.is_shutting_down() {
            return;
        }
        self.initialized = true;
        for msg in std::mem::take(&mut self.pre_init_queue) {
            self.send(msg);
        }
    }

    pub(crate) fn fail_initialize(&mut self) {
        self.initialized = false;
        self.init_started = false;
        self.pre_init_queue.clear();
    }

    pub(crate) fn on_crashed(&mut self) {
        self.initialized = false;
        self.init_started = false;
        self.pre_init_queue.clear();
        self.abort_all_inflight();
    }

    pub fn is_ready(&self) -> bool {
        self.initialized
    }

    /// Initiate a spec-ordered LSP shutdown: awaits the `shutdown` response,
    /// emits [`LspShutdownAck`](crate::LspShutdownAck), and then sends `exit`.
    pub fn shutdown(&mut self) {
        let Some(server) = self.server.clone() else {
            return;
        };
        if self.shutting_down.swap(true, Ordering::AcqRel) {
            return;
        }
        self.initialized = false;
        self.pre_init_queue.clear();
        self.abort_all_inflight();
        let tx = self.response_tx.clone();
        spawn_task(async move {
            match server.request::<ShutdownRequest>(()).await {
                Ok(()) => emit(
                    &tx,
                    LspShutdownAck {
                        entity: Entity::PLACEHOLDER,
                    }
                    .into(),
                ),
                Err(err) => warn!("[LSP] {} failed: {err}", ShutdownRequest::METHOD),
            }
            if let Err(err) = server.notify::<ExitNotif>(()) {
                warn!("[LSP] {} failed: {err}", ExitNotif::METHOD);
            }
        })
        .detach();
    }

    pub fn is_shutting_down(&self) -> bool {
        self.shutting_down.load(Ordering::Acquire)
    }

    fn abort_all_inflight(&self) {
        let mut guard = self.inflight_aborts.lock().unwrap();
        for (_, handle) in guard.drain() {
            handle.abort();
        }
    }
}

pub(crate) fn spawn_request<R>(
    server: &ServerSocket,
    tx: &Tx,
    aborts: &InflightAborts,
    id: Option<u64>,
    params: R::Params,
    map: impl FnOnce(R::Result, &Tx) + MaybeSend + 'static,
) where
    R: LspRequestTrait + 'static,
    R::Params: MaybeSend + 'static,
    R::Result: MaybeSend + 'static,
{
    let server = server.clone();
    let tx = tx.clone();
    let aborts_ref = aborts.clone();
    let (fut, handle) = abortable(async move {
        let res = server.request::<R>(params).await;
        if let Some(id) = id {
            aborts_ref.lock().unwrap().remove(&id);
        }
        match res {
            Ok(result) => map(result, &tx),
            Err(err) => {
                let code = error_code(&err);
                log_request_error::<R>(&err);
                if let Some(id) = id {
                    emit(
                        &tx,
                        LspRequestFailed {
                            entity: Entity::PLACEHOLDER,
                            id,
                            method: R::METHOD,
                            code,
                            message: err.to_string(),
                        }
                        .into(),
                    );
                }
            }
        }
    });
    if let Some(id) = id {
        if let Some(prev) = aborts.lock().unwrap().insert(id, handle) {
            prev.abort();
        }
    }
    spawn_task(async move {
        let _ = fut.await;
    })
    .detach();
}

fn error_code(err: &async_lsp::Error) -> Option<i32> {
    match err {
        async_lsp::Error::Response(resp) => Some(resp.code.0),
        _ => None,
    }
}

fn log_request_error<R: LspRequestTrait>(err: &async_lsp::Error) {
    use async_lsp::{Error, ErrorCode};
    if let Error::Response(resp) = err {
        if resp.code == ErrorCode::CONTENT_MODIFIED || resp.code == ErrorCode::REQUEST_CANCELLED {
            debug!("[LSP] {} cancelled by server: {err}", R::METHOD);
            return;
        }
    }
    warn!("[LSP] {} failed: {err}", R::METHOD);
}

pub(crate) fn fire<N>(server: &ServerSocket, params: N::Params)
where
    N: LspNotificationTrait + 'static,
    N::Params: Send + 'static,
{
    if let Err(err) = server.notify::<N>(params) {
        warn!("[LSP] {} failed: {err}", N::METHOD);
    }
}

#[inline]
pub(crate) fn emit(tx: &Tx, r: LspResponse) {
    let _ = tx.try_send(r);
}

pub(crate) fn text_pos(uri: Url, position: Position) -> TextDocumentPositionParams {
    TextDocumentPositionParams {
        text_document: TextDocumentIdentifier { uri },
        position,
    }
}
