//! Inbound LSP `Message` streams and `EntityEvent` trigger types.

use bevy_ecs::prelude::*;
use lsp_types::*;

use super::outbound::{CodeActionOrCommand, WorkspaceSymbolResponseItem};

// ── Stream Messages ──────────────────────────────────────────────────────────

/// Diagnostics published by the server for a document URI.
#[derive(Message, Clone, Debug)]
pub struct LspDiagnosticsUpdated {
    pub entity: Entity,
    pub uri: Url,
    pub version: Option<i32>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Log message notification (`window/logMessage`).
#[derive(Message, Clone, Debug)]
pub struct LspLogMessage {
    pub entity: Entity,
    pub typ: MessageType,
    pub message: String,
}

/// User-visible message notification (`window/showMessage`).
#[derive(Message, Clone, Debug)]
pub struct LspShowMessage {
    pub entity: Entity,
    pub typ: MessageType,
    pub message: String,
}

/// Work-done progress update (`$/progress`).
#[derive(Message, Clone, Debug)]
pub struct LspProgress {
    pub entity: Entity,
    pub token: ProgressToken,
    pub value: ProgressParamsValue,
}

/// Telemetry event (`telemetry/event`).
#[derive(Message, Clone, Debug)]
pub struct LspTelemetry {
    pub entity: Entity,
    pub data: serde_json::Value,
}

/// Trace log notification (`$/logTrace`).
#[derive(Message, Clone, Debug)]
pub struct LspLogTrace {
    pub entity: Entity,
    pub message: String,
    pub verbose: Option<String>,
}

// ── Lifecycle EntityEvents ───────────────────────────────────────────────────

/// Emitted when the LSP `initialize` handshake completes.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspServerInitialized {
    pub entity: Entity,
    pub capabilities: ServerCapabilities,
}

/// Emitted when the LSP `initialize` request fails.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspServerInitFailed {
    pub entity: Entity,
    pub message: String,
}

/// Emitted when the language server transport disconnects unexpectedly.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspServerCrashed {
    pub entity: Entity,
}

/// Emitted when the server acknowledges an LSP `shutdown` request.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspShutdownAck {
    pub entity: Entity,
}

/// Server requested clients refresh semantic tokens (`workspace/semanticTokens/refresh`).
#[derive(EntityEvent, Clone, Debug)]
pub struct LspSemanticTokensRefreshRequested {
    pub entity: Entity,
}

/// Server requested clients refresh inlay hints (`workspace/inlayHint/refresh`).
#[derive(EntityEvent, Clone, Debug)]
pub struct LspInlayHintRefreshRequested {
    pub entity: Entity,
}

/// Server requested clients refresh code lenses (`workspace/codeLens/refresh`).
#[derive(EntityEvent, Clone, Debug)]
pub struct LspCodeLensRefreshRequested {
    pub entity: Entity,
}

/// Server requested clients refresh pull diagnostics (`workspace/diagnostic/refresh`).
#[derive(EntityEvent, Clone, Debug)]
pub struct LspDiagnosticsRefreshRequested {
    pub entity: Entity,
}

// ── Inbound Server Requests ──────────────────────────────────────────────────

/// Server requested workspace configuration (`workspace/configuration`).
#[derive(EntityEvent, Clone, Debug)]
pub struct LspConfigurationRequested {
    pub entity: Entity,
    pub request_id: u64,
    pub items: Vec<ConfigurationItem>,
}

/// Server requested the client apply a `WorkspaceEdit` (`workspace/applyEdit`).
#[derive(EntityEvent, Clone, Debug)]
pub struct LspApplyEditRequested {
    pub entity: Entity,
    pub request_id: u64,
    pub label: Option<String>,
    pub edit: WorkspaceEdit,
}

/// Server requested a modal message choice (`window/showMessageRequest`).
#[derive(EntityEvent, Clone, Debug)]
pub struct LspShowMessageRequestRequested {
    pub entity: Entity,
    pub request_id: u64,
    pub typ: MessageType,
    pub message: String,
    pub actions: Option<Vec<MessageActionItem>>,
}

/// Server requested opening/focusing a document (`window/showDocument`).
#[derive(EntityEvent, Clone, Debug)]
pub struct LspShowDocumentRequested {
    pub entity: Entity,
    pub request_id: u64,
    pub uri: Url,
    pub external: Option<bool>,
    pub take_focus: Option<bool>,
    pub selection: Option<Range>,
}

/// Server requested creating a work-done progress token (`window/workDoneProgress/create`).
#[derive(EntityEvent, Clone, Debug)]
pub struct LspWorkDoneProgressCreateRequested {
    pub entity: Entity,
    pub request_id: u64,
    pub token: ProgressToken,
}

