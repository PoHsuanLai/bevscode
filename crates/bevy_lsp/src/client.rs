//! LSP client transport over Bevy's `AsyncComputeTaskPool`, with an
//! async-channel bridge into ECS via [`LspClient::try_recv`].

use std::collections::HashMap;
use std::future::Future;
use std::ops::ControlFlow;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use async_lsp::concurrency::ConcurrencyLayer;
use async_lsp::panic::CatchUnwindLayer;
use async_lsp::router::Router;
use async_lsp::tracing::TracingLayer;
use async_lsp::{ResponseError, ServerSocket};
use bevy_ecs::lifecycle::HookContext;
use bevy_ecs::prelude::*;
use bevy_ecs::world::DeferredWorld;
use bevy_log::{debug, info, warn};
use bevy_tasks::{AsyncComputeTaskPool, Task};
use futures::channel::oneshot;
use futures::future::{abortable, AbortHandle};
use lsp_types::notification::{
    Exit as ExitNotif, Initialized as InitializedNotif, LogMessage, LogTrace,
    Notification as LspNotificationTrait, Progress, PublishDiagnostics, ShowMessage,
    TelemetryEvent,
};
use lsp_types::request::{
    ApplyWorkspaceEdit, CodeLensRefresh, Initialize as InitializeRequest, InlayHintRefreshRequest,
    RegisterCapability, Request as LspRequestTrait, SemanticTokensRefresh, ShowDocument,
    ShowMessageRequest, Shutdown as ShutdownRequest, UnregisterCapability, WorkDoneProgressCreate,
    WorkspaceConfiguration, WorkspaceDiagnosticRefresh, WorkspaceFoldersRequest,
};
use lsp_types::*;
use tower::ServiceBuilder;

use super::messages::{LspMessage, LspResponse};
use crate::capabilities::ServerCapabilities as LspServerCapabilities;
use crate::dispatch::dispatch;
use crate::origins::LspRequestOrigins;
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

pub(crate) type ReplySlots<R> = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<R, ResponseError>>>>>;
pub(crate) type InflightAborts = Arc<Mutex<HashMap<u64, AbortHandle>>>;

#[derive(Default)]
pub(crate) struct InboundReplySlots {
    pub(crate) configuration: ReplySlots<Vec<serde_json::Value>>,
    pub(crate) apply_edit: ReplySlots<ApplyWorkspaceEditResponse>,
    pub(crate) show_message: ReplySlots<Option<MessageActionItem>>,
    pub(crate) show_document: ReplySlots<ShowDocumentResult>,
    pub(crate) work_done_progress_create: ReplySlots<()>,
    pub(crate) register_capability: ReplySlots<()>,
    pub(crate) unregister_capability: ReplySlots<()>,
    pub(crate) workspace_folders: ReplySlots<Option<Vec<WorkspaceFolder>>>,
}

