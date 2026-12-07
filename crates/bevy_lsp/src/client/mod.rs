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
use futures::future::{abortable, AbortHandle, Shared};
use futures::FutureExt;
use lsp_types::notification::{
    Exit as ExitNotif, Initialized as InitializedNotif, Notification as LspNotificationTrait,
};
use lsp_types::request::{
    Initialize as InitializeRequest, Request as LspRequestTrait, Shutdown as ShutdownRequest,
};
use lsp_types::*;
use tower::ServiceBuilder;

use router::build_router;
pub(crate) use router::{lock_unpoisoned, InboundReply, InboundReplySlots};

use crate::capabilities::LspServerCapabilities;
use crate::dispatch::dispatch;
use crate::error::{LspCrashReason, LspProtocolError};
use crate::messages::{
    LspOutbound, LspRequestFailed, LspResponse, LspServerCrashed, LspServerShutdown,
};
use crate::routing::LspRequestOrigins;
#[cfg(not(target_arch = "wasm32"))]
use crate::transport::StdioTransport;
use crate::transport::{LspTransport, MaybeSend};
use crate::types::{LspMethod, LspRequestId};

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
pub(crate) type InflightAborts = Arc<Mutex<HashMap<LspRequestId, AbortHandle>>>;

#[derive(Default)]
enum ClientState {
    #[default]
    Unstarted,
    Running(RunningSession),
}

struct RunningSession {
    server: ServerSocket,
    phase: SessionPhase,
    /// Shared across retryable `initialize` attempts after an `InitFailed`.
    connect_pid: Shared<oneshot::Receiver<Option<u32>>>,
    shutting_down: Arc<AtomicBool>,
    _driver: Task<()>,
}

enum SessionPhase {
    AwaitingInit { pre_init_queue: Vec<LspOutbound> },
    Initializing { pre_init_queue: Vec<LspOutbound> },
    Ready,
    Stopped,
}

impl SessionPhase {
    fn pre_init_queue_mut(&mut self) -> Option<&mut Vec<LspOutbound>> {
        match self {
            Self::AwaitingInit { pre_init_queue } | Self::Initializing { pre_init_queue } => {
                Some(pre_init_queue)
            }
            Self::Ready | Self::Stopped => None,
        }
    }
}

#[derive(Component)]
#[require(LspServerCapabilities, LspRequestOrigins)]
#[component(on_remove = on_lsp_client_removed)]
pub struct LspClient {
    state: ClientState,
    response_tx: async_channel::Sender<LspResponse>,
    response_rx: async_channel::Receiver<LspResponse>,
    next_inbound_request_id: Arc<AtomicU64>,
    inbound_slots: Arc<InboundReplySlots>,
    inflight_aborts: InflightAborts,
}

