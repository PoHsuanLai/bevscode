//! Bevy plugin that drains LSP transport traffic into ECS `Message` streams
//! and targeted `EntityEvent` triggers.

use bevy_app::{App, AppExit, Last, Plugin, Update};
use bevy_ecs::message::Messages;
use bevy_ecs::prelude::*;
use bevy_ecs::system::SystemParam;
use bevy_log::{debug, info, trace};

use crate::capabilities::LspServerCapabilities;
use crate::client::LspClient;
use crate::document::LspDocument;
use crate::messages::*;
use crate::routing::{LspAttachedDocuments, LspDocumentOf, LspRequestOrigins};

/// Ordered system sets registered in [`Update`] by [`LspPlugin`].
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LspSystems {
    /// Drains incoming transport responses into `Message` streams and `EntityEvent` triggers.
    DrainResponses,
    /// Collects mutated [`LspDocument`] change batches into outbound [`LspRequest`]s.
    FlushDocumentChanges,
    /// Dispatches queued [`LspRequest`]s into [`LspClient`] transports.
    DispatchRequests,
}

#[derive(Default)]
pub struct LspPlugin;

impl Plugin for LspPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<LspRequest>()
            .add_message::<LspDiagnosticsUpdated>()
            .add_message::<LspLogReceived>()
            .add_message::<LspShowMessageReceived>()
            .add_message::<LspProgressUpdated>()
            .add_message::<LspTelemetryReceived>()
            .add_message::<LspLogTraceReceived>();

        app.configure_sets(
            Update,
            (
                LspSystems::DrainResponses,
                LspSystems::FlushDocumentChanges,
                LspSystems::DispatchRequests,
            )
                .chain(),
        );

        app.add_systems(
            Update,
            (
                drain_lsp_responses.in_set(LspSystems::DrainResponses),
                flush_document_changes.in_set(LspSystems::FlushDocumentChanges),
                dispatch_lsp_requests.in_set(LspSystems::DispatchRequests),
            ),
        );
        app.add_systems(Last, shutdown_clients_on_app_exit);
    }
}

#[derive(SystemParam)]
struct LspStreamWriters<'w> {
    diagnostics: MessageWriter<'w, LspDiagnosticsUpdated>,
    log: MessageWriter<'w, LspLogReceived>,
    show_message: MessageWriter<'w, LspShowMessageReceived>,
    progress: MessageWriter<'w, LspProgressUpdated>,
    telemetry: MessageWriter<'w, LspTelemetryReceived>,
    log_trace: MessageWriter<'w, LspLogTraceReceived>,
}

type LspClientQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut LspClient,
        &'static mut LspServerCapabilities,
        Option<&'static LspAttachedDocuments>,
        Option<&'static mut LspRequestOrigins>,
    ),
>;

fn trigger_attached<E: EntityEvent + Clone>(
    commands: &mut Commands,
    client_entity: Entity,
    attached: Option<&LspAttachedDocuments>,
    make_event: impl Fn(Entity) -> E,
) where
    for<'a> E::Trigger<'a>: Default,
{
    commands.trigger(make_event(client_entity));
    if let Some(attached) = attached {
        for doc_entity in attached.iter() {
            commands.trigger(make_event(doc_entity));
        }
    }
}

