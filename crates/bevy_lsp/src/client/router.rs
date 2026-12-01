//! Inbound `async_lsp::Router` setup and typed server-to-client reply slots.

use std::collections::HashMap;
use std::ops::ControlFlow;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, MutexGuard};

use async_lsp::router::Router;
use async_lsp::ResponseError;
use bevy_ecs::prelude::Entity;
use bevy_log::{debug, info};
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
    LspDiagnosticsRefreshRequested, LspInlayHintRefreshRequested, LspMessagePromptRequested,
    LspRegisterCapabilityRequested, LspResponse, LspSemanticTokensRefreshRequested,
    LspShowDocumentRequested, LspUnregisterCapabilityRequested, LspWorkDoneProgressCreateRequested,
    LspWorkspaceFoldersRequested,
};
use crate::types::{LspDocumentVersion, LspInboundRequestId};

pub(crate) fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

type ReplySender<T> = oneshot::Sender<Result<T, ResponseError>>;

pub(crate) enum InboundReplySlot {
    Configuration(ReplySender<Vec<serde_json::Value>>),
    ApplyEdit(ReplySender<ApplyWorkspaceEditResponse>),
    ShowMessage(ReplySender<Option<MessageActionItem>>),
    ShowDocument(ReplySender<ShowDocumentResult>),
    WorkDoneProgressCreate(ReplySender<()>),
    RegisterCapability(ReplySender<()>),
    UnregisterCapability(ReplySender<()>),
    WorkspaceFolders(ReplySender<Option<Vec<WorkspaceFolder>>>),
}

impl InboundReplySlot {
    /// Completes the pending server request with `err`.
    fn reject(self, err: ResponseError) {
        match self {
            Self::Configuration(tx) => drop(tx.send(Err(err))),
            Self::ApplyEdit(tx) => drop(tx.send(Err(err))),
            Self::ShowMessage(tx) => drop(tx.send(Err(err))),
            Self::ShowDocument(tx) => drop(tx.send(Err(err))),
            Self::WorkDoneProgressCreate(tx) => drop(tx.send(Err(err))),
            Self::RegisterCapability(tx) => drop(tx.send(Err(err))),
            Self::UnregisterCapability(tx) => drop(tx.send(Err(err))),
            Self::WorkspaceFolders(tx) => drop(tx.send(Err(err))),
        }
    }
}

/// Frames an inbound server request may wait for a host reply before it is
/// answered with an error (about a minute at 60 fps).
const INBOUND_REPLY_MAX_FRAMES: u32 = 3600;

pub(crate) enum InboundReply {
    Configuration(Vec<serde_json::Value>),
    ApplyEdit(ApplyWorkspaceEditResponse),
    ShowMessage(Option<MessageActionItem>),
    ShowDocument(ShowDocumentResult),
    WorkDoneProgressCreate,
    RegisterCapability,
    UnregisterCapability,
    WorkspaceFolders(Option<Vec<WorkspaceFolder>>),
}

#[derive(Default)]
pub(crate) struct InboundReplySlots {
    pending: Mutex<HashMap<LspInboundRequestId, (InboundReplySlot, u32)>>,
}

impl InboundReplySlots {
    /// Ages every pending slot by one frame and rejects those nobody replied to
    /// (for example `workspace/configuration` with no observer), so the server's
    /// request cannot hang forever.
    pub(crate) fn reap_stale(&self) {
        let mut expired = Vec::new();
        {
            let mut pending = lock_unpoisoned(&self.pending);
            for (id, (_, age)) in pending.iter_mut() {
                *age += 1;
                if *age > INBOUND_REPLY_MAX_FRAMES {
                    expired.push(*id);
                }
            }
            for id in &expired {
                if let Some((slot, _)) = pending.remove(id) {
                    debug!("[LSP] inbound request {id} timed out with no reply");
                    slot.reject(ResponseError::new(
                        async_lsp::ErrorCode::REQUEST_FAILED,
                        "no handler replied to this request",
                    ));
                }
            }
        }
    }

