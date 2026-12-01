//! Internal transport response enum with derived entity dispatch.

use bevy_lsp_macros::LspDispatch;
use lsp_types::*;

use crate::error::LspProtocolError;
use crate::types::LspDocumentVersion;

use super::events::*;

/// Incoming message from the language server over the internal transport channel.
#[derive(Debug, Clone, LspDispatch)]
pub(crate) enum LspResponse {
    // ── Handled directly by `plugin::drain_lsp_responses` ────────────────────
    #[local]
    Initialized {
        capabilities: Box<ServerCapabilities>,
    },
    #[local]
    InitFailed { error: LspProtocolError },
    #[local]
    Diagnostics {
        uri: Url,
        version: Option<LspDocumentVersion>,
        diagnostics: Vec<Diagnostic>,
    },
    #[local]
    LogMessage { typ: MessageType, message: String },
    #[local]
    ShowMessage { typ: MessageType, message: String },
    #[local]
    Progress {
        token: ProgressToken,
        value: ProgressParamsValue,
    },
    #[local]
    Telemetry { data: serde_json::Value },
    #[local]
    LogTrace {
        message: String,
        verbose: Option<String>,
    },

    // ── Broadcast EntityEvents ───────────────────────────────────────────────
    #[broadcast]
    Crashed(LspServerCrashed),
    #[broadcast]
    ServerShutdown(LspServerShutdown),
    #[broadcast]
    SemanticTokensRefreshRequested(LspSemanticTokensRefreshRequested),
    #[broadcast]
    InlayHintRefreshRequested(LspInlayHintRefreshRequested),
    #[broadcast]
    CodeLensRefreshRequested(LspCodeLensRefreshRequested),
    #[broadcast]
    DiagnosticsRefreshRequested(LspDiagnosticsRefreshRequested),

    // ── Inbound Server Requests ──────────────────────────────────────────────
    #[inbound]
    ConfigurationRequested(LspConfigurationRequested),
    #[inbound]
    ApplyEditRequested(LspApplyEditRequested),
    #[inbound]
    MessagePromptRequested(LspMessagePromptRequested),
    #[inbound]
    ShowDocumentRequested(LspShowDocumentRequested),
    #[inbound]
    WorkDoneProgressCreateRequested(LspWorkDoneProgressCreateRequested),
    #[inbound]
    RegisterCapabilityRequested(LspRegisterCapabilityRequested),
    #[inbound]
    UnregisterCapabilityRequested(LspUnregisterCapabilityRequested),
    #[inbound]
    WorkspaceFoldersRequested(LspWorkspaceFoldersRequested),

    // ── Request Replies ──────────────────────────────────────────────────────
    #[reply]
    Completion(LspCompletionResponse),
    #[reply]
    CompletionItemResolve(LspCompletionItemResolveResponse),
    #[reply]
    Hover(LspHoverResponse),
    #[reply]
    SignatureHelp(LspSignatureHelpResponse),
    #[reply]
    Declaration(LspDeclarationResponse),
    #[reply]
    Definition(LspDefinitionResponse),
    #[reply]
    TypeDefinition(LspTypeDefinitionResponse),
    #[reply]
    Implementation(LspImplementationResponse),
    #[reply]
    References(LspReferencesResponse),
    #[reply]
    DocumentHighlights(LspDocumentHighlightsResponse),
    #[reply]
    DocumentSymbols(LspDocumentSymbolsResponse),
    #[reply]
    WorkspaceSymbols(LspWorkspaceSymbolsResponse),
    #[reply]
    WorkspaceSymbolResolve(LspWorkspaceSymbolResolveResponse),
    #[reply]
    FoldingRanges(LspFoldingRangesResponse),
    #[reply]
    SelectionRanges(LspSelectionRangesResponse),
    #[reply]
    CodeActions(LspCodeActionsResponse),
    #[reply]
    CodeActionResolve(LspCodeActionResolveResponse),
    #[reply]
    Formatting(LspFormattingResponse),
    #[reply]
    RangeFormatting(LspRangeFormattingResponse),
    #[reply]
    OnTypeFormatting(LspOnTypeFormattingResponse),
    #[reply]
    ExecuteCommand(LspExecuteCommandResponse),
    #[reply]
    WillSaveWaitUntil(LspWillSaveWaitUntilResponse),
    #[reply]
    InlayHints(LspInlayHintsResponse),
    #[reply]
    InlayHintResolve(LspInlayHintResolveResponse),
    #[reply]
    DocumentLinks(LspDocumentLinksResponse),
    #[reply]
    DocumentLinkResolve(LspDocumentLinkResolveResponse),
    #[reply]
    DocumentColors(LspDocumentColorsResponse),
    #[reply]
    ColorPresentations(LspColorPresentationsResponse),
    #[reply]
    LinkedEditingRanges(LspLinkedEditingRangesResponse),
    #[reply]
    Monikers(LspMonikersResponse),
    #[reply]
    PrepareRename(LspPrepareRenameResponse),
    #[reply]
    Rename(LspRenameResponse),
    #[reply]
    PrepareCallHierarchy(LspPrepareCallHierarchyResponse),
    #[reply]
    CallHierarchyIncomingCalls(LspCallHierarchyIncomingCallsResponse),
    #[reply]
    CallHierarchyOutgoingCalls(LspCallHierarchyOutgoingCallsResponse),
    #[reply]
    PrepareTypeHierarchy(LspPrepareTypeHierarchyResponse),
    #[reply]
    TypeHierarchySupertypes(LspTypeHierarchySupertypesResponse),
    #[reply]
    TypeHierarchySubtypes(LspTypeHierarchySubtypesResponse),
    #[reply]
    SemanticTokens(LspSemanticTokensResponse),
    #[reply]
    SemanticTokensDelta(LspSemanticTokensDeltaResponse),
    #[reply]
    SemanticTokensRange(LspSemanticTokensRangeResponse),
    #[reply]
    DocumentDiagnostic(LspDocumentDiagnosticResponse),
    #[reply]
    WorkspaceDiagnostic(LspWorkspaceDiagnosticResponse),
    #[reply]
    RequestFailed(LspRequestFailed),
}