fn on_lsp_client_removed(mut world: DeferredWorld, ctx: HookContext) {
    if let Some(mut client) = world.get_mut::<LspClient>(ctx.entity) {
        client.teardown_running();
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
            state: ClientState::Unstarted,
            response_tx,
            response_rx,
            next_inbound_request_id: Arc::new(AtomicU64::new(1)),
            inbound_slots: Arc::new(InboundReplySlots::default()),
            inflight_aborts: Arc::new(Mutex::new(HashMap::new())),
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
        self.teardown_running();
        while self.response_rx.try_recv().is_ok() {}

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

        let watchdog_tx = self.response_tx.clone();
        let shutting_down = Arc::new(AtomicBool::new(false));
        let watchdog_flag = shutting_down.clone();
        let (connect_tx, connect_rx) = oneshot::channel();
        let connect_pid = connect_rx.shared();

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
                                reason: LspCrashReason::ConnectFailed {
                                    message: err.to_string(),
                                },
                                stderr: Vec::new(),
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
            let stderr = handle.stderr;

            let outcome = mainloop.run_buffered(reader, writer).await;
            info!(
                "[LSP] MainLoop::run_buffered returned outcome={:?}",
                outcome.as_ref().map(|_| ()).map_err(|e| e.to_string())
            );
            handle.exited.await;
            info!("[LSP] transport handle exited");

            if !watchdog_flag.load(Ordering::Acquire) {
                let reason = match outcome {
                    Err(err) => {
                        warn!("[LSP] main loop exited unexpectedly: {err}");
                        LspCrashReason::MainLoopFailed(err.into())
                    }
                    Ok(()) => {
                        warn!("[LSP] main loop exited unexpectedly");
                        LspCrashReason::UnexpectedExit
                    }
                };
                let _ = watchdog_tx.try_send(
                    LspServerCrashed {
                        entity: Entity::PLACEHOLDER,
                        reason,
                        stderr: stderr.map(|tail| tail.lines()).unwrap_or_default(),
                    }
                    .into(),
                );
            }
        });

        self.state = ClientState::Running(RunningSession {
            server,
            phase: SessionPhase::AwaitingInit {
                pre_init_queue: Vec::new(),
            },
            connect_pid,
            shutting_down,
            _driver: driver,
        });
    }

    pub fn is_started(&self) -> bool {
        matches!(self.state, ClientState::Running(_))
    }

    pub fn is_ready(&self) -> bool {
        matches!(
            self.state,
            ClientState::Running(RunningSession {
                phase: SessionPhase::Ready,
                ..
            })
        )
    }

    pub fn is_shutting_down(&self) -> bool {
        matches!(
            &self.state,
            ClientState::Running(session) if session.shutting_down.load(Ordering::Acquire)
        )
    }

    pub fn send(&mut self, outbound: LspOutbound) {
        match outbound {
            LspOutbound::Initialize {
                root_uri,
                capabilities,
            } => self.start_initialize(root_uri, capabilities),
            LspOutbound::CancelRequest { id } => {
                if let Some(handle) = lock_unpoisoned(&self.inflight_aborts).remove(&id) {
                    handle.abort();
                }
                if let ClientState::Running(session) = &mut self.state {
                    if let Some(queue) = session.phase.pre_init_queue_mut() {
                        queue.retain(|m| m.request_id() != Some(id));
                    }
                }
            }
            LspOutbound::Shutdown => self.shutdown(),
            LspOutbound::Exit => {
                self.abort_all_inflight();
                if let ClientState::Running(session) = &mut self.state {
                    session.shutting_down.store(true, Ordering::Release);
                    session.phase = SessionPhase::Stopped;
                    fire::<ExitNotif>(&session.server, ());
                }
            }
            other => {
                let ClientState::Running(session) = &mut self.state else {
                    #[cfg(debug_assertions)]
                    debug!("[LSP] send() called before start(); dropping message");
                    return;
                };
                match &mut session.phase {
                    SessionPhase::AwaitingInit { pre_init_queue }
                    | SessionPhase::Initializing { pre_init_queue } => {
                        pre_init_queue.push(other);
                    }
                    SessionPhase::Ready => dispatch(
                        &session.server,
                        &self.response_tx,
                        &self.inbound_slots,
                        &self.inflight_aborts,
                        other,
                    ),
                    SessionPhase::Stopped => {
                        #[cfg(debug_assertions)]
                        debug!("[LSP] send() called on stopped session; dropping message");
                    }
                }
            }
        }
    }

    fn start_initialize(&mut self, root_uri: Url, capabilities: Box<ClientCapabilities>) {
        let ClientState::Running(session) = &mut self.state else {
            #[cfg(debug_assertions)]
            debug!("[LSP] Initialize ignored before start()");
            return;
        };

        let pre_init_queue = match &mut session.phase {
            SessionPhase::AwaitingInit { pre_init_queue } => std::mem::take(pre_init_queue),
            SessionPhase::Initializing { .. } | SessionPhase::Ready | SessionPhase::Stopped => {
                debug!("[LSP] ignoring duplicate Initialize request");
                return;
            }
        };
        session.phase = SessionPhase::Initializing { pre_init_queue };

        let server = session.server.clone();
        let tx = self.response_tx.clone();
        let connect_pid = session.connect_pid.clone();

        spawn_task(async move {
            // Wait for transport.connect() so process_id is populated before initialize.
            let Ok(pid) = connect_pid.await else {
                return;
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
                    emit(&tx, LspResponse::InitFailed { error: err.into() });
                }
            }
        })
        .detach();
    }

    /// Ages pending inbound server requests; call once per frame.
    pub(crate) fn reap_stale_inbound(&self) {
        self.inbound_slots.reap_stale();
    }

    pub(crate) fn try_recv(&self) -> Option<LspResponse> {
        self.response_rx.try_recv().ok()
    }

    pub(crate) fn complete_initialize(&mut self) {
        let queued = match &mut self.state {
            ClientState::Running(session) => match &mut session.phase {
                SessionPhase::Initializing { pre_init_queue }
                | SessionPhase::AwaitingInit { pre_init_queue } => {
                    let q = std::mem::take(pre_init_queue);
                    session.phase = SessionPhase::Ready;
                    q
                }
                SessionPhase::Ready | SessionPhase::Stopped => Vec::new(),
            },
            ClientState::Unstarted => Vec::new(),
        };
        for msg in queued {
            self.send(msg);
        }
    }

    pub(crate) fn fail_initialize(&mut self) {
        if let ClientState::Running(session) = &mut self.state {
            if matches!(session.phase, SessionPhase::Initializing { .. }) {
                session.phase = SessionPhase::AwaitingInit {
                    pre_init_queue: Vec::new(),
                };
            }
        }
    }

    pub(crate) fn on_crashed(&mut self) {
        self.abort_all_inflight();
        if let ClientState::Running(session) = &mut self.state {
            session.phase = SessionPhase::Stopped;
        }
    }

    /// Initiate a spec-ordered LSP shutdown: awaits the `shutdown` response,
    /// emits [`LspServerShutdown`](crate::LspServerShutdown), and then sends `exit`.
    pub fn shutdown(&mut self) {
        let ClientState::Running(session) = &mut self.state else {
            return;
        };
        if session.shutting_down.swap(true, Ordering::AcqRel) {
            return;
        }
        session.phase = SessionPhase::Stopped;
        let server = session.server.clone();
        self.abort_all_inflight();

        let tx = self.response_tx.clone();
        spawn_task(async move {
            match server.request::<ShutdownRequest>(()).await {
                Ok(()) => emit(
                    &tx,
                    LspServerShutdown {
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

    fn teardown_running(&mut self) {
        if let ClientState::Running(session) =
            std::mem::replace(&mut self.state, ClientState::Unstarted)
        {
            session.shutting_down.store(true, Ordering::Release);
            drop(session._driver);
        }
        self.abort_all_inflight();
    }

    fn abort_all_inflight(&self) {
        let mut guard = lock_unpoisoned(&self.inflight_aborts);
        for (_, handle) in guard.drain() {
            handle.abort();
        }
    }
}

pub(crate) fn spawn_request<R>(
    server: &ServerSocket,
    tx: &Tx,
    aborts: &InflightAborts,
    id: LspRequestId,
    method: LspMethod,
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
        lock_unpoisoned(&aborts_ref).remove(&id);
        match res {
            Ok(result) => map(result, &tx),
            Err(err) => {
                let error = LspProtocolError::from(err);
                if error.is_cancellation() {
                    debug!("[LSP] {method} cancelled by server: {error}");
                } else {
                    warn!("[LSP] {method} failed: {error}");
                }
                emit(
                    &tx,
                    LspRequestFailed {
                        entity: Entity::PLACEHOLDER,
                        id,
                        method,
                        error,
                    }
                    .into(),
                );
            }
        }
    });
    if let Some(prev) = lock_unpoisoned(aborts).insert(id, handle) {
        prev.abort();
    }
    spawn_task(async move {
        let _ = fut.await;
    })
    .detach();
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
