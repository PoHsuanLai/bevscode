//! LSP session wiring — connects a [`CodeEditor`] to a `LanguageService`
//! entity via [`bevy_lsp::LspServiceRef`].

use std::sync::atomic::{AtomicU64, Ordering};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use crate::types::CodeEditor;

static NEXT_REQUEST_ID: AtomicU64 = AtomicU64::new(1);

/// Returns a monotonic, non-zero LSP request ID.
pub(crate) fn next_lsp_request_id() -> u64 {
    NEXT_REQUEST_ID.fetch_add(1, Ordering::Relaxed)
}

/// Read-only check of whether the service's [`bevy_lsp::LspClient`] is
/// ready (connected and initialized).
#[derive(SystemParam)]
pub struct LspReady<'w, 's> {
    refs: Query<'w, 's, &'static bevy_lsp::LspServiceRef, With<CodeEditor>>,
    clients: Query<'w, 's, &'static bevy_lsp::LspClient>,
}

impl LspReady<'_, '_> {
    pub fn is_ready(&self, editor: Entity) -> bool {
        let Ok(service_ref) = self.refs.get(editor) else {
            return false;
        };
        self.clients.get(service_ref.0).is_ok_and(|c| c.is_ready())
    }

    pub fn service_entity(&self, editor: Entity) -> Option<Entity> {
        self.refs.get(editor).ok().map(|r| r.0)
    }
}

/// Builds an [`LspRequest`](bevy_lsp::LspRequest) that routes through
/// [`bevy_lsp::LspServiceRef`] when present.
#[inline]
pub fn lsp_request(
    editor: Entity,
    service_ref: Option<&bevy_lsp::LspServiceRef>,
    msg: bevy_lsp::LspMessage,
) -> bevy_lsp::LspRequest {
    bevy_lsp::LspRequest::routed(editor, service_ref, msg)
}

/// Spawn a `LanguageService` entity that owns the LSP transport.
///
/// Starts the language server process, spawns an entity with
/// [`LspClient`](bevy_lsp::LspClient) (which automatically requires
/// [`ServerCapabilities`](bevy_lsp::ServerCapabilities) and
/// [`LspRequestOrigins`](bevy_lsp::LspRequestOrigins)), then queues an
/// `Initialize` request. Returns the service entity.
///
/// Wire editors to this service with [`attach_lsp`].
#[cfg(not(target_arch = "wasm32"))]
pub fn spawn_language_service(
    commands: &mut Commands,
    lsp_w: &mut MessageWriter<bevy_lsp::LspRequest>,
    command: &str,
    args: &[&str],
    root_uri: lsp_types::Url,
    capabilities: lsp_types::ClientCapabilities,
) -> std::io::Result<Entity> {
    let mut client = bevy_lsp::LspClient::new();
    client.start(command, args);

    let service = commands.spawn(client).id();

    lsp_w.write(bevy_lsp::LspRequest {
        entity: service,
        origin: None,
        msg: bevy_lsp::LspMessage::Initialize {
            root_uri,
            capabilities: Box::new(capabilities),
        },
    });

    Ok(service)
}

/// Wire a [`CodeEditor`] entity to a `LanguageService`. Inserts
/// [`LspDocument`](bevy_lsp::LspDocument) and
/// [`LspServiceRef`](bevy_lsp::LspServiceRef), then sends a
/// `textDocument/didOpen` notification.
///
/// The `init_lsp_components_on_service_ref` observer inserts any missing
/// LSP UI state components on the editor entity.
pub fn attach_lsp(
    commands: &mut Commands,
    lsp_w: &mut MessageWriter<bevy_lsp::LspRequest>,
    editor: Entity,
    service: Entity,
    uri: lsp_types::Url,
    language_id: &str,
    text: String,
) {
    commands.entity(editor).insert((
        bevy_lsp::LspDocument::new(uri.clone(), language_id),
        bevy_lsp::LspServiceRef(service),
    ));

    lsp_w.write(bevy_lsp::LspRequest {
        entity: service,
        origin: None,
        msg: bevy_lsp::LspMessage::DidOpen {
            uri,
            language_id: language_id.to_string(),
            version: 1,
            text,
        },
    });
}

type ChangedServiceCapsQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static bevy_lsp::ServerCapabilities,
        &'static bevy_lsp::LspAttachedDocuments,
    ),
    Changed<bevy_lsp::ServerCapabilities>,
>;
type AddedLspServiceRefQuery<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static bevy_lsp::LspServiceRef),
    (With<CodeEditor>, Added<bevy_lsp::LspServiceRef>),
>;

/// Syncs [`bevy_lsp::ServerCapabilities`] from a service entity to its
/// attached editors when capabilities change or when a new service ref attaches.
pub(crate) fn sync_capabilities_from_service(
    mut commands: Commands,
    changed_services: ChangedServiceCapsQuery,
    new_refs: AddedLspServiceRefQuery,
    all_services: Query<&bevy_lsp::ServerCapabilities>,
    editors: Query<(), With<CodeEditor>>,
) {
    for (caps, attached) in &changed_services {
        for editor in attached.iter() {
            if editors.get(editor).is_ok() {
                commands.entity(editor).insert(caps.clone());
            }
        }
    }
    for (editor, service_ref) in &new_refs {
        if let Ok(caps) = all_services.get(service_ref.0) {
            commands.entity(editor).insert(caps.clone());
        }
    }
}

/// Inserts all missing LSP UI state components when
/// [`bevy_lsp::LspServiceRef`] is added to a [`CodeEditor`].
pub(crate) fn init_lsp_components_on_service_ref(
    trigger: On<Add, bevy_lsp::LspServiceRef>,
    mut commands: Commands,
    editors: Query<(), With<CodeEditor>>,
) {
    let entity = trigger.entity;
    if editors.get(entity).is_err() {
        return;
    }
    commands.entity(entity).insert_if_new((
        crate::settings::DiagnosticColors::default(),
        crate::settings::Suggest::default(),
        crate::settings::LspConfig::default(),
        crate::lsp_ui::completion::LspCompletionPopup::default(),
        crate::lsp_ui::state::LspHoverPopup::default(),
        crate::lsp_ui::state::LspSignatureHelpPopup::default(),
        crate::lsp_ui::state::LspCodeActionsPopup::default(),
        crate::lsp_ui::state::LspInlayHints::default(),
        crate::lsp_ui::state::LspDocumentHighlights::default(),
        crate::lsp_ui::state::LspRenamePopup::default(),
        crate::lsp_ui::state::LspDebounceTimers::default(),
        crate::lsp_ui::state::LspDidChangeBatcher::default(),
    ));
    commands.entity(entity).insert_if_new((
        crate::lsp_ui::state::TabstopSession::default(),
        crate::lsp_ui::lifecycle::HoverLifecycle::default(),
        crate::lsp_ui::lifecycle::CompletionLifecycle::default(),
        crate::lsp_ui::lifecycle::SignatureLifecycle::default(),
        crate::lsp_ui::lifecycle::CodeActionsLifecycle::default(),
        crate::lsp_ui::lifecycle::RenameLifecycle::default(),
        crate::plugin::DiagnosticUnderlineRects::default(),
    ));
}