/// Server dynamically registered capabilities (`client/registerCapability`).
#[derive(EntityEvent, Clone, Debug)]
pub struct LspRegisterCapabilityRequested {
    pub entity: Entity,
    pub request_id: u64,
    pub registrations: Vec<Registration>,
}

/// Server dynamically unregistered capabilities (`client/unregisterCapability`).
#[derive(EntityEvent, Clone, Debug)]
pub struct LspUnregisterCapabilityRequested {
    pub entity: Entity,
    pub request_id: u64,
    pub unregistrations: Vec<Unregistration>,
}

/// Server requested workspace folders (`workspace/workspaceFolders`).
#[derive(EntityEvent, Clone, Debug)]
pub struct LspWorkspaceFoldersRequested {
    pub entity: Entity,
    pub request_id: u64,
}

// ── Request Replies ──────────────────────────────────────────────────────────

/// Response to `textDocument/completion`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspCompletionResponse {
    pub entity: Entity,
    pub id: u64,
    pub items: Vec<CompletionItem>,
    pub is_incomplete: bool,
}

/// Response to `completionItem/resolve`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspResolvedCompletionItem {
    pub entity: Entity,
    pub id: u64,
    pub item: CompletionItem,
}

/// Response to `textDocument/hover`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspHoverResponse {
    pub entity: Entity,
    pub id: u64,
    pub content: String,
    pub kind: MarkupKind,
    pub range: Option<Range>,
}

/// Response to `textDocument/signatureHelp`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspSignatureHelpResponse {
    pub entity: Entity,
    pub id: u64,
    pub signatures: Vec<SignatureInformation>,
    pub active_signature: Option<u32>,
    pub active_parameter: Option<u32>,
}

/// Response to `textDocument/declaration`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspDeclarationResponse {
    pub entity: Entity,
    pub id: u64,
    pub locations: Vec<Location>,
}

/// Response to `textDocument/definition`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspDefinitionResponse {
    pub entity: Entity,
    pub id: u64,
    pub locations: Vec<Location>,
}

/// Response to `textDocument/typeDefinition`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspTypeDefinitionResponse {
    pub entity: Entity,
    pub id: u64,
    pub locations: Vec<Location>,
}

/// Response to `textDocument/implementation`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspImplementationResponse {
    pub entity: Entity,
    pub id: u64,
    pub locations: Vec<Location>,
}

/// Response to `textDocument/references`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspReferencesResponse {
    pub entity: Entity,
    pub id: u64,
    pub locations: Vec<Location>,
}

/// Response to `textDocument/documentHighlight`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspDocumentHighlightsResponse {
    pub entity: Entity,
    pub id: u64,
    pub highlights: Vec<DocumentHighlight>,
}

/// Response to `textDocument/documentSymbol`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspDocumentSymbolsResponse {
    pub entity: Entity,
    pub id: u64,
    pub flat: Vec<SymbolInformation>,
    pub nested: Vec<DocumentSymbol>,
}

/// Response to `workspace/symbol`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspWorkspaceSymbolsResponse {
    pub entity: Entity,
    pub id: u64,
    pub symbols: Vec<WorkspaceSymbolResponseItem>,
}

/// Response to `workspaceSymbol/resolve`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspResolvedWorkspaceSymbol {
    pub entity: Entity,
    pub id: u64,
    pub symbol: WorkspaceSymbol,
}

/// Response to `textDocument/foldingRange`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspFoldingRangesResponse {
    pub entity: Entity,
    pub id: u64,
    pub ranges: Vec<FoldingRange>,
}

/// Response to `textDocument/selectionRange`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspSelectionRangesResponse {
    pub entity: Entity,
    pub id: u64,
    pub ranges: Vec<SelectionRange>,
}

/// Response to `textDocument/codeAction`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspCodeActionsResponse {
    pub entity: Entity,
    pub id: u64,
    pub actions: Vec<CodeActionOrCommand>,
}

/// Response to `codeAction/resolve`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspResolvedCodeAction {
    pub entity: Entity,
    pub id: u64,
    pub action: CodeAction,
}

/// Response to `textDocument/formatting`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspFormatResponse {
    pub entity: Entity,
    pub id: u64,
    pub edits: Vec<TextEdit>,
}

/// Response to `textDocument/rangeFormatting`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspRangeFormattingResponse {
    pub entity: Entity,
    pub id: u64,
    pub edits: Vec<TextEdit>,
}

/// Response to `textDocument/onTypeFormatting`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspOnTypeFormattingResponse {
    pub entity: Entity,
    pub id: u64,
    pub edits: Vec<TextEdit>,
}