    pub(crate) fn fulfill(&self, id: LspInboundRequestId, reply: InboundReply) {
        let Some((slot, _age)) = lock_unpoisoned(&self.pending).remove(&id) else {
            debug!("[LSP] respond for unknown inbound id {id}");
            return;
        };
        match (slot, reply) {
            (InboundReplySlot::Configuration(tx), InboundReply::Configuration(v)) => {
                let _ = tx.send(Ok(v));
            }
            (InboundReplySlot::ApplyEdit(tx), InboundReply::ApplyEdit(v)) => {
                let _ = tx.send(Ok(v));
            }
            (InboundReplySlot::ShowMessage(tx), InboundReply::ShowMessage(v)) => {
                let _ = tx.send(Ok(v));
            }
            (InboundReplySlot::ShowDocument(tx), InboundReply::ShowDocument(v)) => {
                let _ = tx.send(Ok(v));
            }
            (
                InboundReplySlot::WorkDoneProgressCreate(tx),
                InboundReply::WorkDoneProgressCreate,
            ) => {
                let _ = tx.send(Ok(()));
            }
            (InboundReplySlot::RegisterCapability(tx), InboundReply::RegisterCapability) => {
                let _ = tx.send(Ok(()));
            }
            (InboundReplySlot::UnregisterCapability(tx), InboundReply::UnregisterCapability) => {
                let _ = tx.send(Ok(()));
            }
            (InboundReplySlot::WorkspaceFolders(tx), InboundReply::WorkspaceFolders(v)) => {
                let _ = tx.send(Ok(v));
            }
            (slot, _) => {
                debug!("[LSP] mismatched reply kind for inbound id {id}");
                slot.reject(ResponseError::new(
                    async_lsp::ErrorCode::INVALID_PARAMS,
                    "mismatched reply kind for inbound LSP request",
                ));
            }
        }
    }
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
            version: params.version.map(LspDocumentVersion::new),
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

    inbound_request::<WorkspaceConfiguration, _, _>(
        &mut router,
        &next_id,
        &slots,
        &tx,
        InboundReplySlot::Configuration,
        |request_id, params| {
            LspConfigurationRequested {
                entity: Entity::PLACEHOLDER,
                request_id,
                items: params.items,
            }
            .into()
        },
    );

    inbound_request::<ApplyWorkspaceEdit, _, _>(
        &mut router,
        &next_id,
        &slots,
        &tx,
        InboundReplySlot::ApplyEdit,
        |request_id, params| {
            LspApplyEditRequested {
                entity: Entity::PLACEHOLDER,
                request_id,
                label: params.label,
                edit: Box::new(params.edit),
            }
            .into()
        },
    );

    inbound_request::<ShowMessageRequest, _, _>(
        &mut router,
        &next_id,
        &slots,
        &tx,
        InboundReplySlot::ShowMessage,
        |request_id, params| {
            LspMessagePromptRequested {
                entity: Entity::PLACEHOLDER,
                request_id,
                typ: params.typ,
                message: params.message,
                actions: params.actions,
            }
            .into()
        },
    );