fn drain_lsp_responses(
    mut commands: Commands,
    mut clients: LspClientQuery,
    docs: Query<Option<&LspDocument>>,
    mut streams: LspStreamWriters,
) {
    use crate::messages::LspResponse as R;

    for (client_entity, mut client, mut server_caps, attached, mut origins) in clients.iter_mut() {
        client.reap_stale_inbound();
        while let Some(response) = client.try_recv() {
            trace!(
                "[LSP] drain entity={client_entity} response_id={:?}",
                response.response_id(),
            );
            match response {
                R::Initialized { .. } if client.is_shutting_down() => {}
                R::Initialized { capabilities } => {
                    server_caps.set((*capabilities).clone());
                    client.complete_initialize();
                    trigger_attached(&mut commands, client_entity, attached, |entity| {
                        LspServerInitialized {
                            entity,
                            capabilities: capabilities.clone(),
                        }
                    });
                }
                R::InitFailed { error } => {
                    client.fail_initialize();
                    trigger_attached(&mut commands, client_entity, attached, |entity| {
                        LspServerInitFailed {
                            entity,
                            error: error.clone(),
                        }
                    });
                }
                R::Crashed(ev) => {
                    client.on_crashed();
                    if let Some(origins) = origins.as_deref_mut() {
                        origins.clear();
                    }
                    R::Crashed(ev).trigger_entity_event(
                        client_entity,
                        attached,
                        origins.as_deref_mut(),
                        &mut commands,
                    );
                }
                R::ServerShutdown(ev) => {
                    if let Some(origins) = origins.as_deref_mut() {
                        origins.clear();
                    }
                    R::ServerShutdown(ev).trigger_entity_event(
                        client_entity,
                        attached,
                        origins.as_deref_mut(),
                        &mut commands,
                    );
                }
                R::Diagnostics {
                    uri,
                    version,
                    diagnostics,
                } => {
                    if !diagnostics.is_empty() {
                        debug!(
                            "[LSP] diagnostics client={client_entity} uri={uri} version={version:?} count={}",
                            diagnostics.len(),
                        );
                    }
                    let mut matched_any = false;
                    if let Some(attached) = attached {
                        for doc_entity in attached.iter() {
                            if let Ok(Some(doc)) = docs.get(doc_entity) {
                                if doc.uri == uri {
                                    matched_any = true;
                                    streams.diagnostics.write(LspDiagnosticsUpdated {
                                        entity: doc_entity,
                                        uri: uri.clone(),
                                        version,
                                        diagnostics: diagnostics.clone(),
                                    });
                                }
                            }
                        }
                    }
                    if !matched_any {
                        streams.diagnostics.write(LspDiagnosticsUpdated {
                            entity: client_entity,
                            uri,
                            version,
                            diagnostics,
                        });
                    }
                }
                R::LogMessage { typ, message } => {
                    streams.log.write(LspLogReceived {
                        client: client_entity,
                        typ,
                        message,
                    });
                }
                R::ShowMessage { typ, message } => {
                    streams.show_message.write(LspShowMessageReceived {
                        client: client_entity,
                        typ,
                        message,
                    });
                }
                R::Progress { token, value } => {
                    streams.progress.write(LspProgressUpdated {
                        client: client_entity,
                        token,
                        value,
                    });
                }
                R::Telemetry { data } => {
                    streams.telemetry.write(LspTelemetryReceived {
                        client: client_entity,
                        data,
                    });
                }
                R::LogTrace { message, verbose } => {
                    streams.log_trace.write(LspLogTraceReceived {
                        client: client_entity,
                        message,
                        verbose,
                    });
                }
                other => {
                    other.trigger_entity_event(
                        client_entity,
                        attached,
                        origins.as_deref_mut(),
                        &mut commands,
                    );
                }
            }
        }
        if let Some(origins) = origins.as_deref_mut() {
            origins.finish_drain_cycle();
        }
    }
}

fn flush_document_changes(
    mut query: Query<(Entity, &mut LspDocument, Option<&LspDocumentOf>), Changed<LspDocument>>,
    mut lsp_requests: MessageWriter<LspRequest>,
) {
    for (entity, mut doc, document_of) in &mut query {
        // Bypass change detection when draining the internal change queue so
        // taking `pending_changes` does not re-trigger `Changed<LspDocument>`
        // for a redundant pass on the following frame.
        let doc_inner = doc.bypass_change_detection();
        let Some((version, changes)) = doc_inner.take_changes() else {
            continue;
        };
        let client = document_of.map(|s| s.0).unwrap_or(entity);
        lsp_requests.write(LspRequest::direct(
            client,
            LspOutbound::DidChange {
                uri: doc_inner.uri.clone(),
                version,
                changes,
            },
        ));
    }
}

fn dispatch_lsp_requests(
    // Intentionally drains `Messages<LspRequest>` directly so large owned
    // payloads (`Initialize`, `DidOpen`, etc.) move into `LspClient::send`
    // without cloning across Bevy's double-buffered message readers.
    mut requests: ResMut<Messages<LspRequest>>,
    mut clients: Query<(&mut LspClient, Option<&mut LspRequestOrigins>)>,
) {
    for req in requests.drain() {
        let Ok((mut client, mut origins)) = clients.get_mut(req.client) else {
            info!(
                "[LSP] dispatch_lsp_requests: dropping (entity={} has no LspClient)",
                req.client,
            );
            continue;
        };
        match &req.payload {
            LspOutbound::CancelRequest { id } => {
                if let Some(origins) = origins.as_deref_mut() {
                    origins.cancel(*id);
                }
            }
            LspOutbound::Shutdown | LspOutbound::Exit => {
                if let Some(origins) = origins.as_deref_mut() {
                    origins.clear();
                }
            }
            _ => {
                if let (Some(origin), Some(id), Some(origins)) =
                    (req.origin, req.payload.request_id(), origins.as_deref_mut())
                {
                    origins.track(id, origin);
                }
            }
        }
        client.send(req.payload);
    }
}

fn shutdown_clients_on_app_exit(
    mut exit: MessageReader<AppExit>,
    mut clients: Query<&mut LspClient>,
) {
    if exit.read().next().is_none() {
        return;
    }
    for mut client in clients.iter_mut() {
        client.shutdown();
    }
}