/// Response to `textDocument/willSaveWaitUntil`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspWillSaveWaitUntilResponse {
    pub entity: Entity,
    pub id: u64,
    pub edits: Vec<TextEdit>,
}

/// Response to `textDocument/inlayHint`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspInlayHintsResponse {
    pub entity: Entity,
    pub id: u64,
    pub hints: Vec<InlayHint>,
}

/// Response to `inlayHint/resolve`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspResolvedInlayHint {
    pub entity: Entity,
    pub id: u64,
    pub hint: InlayHint,
}

/// Response to `textDocument/documentLink`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspDocumentLinksResponse {
    pub entity: Entity,
    pub id: u64,
    pub links: Vec<DocumentLink>,
}

/// Response to `documentLink/resolve`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspResolvedDocumentLink {
    pub entity: Entity,
    pub id: u64,
    pub link: DocumentLink,
}

/// Response to `textDocument/documentColor`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspDocumentColorsResponse {
    pub entity: Entity,
    pub id: u64,
    pub colors: Vec<ColorInformation>,
}

/// Response to `textDocument/colorPresentation`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspColorPresentationsResponse {
    pub entity: Entity,
    pub id: u64,
    pub presentations: Vec<ColorPresentation>,
}

/// Response to `textDocument/linkedEditingRange`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspLinkedEditingRangesResponse {
    pub entity: Entity,
    pub id: u64,
    pub ranges: Option<LinkedEditingRanges>,
}

/// Response to `textDocument/moniker`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspMonikersResponse {
    pub entity: Entity,
    pub id: u64,
    pub monikers: Vec<Moniker>,
}

/// Response to `textDocument/prepareRename`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspPrepareRenameResponse {
    pub entity: Entity,
    pub id: u64,
    pub range: Option<Range>,
    pub placeholder: Option<String>,
}

/// Response to `textDocument/rename`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspRenameResponse {
    pub entity: Entity,
    pub id: u64,
    pub edit: Option<WorkspaceEdit>,
}

/// Response to `textDocument/prepareCallHierarchy`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspPrepareCallHierarchyResponse {
    pub entity: Entity,
    pub id: u64,
    pub items: Vec<CallHierarchyItem>,
}

/// Response to `callHierarchy/incomingCalls`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspCallHierarchyIncomingCallsResponse {
    pub entity: Entity,
    pub id: u64,
    pub calls: Vec<CallHierarchyIncomingCall>,
}

/// Response to `callHierarchy/outgoingCalls`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspCallHierarchyOutgoingCallsResponse {
    pub entity: Entity,
    pub id: u64,
    pub calls: Vec<CallHierarchyOutgoingCall>,
}

/// Response to `textDocument/prepareTypeHierarchy`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspPrepareTypeHierarchyResponse {
    pub entity: Entity,
    pub id: u64,
    pub items: Vec<TypeHierarchyItem>,
}

/// Response to `typeHierarchy/supertypes`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspTypeHierarchySupertypesResponse {
    pub entity: Entity,
    pub id: u64,
    pub items: Vec<TypeHierarchyItem>,
}

/// Response to `typeHierarchy/subtypes`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspTypeHierarchySubtypesResponse {
    pub entity: Entity,
    pub id: u64,
    pub items: Vec<TypeHierarchyItem>,
}

/// Response to `textDocument/semanticTokens/full`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspSemanticTokensResponse {
    pub entity: Entity,
    pub id: u64,
    pub result: Option<SemanticTokensResult>,
}

/// Response to `textDocument/semanticTokens/full/delta`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspSemanticTokensDeltaResponse {
    pub entity: Entity,
    pub id: u64,
    pub result: Option<SemanticTokensFullDeltaResult>,
}

/// Response to `textDocument/semanticTokens/range`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspSemanticTokensRangeResponse {
    pub entity: Entity,
    pub id: u64,
    pub result: Option<SemanticTokensRangeResult>,
}

/// Response to `textDocument/diagnostic`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspDocumentDiagnosticResponse {
    pub entity: Entity,
    pub id: u64,
    pub report: DocumentDiagnosticReportResult,
}

/// Response to `workspace/diagnostic`.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspWorkspaceDiagnosticResponse {
    pub entity: Entity,
    pub id: u64,
    pub report: WorkspaceDiagnosticReportResult,
}

/// Emitted when an outbound request fails with an error response or transport error.
#[derive(EntityEvent, Clone, Debug)]
pub struct LspRequestFailed {
    pub entity: Entity,
    pub id: u64,
    pub method: &'static str,
    pub code: Option<i32>,
    pub message: String,
}