#[derive(Component)]
#[require(LspServerCapabilities, LspRequestOrigins)]
#[component(on_remove = on_lsp_client_removed)]
pub struct LspClient {
    server: Option<ServerSocket>,
    response_tx: async_channel::Sender<LspResponse>,
    response_rx: async_channel::Receiver<LspResponse>,
    pub(crate) initialized: bool,
    _tasks: Vec<Task<()>>,
    pub(crate) pre_init_queue: Vec<LspMessage>,
    init_done: Arc<AtomicBool>,
    shutting_down: Arc<AtomicBool>,
    next_inbound_request_id: Arc<AtomicU64>,
    inbound_slots: Arc<InboundReplySlots>,
    inflight_aborts: InflightAborts,
    connect_rx: Option<oneshot::Receiver<Option<u32>>>,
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
            _tasks: Vec::new(),
            pre_init_queue: Vec::new(),
            init_done: Arc::new(AtomicBool::new(false)),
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
    pub fn start_with<T: LspTransport>(&mut self, transport: T) {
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
        self.connect_rx = Some(connect_rx);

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
                        let _ = watchdog_tx.try_send(LspResponse::Crashed {});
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
                let _ = watchdog_tx.try_send(LspResponse::Crashed {});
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
            }
            other @ (LspMessage::Shutdown { .. } | LspMessage::Exit) => {
                dispatch(
                    &server,
                    &self.response_tx,
                    &self.inbound_slots,
                    &self.inflight_aborts,
                    other,
                );
            }
            other if !self.init_done.load(Ordering::Acquire) => {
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
        let tx = self.response_tx.clone();
        let init_done = self.init_done.clone();
        let connect_rx = self.connect_rx.take();
        spawn_task(async move {
            // Wait for transport.connect() so process_id is populated before initialize.
            let pid = match connect_rx {
                Some(rx) => match rx.await {
                    Ok(pid) => pid,
                    Err(_) => return,
                },
                None => None,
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
                    init_done.store(true, Ordering::Release);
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

    pub fn try_recv(&self) -> Option<LspResponse> {
        self.response_rx.try_recv().ok()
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
        self.abort_all_inflight();
        let tx = self.response_tx.clone();
        spawn_task(async move {
            match server.request::<ShutdownRequest>(()).await {
                Ok(()) => emit(&tx, LspResponse::ShutdownAck { id: 0 }),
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

pub(crate) type Tx = async_channel::Sender<LspResponse>;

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
                        LspResponse::RequestFailed {
                            id,
                            method: R::METHOD,
                            code,
                            message: err.to_string(),
                        },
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

fn build_router(tx: Tx, next_id: Arc<AtomicU64>, slots: Arc<InboundReplySlots>) -> Router<()> {
    let mut router: Router<()> = Router::new(());

    let t = tx.clone();
    router.notification::<PublishDiagnostics>(move |_, params| {
        info!(
            "[LSP] publishDiagnostics uri={} version={:?} count={}",
            params.uri,
            params.version,
            params.diagnostics.len(),
        );
        let _ = t.try_send(LspResponse::Diagnostics {
            uri: params.uri,
            version: params.version,
            diagnostics: params.diagnostics,
        });
        ControlFlow::Continue(())
    });

    let t = tx.clone();
    router.notification::<LogMessage>(move |_, params| {
        let _ = t.try_send(LspResponse::LogMessage {
            typ: params.typ,
            message: params.message,
        });
        ControlFlow::Continue(())
    });

    let t = tx.clone();
    router.notification::<ShowMessage>(move |_, params| {
        let _ = t.try_send(LspResponse::ShowMessage {
            typ: params.typ,
            message: params.message,
        });
        ControlFlow::Continue(())
    });

    let t = tx.clone();
    router.notification::<Progress>(move |_, params| {
        let _ = t.try_send(LspResponse::Progress {
            token: params.token,
            value: params.value,
        });
        ControlFlow::Continue(())
    });

    let t = tx.clone();
    router.notification::<TelemetryEvent>(move |_, value| {
        let data = match value {
            OneOf::Left(map) => serde_json::Value::Object(map),
            OneOf::Right(arr) => serde_json::Value::Array(arr),
        };
        let _ = t.try_send(LspResponse::Telemetry { data });
        ControlFlow::Continue(())
    });

    let t = tx.clone();
    router.notification::<LogTrace>(move |_, params| {
        let _ = t.try_send(LspResponse::LogTrace {
            message: params.message,
            verbose: params.verbose,
        });
        ControlFlow::Continue(())
    });

    inbound_request::<WorkspaceConfiguration, _>(
        &mut router,
        next_id.clone(),
        slots.configuration.clone(),
        tx.clone(),
        |request_id, params| LspResponse::ConfigurationRequested {
            request_id,
            items: params.items,
        },
    );

    inbound_request::<ApplyWorkspaceEdit, _>(
        &mut router,
        next_id.clone(),
        slots.apply_edit.clone(),
        tx.clone(),
        |request_id, params| LspResponse::ApplyEditRequested {
            request_id,
            label: params.label,
            edit: params.edit,
        },
    );

    inbound_request::<ShowMessageRequest, _>(
        &mut router,
        next_id.clone(),
        slots.show_message.clone(),
        tx.clone(),
        |request_id, params| LspResponse::ShowMessageRequestRequested {
            request_id,
            typ: params.typ,
            message: params.message,
            actions: params.actions,
        },
    );

    inbound_request::<ShowDocument, _>(
        &mut router,
        next_id.clone(),
        slots.show_document.clone(),
        tx.clone(),
        |request_id, params| LspResponse::ShowDocumentRequested {
            request_id,
            uri: params.uri,
            external: params.external,
            take_focus: params.take_focus,
            selection: params.selection,
        },
    );

    inbound_request::<WorkDoneProgressCreate, _>(
        &mut router,
        next_id.clone(),
        slots.work_done_progress_create.clone(),
        tx.clone(),
        |request_id, params| LspResponse::WorkDoneProgressCreateRequested {
            request_id,
            token: params.token,
        },
    );

    inbound_request::<RegisterCapability, _>(
        &mut router,
        next_id.clone(),
        slots.register_capability.clone(),
        tx.clone(),
        |request_id, params| LspResponse::RegisterCapabilityRequested {
            request_id,
            registrations: params.registrations,
        },
    );

    inbound_request::<UnregisterCapability, _>(
        &mut router,
        next_id.clone(),
        slots.unregister_capability.clone(),
        tx.clone(),
        |request_id, params| LspResponse::UnregisterCapabilityRequested {
            request_id,
            unregistrations: params.unregisterations,
        },
    );

    inbound_request::<WorkspaceFoldersRequest, _>(
        &mut router,
        next_id,
        slots.workspace_folders.clone(),
        tx.clone(),
        |request_id, _params| LspResponse::WorkspaceFoldersRequested { request_id },
    );

    let t = tx.clone();
    router.request::<SemanticTokensRefresh, _>(move |_, _params| {
        let _ = t.try_send(LspResponse::SemanticTokensRefreshRequested {});
        async move { Ok(()) }
    });

    let t = tx.clone();
    router.request::<InlayHintRefreshRequest, _>(move |_, _params| {
        let _ = t.try_send(LspResponse::InlayHintRefreshRequested {});
        async move { Ok(()) }
    });

    let t = tx.clone();
    router.request::<CodeLensRefresh, _>(move |_, _params| {
        let _ = t.try_send(LspResponse::CodeLensRefreshRequested {});
        async move { Ok(()) }
    });

    let t = tx;
    router.request::<WorkspaceDiagnosticRefresh, _>(move |_, _params| {
        let _ = t.try_send(LspResponse::DiagnosticsRefreshRequested {});
        async move { Ok(()) }
    });

    router
        .unhandled_notification(|_, _| ControlFlow::Continue(()))
        .unhandled_request(|_, _| async move {
            Err(ResponseError::new(
                async_lsp::ErrorCode::METHOD_NOT_FOUND,
                "request not handled by bevy_lsp",
            ))
        });

    router
}

fn inbound_request<R, F>(
    router: &mut Router<()>,
    next_id: Arc<AtomicU64>,
    slots: ReplySlots<R::Result>,
    tx: Tx,
    surface: F,
) where
    R: LspRequestTrait + 'static,
    R::Params: Send + 'static,
    R::Result: Send + 'static,
    F: Fn(u64, R::Params) -> LspResponse + Send + Sync + 'static,
{
    router.request::<R, _>(move |_, params| {
        let request_id = next_id.fetch_add(1, Ordering::Relaxed);
        let (resp_tx, resp_rx) = oneshot::channel();
        slots.lock().unwrap().insert(request_id, resp_tx);
        let _ = tx.try_send(surface(request_id, params));
        async move {
            match resp_rx.await {
                Ok(Ok(value)) => Ok(value),
                Ok(Err(err)) => Err(err),
                Err(_) => Err(ResponseError::new(
                    async_lsp::ErrorCode::INTERNAL_ERROR,
                    "host dropped reply channel",
                )),
            }
        }
    });
}

pub(crate) fn fulfill_slot<T>(
    slots: &Mutex<HashMap<u64, oneshot::Sender<Result<T, ResponseError>>>>,
    id: u64,
    value: T,
) where
    T: 'static,
{
    if let Some(slot) = slots.lock().unwrap().remove(&id) {
        let _ = slot.send(Ok(value));
    } else {
        debug!("[LSP] respond for unknown inbound id {id}");
    }
}
