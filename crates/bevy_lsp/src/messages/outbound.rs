//! Outgoing LSP traffic payloads and the queued [`LspRequest`] Bevy `Message`.

use bevy_ecs::prelude::*;
use lsp_types::*;
use serde::{Deserialize, Serialize};

use crate::routing::LspDocumentOf;
use crate::types::{
    LspDocumentVersion, LspInboundRequestId, LspLanguageId, LspMethod, LspRequestId,
};

/// Outgoing client-to-server LSP command, notification, request, or inbound-request reply.
///
/// Request variants carry a typed [`LspRequestId`] echoed back on their response
/// `EntityEvent`; notification variants are fire-and-forget. Inbound server-to-client
/// reply variants (`Respond*`) carry [`LspInboundRequestId`] matching the inbound
/// `*Requested` event.
#[derive(Debug, Clone)]
pub enum LspOutbound {
    Initialize {
        root_uri: Url,
        capabilities: Box<ClientCapabilities>,
    },

    CancelRequest {
        id: LspRequestId,
    },

    DidOpen {
        uri: Url,
        language_id: LspLanguageId,
        version: LspDocumentVersion,
        text: String,
    },

    DidChange {
        uri: Url,
        version: LspDocumentVersion,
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
        id: LspRequestId,
    },

    DidChangeConfiguration {
        settings: serde_json::Value,
    },

    DidChangeWatchedFiles {
        changes: Vec<FileEvent>,
    },

    DidChangeWorkspaceFolders {
        event: Box<WorkspaceFoldersChangeEvent>,
    },

    Completion {
        uri: Url,
        position: Position,
        id: LspRequestId,
    },

    ResolveCompletionItem {
        item: Box<CompletionItem>,
        id: LspRequestId,
    },

    Hover {
        uri: Url,
        position: Position,
        id: LspRequestId,
    },

    SignatureHelp {
        uri: Url,
        position: Position,
        id: LspRequestId,
    },

    GotoDeclaration {
        uri: Url,
        position: Position,
        id: LspRequestId,
    },

    GotoDefinition {
        uri: Url,
        position: Position,
        id: LspRequestId,
    },

    GotoTypeDefinition {
        uri: Url,
        position: Position,
        id: LspRequestId,
    },

    GotoImplementation {
        uri: Url,
        position: Position,
        id: LspRequestId,
    },

    References {
        uri: Url,
        position: Position,
        id: LspRequestId,
    },

    DocumentHighlight {
        uri: Url,
        position: Position,
        id: LspRequestId,
    },

    DocumentSymbol {
        uri: Url,
        id: LspRequestId,
    },

    WorkspaceSymbol {
        query: String,
        id: LspRequestId,
    },

    WorkspaceSymbolResolve {
        symbol: Box<WorkspaceSymbol>,
        id: LspRequestId,
    },

    FoldingRange {
        uri: Url,
        id: LspRequestId,
    },

    SelectionRange {
        uri: Url,
        positions: Vec<Position>,
        id: LspRequestId,
    },

    CodeAction {
        uri: Url,
        range: Range,
        diagnostics: Vec<Diagnostic>,
        id: LspRequestId,
    },

    CodeActionResolve {
        action: Box<CodeAction>,
        id: LspRequestId,
    },

    Formatting {
        uri: Url,
        options: FormattingOptions,
        id: LspRequestId,
    },

    RangeFormatting {
        uri: Url,
        range: Range,
        options: FormattingOptions,
        id: LspRequestId,
    },

    OnTypeFormatting {
        uri: Url,
        position: Position,
        ch: String,
        options: FormattingOptions,
        id: LspRequestId,
    },

    ExecuteCommand {
        command: String,
        arguments: Vec<serde_json::Value>,
        id: LspRequestId,
    },

    InlayHint {
        uri: Url,
        range: Range,
        id: LspRequestId,
    },

    InlayHintResolve {
        hint: Box<InlayHint>,
        id: LspRequestId,
    },

    DocumentLink {
        uri: Url,
        id: LspRequestId,
    },

    DocumentLinkResolve {
        link: Box<DocumentLink>,
        id: LspRequestId,
    },

    DocumentColor {
        uri: Url,
        id: LspRequestId,
    },

    ColorPresentation {
        uri: Url,
        color: lsp_types::Color,
        range: Range,
        id: LspRequestId,
    },

    LinkedEditingRange {
        uri: Url,
        position: Position,
        id: LspRequestId,
    },

    Moniker {
        uri: Url,
        position: Position,
        id: LspRequestId,
    },

    PrepareRename {
        uri: Url,
        position: Position,
        id: LspRequestId,
    },

