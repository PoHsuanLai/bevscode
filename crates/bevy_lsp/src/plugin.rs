//! Bevy plugin that drains LSP transport traffic into ECS `Message` streams
//! and targeted `EntityEvent` triggers.

use bevy_app::{App, AppExit, Last, Plugin, Update};
use bevy_ecs::message::Messages;
use bevy_ecs::prelude::*;
use bevy_ecs::system::SystemParam;
use bevy_log::{debug, info, trace};

use crate::capabilities::ServerCapabilities;
use crate::client::LspClient;
use crate::document::LspDocument;
use crate::messages::*;
use crate::routing::{LspAttachedDocuments, LspRequestOrigins, LspServiceRef};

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
            .add_message::<LspLogMessage>()
            .add_message::<LspShowMessage>()
            .add_message::<LspProgress>()
            .add_message::<LspTelemetry>()
            .add_message::<LspLogTrace>();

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
    log_message: MessageWriter<'w, LspLogMessage>,
    show_message: MessageWriter<'w, LspShowMessage>,
    progress: MessageWriter<'w, LspProgress>,
    telemetry: MessageWriter<'w, LspTelemetry>,
    log_trace: MessageWriter<'w, LspLogTrace>,
}

type LspClientQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut LspClient,
        &'static mut ServerCapabilities,
        Option<&'static LspAttachedDocuments>,
        Option<&'static mut LspRequestOrigins>,
    ),
>;

fn trigger_attached<E: EntityEvent + Clone>(
    commands: &mut Commands,
    service_entity: Entity,
    attached: Option<&LspAttachedDocuments>,
    make_event: impl Fn(Entity) -> E,
) where
    for<'a> E::Trigger<'a>: Default,
{
    commands.trigger(make_event(service_entity));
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

    for (service_entity, mut client, mut server_caps, attached, mut origins) in clients.iter_mut() {
        while let Some(response) = client.try_recv() {
            trace!(
                "[LSP] drain entity={service_entity} response_id={:?}",
                response.response_id(),
            );
            match response {
                R::Initialized { .. } if client.is_shutting_down() => {}
                R::Initialized { capabilities } => {
                    let caps = *capabilities;
                    server_caps.set(caps.clone());
                    client.complete_initialize();
                    trigger_attached(&mut commands, service_entity, attached, |entity| {
                        LspServerInitialized {
                            entity,
                            capabilities: caps.clone(),
                        }
                    });
                }
                R::InitFailed { message } => {
                    client.fail_initialize();
                    trigger_attached(&mut commands, service_entity, attached, |entity| {
                        LspServerInitFailed {
                            entity,
                            message: message.clone(),
                        }
                    });
                }
                R::Crashed(ev) => {
                    client.on_crashed();
                    if let Some(origins) = origins.as_deref_mut() {
                        origins.clear();
                    }
                    R::Crashed(ev).trigger_entity_event(
                        service_entity,
                        attached,
                        origins.as_deref_mut(),
                        &mut commands,
                    );
                }
                R::ShutdownAck(ev) => {
                    if let Some(origins) = origins.as_deref_mut() {
                        origins.clear();
                    }
                    R::ShutdownAck(ev).trigger_entity_event(
                        service_entity,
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
                            "[LSP] diagnostics service={service_entity} uri={uri} version={version:?} count={}",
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
                            entity: service_entity,
                            uri,
                            version,
                            diagnostics,
                        });
                    }
                }
                R::LogMessage { typ, message } => {
                    streams.log_message.write(LspLogMessage {
                        entity: service_entity,
                        typ,
                        message,
                    });
                }
                R::ShowMessage { typ, message } => {
                    streams.show_message.write(LspShowMessage {
                        entity: service_entity,
                        typ,
                        message,
                    });
                }
                R::Progress { token, value } => {
                    streams.progress.write(LspProgress {
                        entity: service_entity,
                        token,
                        value,
                    });
                }
                R::Telemetry { data } => {
                    streams.telemetry.write(LspTelemetry {
                        entity: service_entity,
                        data,
                    });
                }
                R::LogTrace { message, verbose } => {
                    streams.log_trace.write(LspLogTrace {
                        entity: service_entity,
                        message,
                        verbose,
                    });
                }
                other => {
                    other.trigger_entity_event(
                        service_entity,
                        attached,
                        origins.as_deref_mut(),
                        &mut commands,
                    );
                }
            }
        }
    }
}

fn flush_document_changes(
    mut query: Query<(Entity, &mut LspDocument, Option<&LspServiceRef>), Changed<LspDocument>>,
    mut lsp_requests: MessageWriter<LspRequest>,
) {
    for (entity, mut doc, service_ref) in &mut query {
        let Some((version, changes)) = doc.take_changes() else {
            continue;
        };
        let target = service_ref.map(|s| s.0).unwrap_or(entity);
        lsp_requests.write(LspRequest {
            entity: target,
            origin: None,
            msg: LspMessage::DidChange {
                uri: doc.uri.clone(),
                version,
                changes,
            },
        });
    }
}

fn dispatch_lsp_requests(
    mut requests: ResMut<Messages<LspRequest>>,
    mut clients: Query<(&mut LspClient, Option<&mut LspRequestOrigins>)>,
) {
    for req in requests.drain() {
        let Ok((mut client, mut origins)) = clients.get_mut(req.entity) else {
            info!(
                "[LSP] dispatch_lsp_requests: dropping (entity={} has no LspClient)",
                req.entity,
            );
            continue;
        };
        match &req.msg {
            LspMessage::CancelRequest { id } => {
                if let Some(origins) = origins.as_deref_mut() {
                    origins.cancel(*id);
                }
            }
            LspMessage::Shutdown | LspMessage::Exit => {
                if let Some(origins) = origins.as_deref_mut() {
                    origins.clear();
                }
            }
            _ => {
                if let (Some(origin), Some(id), Some(origins)) =
                    (req.origin, req.msg.request_id(), origins.as_deref_mut())
                {
                    origins.track(id, origin);
                }
            }
        }
        client.send(req.msg);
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
