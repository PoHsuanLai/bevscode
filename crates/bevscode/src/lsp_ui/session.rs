//! LSP session wiring — connects a [`CodeEditor`] to an [`bevy_lsp::LspClient`]
//! entity via [`bevy_lsp::LspDocumentOf`].

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use crate::types::CodeEditor;

/// Read-only check of whether the attached [`bevy_lsp::LspClient`] is
/// ready (connected and initialized).
#[derive(SystemParam)]
pub struct LspReady<'w, 's> {
    refs: Query<'w, 's, &'static bevy_lsp::LspDocumentOf, With<CodeEditor>>,
    clients: Query<'w, 's, &'static bevy_lsp::LspClient>,
}

impl LspReady<'_, '_> {
    pub fn is_ready(&self, editor: Entity) -> bool {
        let Ok(doc_of) = self.refs.get(editor) else {
            return false;
        };
        self.clients.get(doc_of.0).is_ok_and(|c| c.is_ready())
    }

    pub fn client_entity(&self, editor: Entity) -> Option<Entity> {
        self.refs.get(editor).ok().map(|r| r.0)
    }
}

/// Spawn a language-server client entity owning the LSP transport and queue an
/// `Initialize` request. Wire editors to this entity with [`attach_lsp`].
#[cfg(not(target_arch = "wasm32"))]
pub fn spawn_language_service(
    commands: &mut Commands,
    lsp_requests: &mut MessageWriter<bevy_lsp::LspRequest>,
    command: &str,
    args: &[&str],
    root_uri: lsp_types::Url,
    capabilities: lsp_types::ClientCapabilities,
) -> Entity {
    let mut client = bevy_lsp::LspClient::new();
    client.start(command, args);

    let client_entity = commands.spawn(client).id();

    lsp_requests.write(bevy_lsp::LspRequest::direct(
        client_entity,
        bevy_lsp::LspOutbound::Initialize {
            root_uri,
            capabilities: Box::new(capabilities),
        },
    ));

    client_entity
}

/// Wire a [`CodeEditor`] entity to an LSP client entity. Inserts
/// [`LspDocument`](bevy_lsp::LspDocument) and
/// [`LspDocumentOf`](bevy_lsp::LspDocumentOf), then sends a
/// `textDocument/didOpen` notification.
pub fn attach_lsp(
    commands: &mut Commands,
    lsp_requests: &mut MessageWriter<bevy_lsp::LspRequest>,
    editor: Entity,
    client_entity: Entity,
    uri: lsp_types::Url,
    language_id: impl Into<bevy_lsp::LspLanguageId>,
    text: String,
) {
    let language_id: bevy_lsp::LspLanguageId = language_id.into();
    commands.entity(editor).insert((
        bevy_lsp::LspDocument::new(uri.clone(), language_id.clone()),
        bevy_lsp::LspDocumentOf(client_entity),
    ));

    lsp_requests.write(bevy_lsp::LspRequest::direct(
        client_entity,
        bevy_lsp::LspOutbound::DidOpen {
            uri,
            language_id,
            version: bevy_lsp::LspDocumentVersion::INITIAL,
            text,
        },
    ));
}

type ChangedClientCapsQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static bevy_lsp::LspServerCapabilities,
        &'static bevy_lsp::LspAttachedDocuments,
    ),
    Changed<bevy_lsp::LspServerCapabilities>,
>;
type AddedLspDocumentOfQuery<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static bevy_lsp::LspDocumentOf),
    (With<CodeEditor>, Added<bevy_lsp::LspDocumentOf>),
>;

/// Syncs [`bevy_lsp::LspServerCapabilities`] from a client entity to its
/// attached editors when capabilities change or when a new link attaches.
pub(crate) fn sync_capabilities_from_service(
    mut commands: Commands,
    changed_clients: ChangedClientCapsQuery,
    new_refs: AddedLspDocumentOfQuery,
    all_clients: Query<&bevy_lsp::LspServerCapabilities>,
    editors: Query<(), With<CodeEditor>>,
) {
    for (caps, attached) in &changed_clients {
        for editor in attached.iter() {
            if editors.get(editor).is_ok() {
                commands.entity(editor).insert(caps.clone());
            }
        }
    }
    for (editor, doc_of) in &new_refs {
        if let Ok(caps) = all_clients.get(doc_of.0) {
            commands.entity(editor).insert(caps.clone());
        }
    }
}

/// Inserts missing LSP UI state components when [`bevy_lsp::LspDocumentOf`] is
/// added to a [`CodeEditor`].
pub(crate) fn init_lsp_components_on_document_of(
    trigger: On<Add<bevy_lsp::LspDocumentOf>>,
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
        crate::plugin::DocumentHighlightRects::default(),
    ));
}

/// Triggered by the app on an editor after it wrote the editor's text to its
/// file, so the language server hears `textDocument/didSave`. Saving is the
/// app's job; this only tells the server.
#[derive(EntityEvent, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Clone, Debug, PartialEq)]
pub struct DocumentSaved {
    /// The editor whose document was saved.
    pub entity: Entity,
}

type SavedDocumentQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static bevy_lsp::LspDocument,
        Option<&'static bevy_lsp::LspDocumentOf>,
        &'static crate::text_view::InstancedText<bevy_instanced_text_editor::RopeBuffer>,
        Option<&'static bevy_lsp::LspServerCapabilities>,
    ),
    With<CodeEditor>,
>;

/// Send `textDocument/didSave` for a [`DocumentSaved`], with the text when
/// the server asked for it.
pub(crate) fn on_document_saved(
    trigger: On<DocumentSaved>,
    editors: SavedDocumentQuery,
    mut lsp_requests: MessageWriter<bevy_lsp::LspRequest>,
) {
    let entity = trigger.event().entity;
    let Ok((doc, doc_of, buffer, caps)) = editors.get(entity) else {
        return;
    };
    let text = caps
        .is_some_and(bevy_lsp::LspServerCapabilities::save_includes_text)
        .then(|| buffer.rope().to_string());
    lsp_requests.write(bevy_lsp::LspRequest::direct(
        doc_of.map_or(entity, |d| d.0),
        bevy_lsp::LspOutbound::DidSave {
            uri: doc.uri.clone(),
            text,
        },
    ));
}

/// Send `textDocument/didClose` to the server an editor leaves: when its
/// [`bevy_lsp::LspDocumentOf`] is removed or replaced, or the editor is
/// despawned. The pair of [`attach_lsp`]'s `didOpen`.
pub(crate) fn close_document_on_detach(
    trigger: On<Discard<bevy_lsp::LspDocumentOf>>,
    editors: Query<(&bevy_lsp::LspDocument, &bevy_lsp::LspDocumentOf), With<CodeEditor>>,
    mut lsp_requests: MessageWriter<bevy_lsp::LspRequest>,
) {
    let Ok((doc, doc_of)) = editors.get(trigger.entity) else {
        return;
    };
    lsp_requests.write(bevy_lsp::LspRequest::direct(
        doc_of.0,
        bevy_lsp::LspOutbound::DidClose {
            uri: doc.uri.clone(),
        },
    ));
}