    Rename {
        uri: Url,
        position: Position,
        new_name: String,
        id: LspRequestId,
    },

    PrepareCallHierarchy {
        uri: Url,
        position: Position,
        id: LspRequestId,
    },

    CallHierarchyIncomingCalls {
        item: Box<CallHierarchyItem>,
        id: LspRequestId,
    },

    CallHierarchyOutgoingCalls {
        item: Box<CallHierarchyItem>,
        id: LspRequestId,
    },

    PrepareTypeHierarchy {
        uri: Url,
        position: Position,
        id: LspRequestId,
    },

    TypeHierarchySupertypes {
        item: Box<TypeHierarchyItem>,
        id: LspRequestId,
    },

    TypeHierarchySubtypes {
        item: Box<TypeHierarchyItem>,
        id: LspRequestId,
    },

    SemanticTokensFull {
        uri: Url,
        id: LspRequestId,
    },

    SemanticTokensFullDelta {
        uri: Url,
        previous_result_id: String,
        id: LspRequestId,
    },

    SemanticTokensRange {
        uri: Url,
        range: Range,
        id: LspRequestId,
    },

    DocumentDiagnostic {
        uri: Url,
        identifier: Option<String>,
        previous_result_id: Option<String>,
        id: LspRequestId,
    },

    WorkspaceDiagnostic {
        identifier: Option<String>,
        previous_result_ids: Vec<PreviousResultId>,
        id: LspRequestId,
    },

    /// `items` must match the order of the server's `workspace/configuration` request.
    RespondConfiguration {
        request_id: LspInboundRequestId,
        items: Vec<serde_json::Value>,
    },

    RespondApplyEdit {
        request_id: LspInboundRequestId,
        response: ApplyWorkspaceEditResponse,
    },

    RespondShowMessageRequest {
        request_id: LspInboundRequestId,
        action: Option<MessageActionItem>,
    },

    RespondShowDocument {
        request_id: LspInboundRequestId,
        success: bool,
    },

    RespondWorkDoneProgressCreate {
        request_id: LspInboundRequestId,
    },

    RespondRegisterCapability {
        request_id: LspInboundRequestId,
    },

    RespondUnregisterCapability {
        request_id: LspInboundRequestId,
    },

    RespondWorkspaceFolders {
        request_id: LspInboundRequestId,
        folders: Option<Vec<WorkspaceFolder>>,
    },

    WorkDoneProgressCancel {
        token: ProgressToken,
    },

    Shutdown,

    Exit,
}

