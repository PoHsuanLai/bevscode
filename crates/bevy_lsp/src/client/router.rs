//! Inbound `async_lsp::Router` setup and server-to-client reply slots.

use std::collections::HashMap;
use std::ops::ControlFlow;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use async_lsp::router::Router;
use async_lsp::ResponseError;
use bevy_log::{debug, info};
use bevy_ecs::prelude::Entity;
use futures::channel::oneshot;
use lsp_types::notification::{
    LogMessage, LogTrace, Progress, PublishDiagnostics, ShowMessage, TelemetryEvent,
};
use lsp_types::request::{
    ApplyWorkspaceEdit, CodeLensRefresh, InlayHintRefreshRequest, RegisterCapability,
    Request as LspRequestTrait, SemanticTokensRefresh, ShowDocument, ShowMessageRequest,
    UnregisterCapability, WorkDoneProgressCreate, WorkspaceConfiguration,
    WorkspaceDiagnosticRefresh, WorkspaceFoldersRequest,
};
use lsp_types::*;

use super::Tx;
use crate::messages::{
    LspApplyEditRequested, LspCodeLensRefreshRequested, LspConfigurationRequested,
    LspDiagnosticsRefreshRequested, LspInlayHintRefreshRequested, LspRegisterCapabilityRequested,
    LspResponse, LspSemanticTokensRefreshRequested, LspShowDocumentRequested,
    LspShowMessageRequestRequested, LspUnregisterCapabilityRequested,
    LspWorkDoneProgressCreateRequested, LspWorkspaceFoldersRequested,
};

pub(crate) type ReplySlots<R> = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<R, ResponseError>>>>>;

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

pub(crate) fn build_router(
    tx: Tx,
    next_id: Arc<AtomicU64>,
    slots: Arc<InboundReplySlots>,
) -> Router<()> {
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
        |request_id, params| {
            LspConfigurationRequested {
                entity: Entity::PLACEHOLDER,
                request_id,
                items: params.items,
            }
            .into()
        },
    );

    inbound_request::<ApplyWorkspaceEdit, _>(
        &mut router,
        next_id.clone(),
        slots.apply_edit.clone(),
        tx.clone(),
        |request_id, params| {
            LspApplyEditRequested {
                entity: Entity::PLACEHOLDER,
                request_id,
                label: params.label,
                edit: params.edit,
            }
            .into()
        },
    );

    inbound_request::<ShowMessageRequest, _>(
        &mut router,
        next_id.clone(),
        slots.show_message.clone(),
        tx.clone(),
        |request_id, params| {
            LspShowMessageRequestRequested {
                entity: Entity::PLACEHOLDER,
                request_id,
                typ: params.typ,
                message: params.message,
                actions: params.actions,
            }
            .into()
        },
    );

    inbound_request::<ShowDocument, _>(
        &mut router,
        next_id.clone(),
        slots.show_document.clone(),
        tx.clone(),
        |request_id, params| {
            LspShowDocumentRequested {
                entity: Entity::PLACEHOLDER,
                request_id,
                uri: params.uri,
                external: params.external,
                take_focus: params.take_focus,
                selection: params.selection,
            }
            .into()
        },
    );

    inbound_request::<WorkDoneProgressCreate, _>(
        &mut router,
        next_id.clone(),
        slots.work_done_progress_create.clone(),
        tx.clone(),
        |request_id, params| {
            LspWorkDoneProgressCreateRequested {
                entity: Entity::PLACEHOLDER,
                request_id,
                token: params.token,
            }
            .into()
        },
    );

    inbound_request::<RegisterCapability, _>(
        &mut router,
        next_id.clone(),
        slots.register_capability.clone(),
        tx.clone(),
        |request_id, params| {
            LspRegisterCapabilityRequested {
                entity: Entity::PLACEHOLDER,
                request_id,
                registrations: params.registrations,
            }
            .into()
        },
    );

    inbound_request::<UnregisterCapability, _>(
        &mut router,
        next_id.clone(),
        slots.unregister_capability.clone(),
        tx.clone(),
        |request_id, params| {
            LspUnregisterCapabilityRequested {
                entity: Entity::PLACEHOLDER,
                request_id,
                unregistrations: params.unregisterations,
            }
            .into()
        },
    );

    inbound_request::<WorkspaceFoldersRequest, _>(
        &mut router,
        next_id,
        slots.workspace_folders.clone(),
        tx.clone(),
        |request_id, _params| {
            LspWorkspaceFoldersRequested {
                entity: Entity::PLACEHOLDER,
                request_id,
            }
            .into()
        },
    );

    let t = tx.clone();
    router.request::<SemanticTokensRefresh, _>(move |_, _params| {
        let _ = t.try_send(
            LspSemanticTokensRefreshRequested {
                entity: Entity::PLACEHOLDER,
            }
            .into(),
        );
        async move { Ok(()) }
    });

    let t = tx.clone();
    router.request::<InlayHintRefreshRequest, _>(move |_, _params| {
        let _ = t.try_send(
            LspInlayHintRefreshRequested {
                entity: Entity::PLACEHOLDER,
            }
            .into(),
        );
        async move { Ok(()) }
    });

    let t = tx.clone();
    router.request::<CodeLensRefresh, _>(move |_, _params| {
        let _ = t.try_send(
            LspCodeLensRefreshRequested {
                entity: Entity::PLACEHOLDER,
            }
            .into(),
        );
        async move { Ok(()) }
    });

    let t = tx;
    router.request::<WorkspaceDiagnosticRefresh, _>(move |_, _params| {
        let _ = t.try_send(
            LspDiagnosticsRefreshRequested {
                entity: Entity::PLACEHOLDER,
            }
            .into(),
        );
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
