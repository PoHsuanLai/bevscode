//! LSP protocol types — outbound [`LspOutbound`] payloads queued on [`LspRequest`],
//! buffered stream `Message`s, and targeted `EntityEvent` triggers.

mod events;
mod outbound;
mod response;

pub use events::{
    DocumentSymbols, HoverContent, LspApplyEditRequested, LspCallHierarchyIncomingCallsResponse,
    LspCallHierarchyOutgoingCallsResponse, LspCodeActionResolveResponse, LspCodeActionsResponse,
    LspCodeLensRefreshRequested, LspColorPresentationsResponse, LspCompletionItemResolveResponse,
    LspCompletionResponse, LspConfigurationRequested, LspDeclarationResponse,
    LspDefinitionResponse, LspDiagnosticsRefreshRequested, LspDiagnosticsUpdated,
    LspDocumentColorsResponse, LspDocumentDiagnosticResponse, LspDocumentHighlightsResponse,
    LspDocumentLinkResolveResponse, LspDocumentLinksResponse, LspDocumentSymbolsResponse,
    LspExecuteCommandResponse, LspFoldingRangesResponse, LspFormattingResponse, LspHoverResponse,
    LspImplementationResponse, LspInlayHintRefreshRequested, LspInlayHintResolveResponse,
    LspInlayHintsResponse, LspLinkedEditingRangesResponse, LspLogReceived, LspLogTraceReceived,
    LspMessagePromptRequested, LspMonikersResponse, LspOnTypeFormattingResponse,
    LspPrepareCallHierarchyResponse, LspPrepareRenameResponse, LspPrepareTypeHierarchyResponse,
    LspProgressUpdated, LspRangeFormattingResponse, LspReferencesResponse,
    LspRegisterCapabilityRequested, LspRenameResponse, LspRequestFailed,
    LspSelectionRangesResponse, LspSemanticTokensDeltaResponse, LspSemanticTokensRangeResponse,
    LspSemanticTokensRefreshRequested, LspSemanticTokensResponse, LspServerCrashed,
    LspServerInitFailed, LspServerInitialized, LspServerShutdown, LspShowDocumentRequested,
    LspShowMessageReceived, LspSignatureHelpResponse, LspTelemetryReceived,
    LspTypeDefinitionResponse, LspTypeHierarchySubtypesResponse,
    LspTypeHierarchySupertypesResponse, LspUnregisterCapabilityRequested,
    LspWillSaveWaitUntilResponse, LspWorkDoneProgressCreateRequested,
    LspWorkspaceDiagnosticResponse, LspWorkspaceFoldersRequested, LspWorkspaceSymbolResolveResponse,
    LspWorkspaceSymbolsResponse, PrepareRenameOutcome,
};
pub use outbound::{CodeActionOrCommand, LspOutbound, LspRequest, WorkspaceSymbolResponseItem};
pub(crate) use response::LspResponse;