impl LspOutbound {
    /// Returns the client-allocated request ID, if this is a client-to-server
    /// request carrying one (not a notification or inbound reply).
    pub fn request_id(&self) -> Option<LspRequestId> {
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
            | Self::Formatting { id, .. }
            | Self::RangeFormatting { id, .. }
            | Self::OnTypeFormatting { id, .. }
            | Self::ExecuteCommand { id, .. }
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

    /// Returns the typed [`LspMethod`] for client-to-server requests/notifications,
    /// or `None` for inbound server-request replies.
    pub const fn method(&self) -> Option<LspMethod> {
        Some(match self {
            Self::Initialize { .. } => LspMethod::Initialize,
            Self::CancelRequest { .. } => LspMethod::CancelRequest,
            Self::Shutdown => LspMethod::Shutdown,
            Self::Exit => LspMethod::Exit,
            Self::DidOpen { .. } => LspMethod::DidOpen,
            Self::DidChange { .. } => LspMethod::DidChange,
            Self::DidSave { .. } => LspMethod::DidSave,
            Self::DidClose { .. } => LspMethod::DidClose,
            Self::WillSave { .. } => LspMethod::WillSave,
            Self::WillSaveWaitUntil { .. } => LspMethod::WillSaveWaitUntil,
            Self::DidChangeConfiguration { .. } => LspMethod::DidChangeConfiguration,
            Self::DidChangeWatchedFiles { .. } => LspMethod::DidChangeWatchedFiles,
            Self::DidChangeWorkspaceFolders { .. } => LspMethod::DidChangeWorkspaceFolders,
            Self::Completion { .. } => LspMethod::Completion,
            Self::ResolveCompletionItem { .. } => LspMethod::ResolveCompletionItem,
            Self::Hover { .. } => LspMethod::Hover,
            Self::SignatureHelp { .. } => LspMethod::SignatureHelp,
            Self::GotoDeclaration { .. } => LspMethod::GotoDeclaration,
            Self::GotoDefinition { .. } => LspMethod::GotoDefinition,
            Self::GotoTypeDefinition { .. } => LspMethod::GotoTypeDefinition,
            Self::GotoImplementation { .. } => LspMethod::GotoImplementation,
            Self::References { .. } => LspMethod::References,
            Self::DocumentHighlight { .. } => LspMethod::DocumentHighlight,
            Self::DocumentSymbol { .. } => LspMethod::DocumentSymbol,
            Self::WorkspaceSymbol { .. } => LspMethod::WorkspaceSymbol,
            Self::WorkspaceSymbolResolve { .. } => LspMethod::WorkspaceSymbolResolve,
            Self::FoldingRange { .. } => LspMethod::FoldingRange,
            Self::SelectionRange { .. } => LspMethod::SelectionRange,
            Self::CodeAction { .. } => LspMethod::CodeAction,
            Self::CodeActionResolve { .. } => LspMethod::CodeActionResolve,
            Self::Formatting { .. } => LspMethod::Formatting,
            Self::RangeFormatting { .. } => LspMethod::RangeFormatting,
            Self::OnTypeFormatting { .. } => LspMethod::OnTypeFormatting,
            Self::ExecuteCommand { .. } => LspMethod::ExecuteCommand,
            Self::InlayHint { .. } => LspMethod::InlayHint,
            Self::InlayHintResolve { .. } => LspMethod::InlayHintResolve,
            Self::DocumentLink { .. } => LspMethod::DocumentLink,
            Self::DocumentLinkResolve { .. } => LspMethod::DocumentLinkResolve,
            Self::DocumentColor { .. } => LspMethod::DocumentColor,
            Self::ColorPresentation { .. } => LspMethod::ColorPresentation,
            Self::LinkedEditingRange { .. } => LspMethod::LinkedEditingRange,
            Self::Moniker { .. } => LspMethod::Moniker,
            Self::PrepareRename { .. } => LspMethod::PrepareRename,
            Self::Rename { .. } => LspMethod::Rename,
            Self::PrepareCallHierarchy { .. } => LspMethod::PrepareCallHierarchy,
            Self::CallHierarchyIncomingCalls { .. } => LspMethod::CallHierarchyIncomingCalls,
            Self::CallHierarchyOutgoingCalls { .. } => LspMethod::CallHierarchyOutgoingCalls,
            Self::PrepareTypeHierarchy { .. } => LspMethod::PrepareTypeHierarchy,
            Self::TypeHierarchySupertypes { .. } => LspMethod::TypeHierarchySupertypes,
            Self::TypeHierarchySubtypes { .. } => LspMethod::TypeHierarchySubtypes,
            Self::SemanticTokensFull { .. } => LspMethod::SemanticTokensFull,
            Self::SemanticTokensFullDelta { .. } => LspMethod::SemanticTokensFullDelta,
            Self::SemanticTokensRange { .. } => LspMethod::SemanticTokensRange,
            Self::DocumentDiagnostic { .. } => LspMethod::DocumentDiagnostic,
            Self::WorkspaceDiagnostic { .. } => LspMethod::WorkspaceDiagnostic,
            Self::WorkDoneProgressCancel { .. } => LspMethod::WorkDoneProgressCancel,
            Self::RespondConfiguration { .. }
            | Self::RespondApplyEdit { .. }
            | Self::RespondShowMessageRequest { .. }
            | Self::RespondShowDocument { .. }
            | Self::RespondWorkDoneProgressCreate { .. }
            | Self::RespondRegisterCapability { .. }
            | Self::RespondUnregisterCapability { .. }
            | Self::RespondWorkspaceFolders { .. } => return None,
        })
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

/// Outbound LSP traffic item queued for [`crate::LspPlugin`] dispatch.
#[derive(Message, Clone, Debug)]
pub struct LspRequest {
    /// Entity carrying the [`crate::LspClient`] that should handle this item.
    pub client: Entity,
    /// If set and `client` carries [`crate::LspRequestOrigins`], responses for
    /// this request target `origin` instead of `client`.
    pub origin: Option<Entity>,
    pub payload: LspOutbound,
}

impl LspRequest {
    /// Targets `client` directly (responses trigger on `client`).
    pub fn direct(client: Entity, payload: LspOutbound) -> Self {
        Self {
            client,
            origin: None,
            payload,
        }
    }

    /// Routes through `document_of` when present, setting `origin` to
    /// `requester` so replies target the caller.
    pub fn routed(
        requester: Entity,
        document_of: Option<&LspDocumentOf>,
        payload: LspOutbound,
    ) -> Self {
        match document_of {
            Some(link) => Self {
                client: link.0,
                origin: Some(requester),
                payload,
            },
            None => Self::direct(requester, payload),
        }
    }
}