    inbound_request::<ShowDocument, _, _>(
        &mut router,
        &next_id,
        &slots,
        &tx,
        InboundReplySlot::ShowDocument,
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

    inbound_request::<WorkDoneProgressCreate, _, _>(
        &mut router,
        &next_id,
        &slots,
        &tx,
        InboundReplySlot::WorkDoneProgressCreate,
        |request_id, params| {
            LspWorkDoneProgressCreateRequested {
                entity: Entity::PLACEHOLDER,
                request_id,
                token: params.token,
            }
            .into()
        },
    );

    inbound_request::<RegisterCapability, _, _>(
        &mut router,
        &next_id,
        &slots,
        &tx,
        InboundReplySlot::RegisterCapability,
        |request_id, params| {
            LspRegisterCapabilityRequested {
                entity: Entity::PLACEHOLDER,
                request_id,
                registrations: params.registrations,
            }
            .into()
        },
    );

    inbound_request::<UnregisterCapability, _, _>(
        &mut router,
        &next_id,
        &slots,
        &tx,
        InboundReplySlot::UnregisterCapability,
        |request_id, params| {
            LspUnregisterCapabilityRequested {
                entity: Entity::PLACEHOLDER,
                request_id,
                unregistrations: params.unregisterations,
            }
            .into()
        },
    );

    inbound_request::<WorkspaceFoldersRequest, _, _>(
        &mut router,
        &next_id,
        &slots,
        &tx,
        InboundReplySlot::WorkspaceFolders,
        |request_id, _params| {
            LspWorkspaceFoldersRequested {
                entity: Entity::PLACEHOLDER,
                request_id,
            }
            .into()
        },
    );

    register_refresh::<SemanticTokensRefresh>(&mut router, &tx, || {
        LspSemanticTokensRefreshRequested {
            entity: Entity::PLACEHOLDER,
        }
        .into()
    });
    register_refresh::<InlayHintRefreshRequest>(&mut router, &tx, || {
        LspInlayHintRefreshRequested {
            entity: Entity::PLACEHOLDER,
        }
        .into()
    });
    register_refresh::<CodeLensRefresh>(&mut router, &tx, || {
        LspCodeLensRefreshRequested {
            entity: Entity::PLACEHOLDER,
        }
        .into()
    });
    register_refresh::<WorkspaceDiagnosticRefresh>(&mut router, &tx, || {
        LspDiagnosticsRefreshRequested {
            entity: Entity::PLACEHOLDER,
        }
        .into()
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

fn register_refresh<R>(
    router: &mut Router<()>,
    tx: &Tx,
    make_response: impl Fn() -> LspResponse + Send + Sync + 'static,
) where
    R: LspRequestTrait<Params = (), Result = ()> + 'static,
{
    let t = tx.clone();
    router.request::<R, _>(move |_, _| {
        let _ = t.try_send(make_response());
        async move { Ok(()) }
    });
}

fn inbound_request<R, W, F>(
    router: &mut Router<()>,
    next_id: &Arc<AtomicU64>,
    slots: &Arc<InboundReplySlots>,
    tx: &Tx,
    wrap_slot: W,
    surface: F,
) where
    R: LspRequestTrait + 'static,
    R::Params: Send + 'static,
    R::Result: Send + 'static,
    W: Fn(ReplySender<R::Result>) -> InboundReplySlot + Send + Sync + 'static,
    F: Fn(LspInboundRequestId, R::Params) -> LspResponse + Send + Sync + 'static,
{
    let next_id = next_id.clone();
    let slots = slots.clone();
    let tx = tx.clone();
    router.request::<R, _>(move |_, params| {
        let request_id = LspInboundRequestId::next_from(&next_id);
        let (resp_tx, resp_rx) = oneshot::channel();
        lock_unpoisoned(&slots.pending).insert(request_id, (wrap_slot(resp_tx), 0));
        if tx.try_send(surface(request_id, params)).is_err() {
            // Response channel closed (session torn down): nobody can reply, so don't leak the slot.
            lock_unpoisoned(&slots.pending).remove(&request_id);
        }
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

#[cfg(test)]
mod tests {
    use std::num::NonZeroU64;

    use super::*;

    fn id(n: u64) -> LspInboundRequestId {
        LspInboundRequestId::new(NonZeroU64::new(n).unwrap())
    }

    #[test]
    fn unanswered_inbound_request_is_rejected_after_frame_budget() {
        let slots = InboundReplySlots::default();
        let (tx, mut rx) = oneshot::channel();
        lock_unpoisoned(&slots.pending).insert(id(1), (InboundReplySlot::Configuration(tx), 0));

        for _ in 0..INBOUND_REPLY_MAX_FRAMES {
            slots.reap_stale();
        }
        assert!(rx.try_recv().unwrap().is_none(), "still within budget");

        slots.reap_stale();
        let reply = rx.try_recv().unwrap().expect("reply sent on expiry");
        let err = reply.expect_err("expired request must fail");
        assert_eq!(err.code, async_lsp::ErrorCode::REQUEST_FAILED);
        assert!(lock_unpoisoned(&slots.pending).is_empty());
    }

    #[test]
    fn replied_inbound_request_is_not_reaped() {
        let slots = InboundReplySlots::default();
        let (tx, mut rx) = oneshot::channel();
        lock_unpoisoned(&slots.pending).insert(id(2), (InboundReplySlot::Configuration(tx), 0));
        slots.fulfill(id(2), InboundReply::Configuration(vec![]));
        for _ in 0..=INBOUND_REPLY_MAX_FRAMES {
            slots.reap_stale();
        }
        assert!(rx.try_recv().unwrap().unwrap().is_ok());
    }
}
