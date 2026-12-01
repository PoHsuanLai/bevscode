//! Outgoing messages to the language server and shared payload types.

use bevy_ecs::prelude::*;
use lsp_types::*;
use serde::{Deserialize, Serialize};

use crate::routing::LspServiceRef;

/// Outgoing message to the language server.
///
/// Request variants carry a client-allocated `id: u64` echoed back on their
/// reply; notification variants are fire-and-forget. Inbound server-to-client
/// reply variants (`Respond*`) carry `request_id: u64` matching the inbound
/// `*Requested` event.
#[derive(Debug, Clone)]
pub enum LspMessage {
    Initialize {
        root_uri: Url,
        capabilities: Box<ClientCapabilities>,
    },

    CancelRequest {
        id: u64,
    },

    DidOpen {
        uri: Url,
        language_id: String,
        version: i32,
        text: String,
    },

    DidChange {
        uri: Url,
        version: i32,
        changes: Vec<TextDocumentContentChangeEvent>,
    },

    /// `text` is only `Some` when the server's `save.includeText` is `true`.
    DidSave {
        uri: Url,
        text: Option<String>,
    },

    DidClose {
        uri: Url,
    },

    WillSave {
        uri: Url,
        reason: TextDocumentSaveReason,
    },

    WillSaveWaitUntil {
        uri: Url,
        reason: TextDocumentSaveReason,
        id: u64,
    },

    DidChangeConfiguration {
        settings: serde_json::Value,
    },

    DidChangeWatchedFiles {
        changes: Vec<FileEvent>,
    },

    DidChangeWorkspaceFolders {
        event: WorkspaceFoldersChangeEvent,
    },

    Completion {
        uri: Url,
        position: Position,
        id: u64,
    },

    ResolveCompletionItem {
        item: Box<CompletionItem>,
        id: u64,
    },

    Hover {
        uri: Url,
        position: Position,
        id: u64,
    },

    SignatureHelp {
        uri: Url,
        position: Position,
        id: u64,
    },

    GotoDeclaration {
        uri: Url,
        position: Position,
        id: u64,
    },

    GotoDefinition {
        uri: Url,
        position: Position,
        id: u64,
    },

    GotoTypeDefinition {
        uri: Url,
        position: Position,
        id: u64,
    },

    GotoImplementation {
        uri: Url,
        position: Position,
        id: u64,
    },

    References {
        uri: Url,
        position: Position,
        id: u64,
    },

    DocumentHighlight {
        uri: Url,
        position: Position,
        id: u64,
    },

    DocumentSymbol {
        uri: Url,
        id: u64,
    },

    WorkspaceSymbol {
        query: String,
        id: u64,
    },

    WorkspaceSymbolResolve {
        symbol: WorkspaceSymbol,
        id: u64,
    },

    FoldingRange {
        uri: Url,
        id: u64,
    },

    SelectionRange {
        uri: Url,
        positions: Vec<Position>,
        id: u64,
    },

    CodeAction {
        uri: Url,
        range: Range,
        diagnostics: Vec<Diagnostic>,
        id: u64,
    },

    CodeActionResolve {
        action: Box<CodeAction>,
        id: u64,
    },

    Format {
        uri: Url,
        options: FormattingOptions,
        id: u64,
    },

    RangeFormatting {
        uri: Url,
        range: Range,
        options: FormattingOptions,
        id: u64,
    },

    OnTypeFormatting {
        uri: Url,
        position: Position,
        ch: String,
        options: FormattingOptions,
        id: u64,
    },

    ExecuteCommand {
        command: String,
        arguments: Option<Vec<serde_json::Value>>,
    },

    InlayHint {
        uri: Url,
        range: Range,
        id: u64,
    },

    InlayHintResolve {
        hint: InlayHint,
        id: u64,
    },

    DocumentLink {
        uri: Url,
        id: u64,
    },

    DocumentLinkResolve {
        link: DocumentLink,
        id: u64,
    },

    DocumentColor {
        uri: Url,
        id: u64,
    },

    ColorPresentation {
        uri: Url,
        color: lsp_types::Color,
        range: Range,
        id: u64,
    },

    LinkedEditingRange {
        uri: Url,
        position: Position,
        id: u64,
    },

    Moniker {
        uri: Url,
        position: Position,
        id: u64,
    },

    PrepareRename {
        uri: Url,
        position: Position,
        id: u64,
    },

    Rename {
        uri: Url,
        position: Position,
        new_name: String,
        id: u64,
    },

    PrepareCallHierarchy {
        uri: Url,
        position: Position,
        id: u64,
    },

    CallHierarchyIncomingCalls {
        item: CallHierarchyItem,
        id: u64,
    },

    CallHierarchyOutgoingCalls {
        item: CallHierarchyItem,
        id: u64,
    },

    PrepareTypeHierarchy {
        uri: Url,
        position: Position,
        id: u64,
    },

    TypeHierarchySupertypes {
        item: TypeHierarchyItem,
        id: u64,
    },

    TypeHierarchySubtypes {
        item: TypeHierarchyItem,
        id: u64,
    },

