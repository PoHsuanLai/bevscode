//! Internal transport response enum with derived entity dispatch.

use bevy_lsp_macros::LspDispatch;
use lsp_types::*;

use super::events::*;

/// Incoming message from the language server over the internal transport channel.
#[derive(Debug, Clone, LspDispatch)]
pub(crate) enum LspResponse {
    // ── Handled directly by `plugin::drain_lsp_responses` ────────────────────
    Initialized {
        capabilities: Box<ServerCapabilities>,
    },
    InitFailed {
        message: String,
    },
    Diagnostics {
        uri: Url,
        version: Option<i32>,
        diagnostics: Vec<Diagnostic>,
    },
    LogMessage {
        typ: MessageType,
        message: String,
    },
    ShowMessage {
        typ: MessageType,
        message: String,
    },
    Progress {
        token: ProgressToken,
        value: ProgressParamsValue,
    },
    Telemetry {
        data: serde_json::Value,
    },
    LogTrace {
        message: String,
        verbose: Option<String>,
    },

    // ── Broadcast EntityEvents ───────────────────────────────────────────────
    #[broadcast]
    Crashed(LspServerCrashed),
    #[broadcast]
    ShutdownAck(LspShutdownAck),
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
    ShowMessageRequestRequested(LspShowMessageRequestRequested),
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
    ResolvedCompletionItem(LspResolvedCompletionItem),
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
    ResolvedWorkspaceSymbol(LspResolvedWorkspaceSymbol),
    #[reply]
    FoldingRanges(LspFoldingRangesResponse),
    #[reply]
    SelectionRanges(LspSelectionRangesResponse),
    #[reply]
    CodeActions(LspCodeActionsResponse),
    #[reply]
    ResolvedCodeAction(LspResolvedCodeAction),
    #[reply]
    Format(LspFormatResponse),
    #[reply]
    RangeFormatting(LspRangeFormattingResponse),
    #[reply]
    OnTypeFormatting(LspOnTypeFormattingResponse),
    #[reply]
    WillSaveWaitUntil(LspWillSaveWaitUntilResponse),
    #[reply]
    InlayHints(LspInlayHintsResponse),
    #[reply]
    ResolvedInlayHint(LspResolvedInlayHint),
    #[reply]
    DocumentLinks(LspDocumentLinksResponse),
    #[reply]
    ResolvedDocumentLink(LspResolvedDocumentLink),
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