    SemanticTokensFull {
        uri: Url,
        id: u64,
    },

    SemanticTokensFullDelta {
        uri: Url,
        previous_result_id: String,
        id: u64,
    },

    SemanticTokensRange {
        uri: Url,
        range: Range,
        id: u64,
    },

    DocumentDiagnostic {
        uri: Url,
        identifier: Option<String>,
        previous_result_id: Option<String>,
        id: u64,
    },

    WorkspaceDiagnostic {
        identifier: Option<String>,
        previous_result_ids: Vec<PreviousResultId>,
        id: u64,
    },

    /// `items` must match the order of the server's `workspace/configuration` request.
    RespondConfiguration {
        request_id: u64,
        items: Vec<serde_json::Value>,
    },

    RespondApplyEdit {
        request_id: u64,
        response: ApplyWorkspaceEditResponse,
    },

    RespondShowMessageRequest {
        request_id: u64,
        action: Option<MessageActionItem>,
    },

    RespondShowDocument {
        request_id: u64,
        success: bool,
    },

    RespondWorkDoneProgressCreate {
        request_id: u64,
    },

    RespondRegisterCapability {
        request_id: u64,
    },

    RespondUnregisterCapability {
        request_id: u64,
    },

    RespondWorkspaceFolders {
        request_id: u64,
        folders: Option<Vec<WorkspaceFolder>>,
    },

    WorkDoneProgressCancel {
        token: ProgressToken,
    },

    Shutdown,

    Exit,
}

impl LspMessage {
    /// Returns the client-allocated request ID, if this is a
    /// client-to-server request (not a notification or inbound reply).
    pub fn request_id(&self) -> Option<u64> {
        match self {
            Self::Completion { id, .. }
            | Self::ResolveCompletionItem { id, .. }
            | Self::Hover { id, .. }
            | Self::SignatureHelp { id, .. }
            | Self::GotoDeclaration { id, .. }
            | Self::GotoDefinition { id, .. }
            | Self::GotoTypeDefinition { id, .. }
            | Self::GotoImplementation { id, .. }
            | Self::References { id, .. }
            | Self::DocumentHighlight { id, .. }
            | Self::DocumentSymbol { id, .. }
            | Self::WorkspaceSymbol { id, .. }
            | Self::WorkspaceSymbolResolve { id, .. }
            | Self::FoldingRange { id, .. }
            | Self::SelectionRange { id, .. }
            | Self::CodeAction { id, .. }
            | Self::CodeActionResolve { id, .. }
            | Self::Format { id, .. }
            | Self::RangeFormatting { id, .. }
            | Self::OnTypeFormatting { id, .. }
            | Self::WillSaveWaitUntil { id, .. }
            | Self::InlayHint { id, .. }
            | Self::InlayHintResolve { id, .. }
            | Self::DocumentLink { id, .. }
            | Self::DocumentLinkResolve { id, .. }
            | Self::DocumentColor { id, .. }
            | Self::ColorPresentation { id, .. }
            | Self::LinkedEditingRange { id, .. }
            | Self::Moniker { id, .. }
            | Self::PrepareRename { id, .. }
            | Self::Rename { id, .. }
            | Self::PrepareCallHierarchy { id, .. }
            | Self::CallHierarchyIncomingCalls { id, .. }
            | Self::CallHierarchyOutgoingCalls { id, .. }
            | Self::PrepareTypeHierarchy { id, .. }
            | Self::TypeHierarchySupertypes { id, .. }
            | Self::TypeHierarchySubtypes { id, .. }
            | Self::SemanticTokensFull { id, .. }
            | Self::SemanticTokensFullDelta { id, .. }
            | Self::SemanticTokensRange { id, .. }
            | Self::DocumentDiagnostic { id, .. }
            | Self::WorkspaceDiagnostic { id, .. } => Some(*id),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CodeActionOrCommand {
    Action(Box<CodeAction>),
    Command(lsp_types::Command),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WorkspaceSymbolResponseItem {
    Symbol(WorkspaceSymbol),
    Information(SymbolInformation),
}

/// Outbound LSP message queued for [`crate::LspPlugin`] dispatch.
#[derive(Message, Clone, Debug)]
pub struct LspRequest {
    /// Entity carrying the [`crate::LspClient`] that should handle this
    /// request.
    pub entity: Entity,
    /// If set and the target entity has [`crate::LspRequestOrigins`],
    /// responses for this request will target `origin` instead of `entity`.
    pub origin: Option<Entity>,
    pub msg: LspMessage,
}

impl LspRequest {
    /// Builds an [`LspRequest`] routed through `service_ref` when present,
    /// setting `origin` to `requester` so replies target the caller.
    pub fn routed(entity: Entity, service_ref: Option<&LspServiceRef>, msg: LspMessage) -> Self {
        match service_ref {
            Some(s) => Self {
                entity: s.0,
                origin: Some(entity),
                msg,
            },
            None => Self {
                entity,
                origin: None,
                msg,
            },
        }
    }
}
