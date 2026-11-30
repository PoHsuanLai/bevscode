//! Inbound LSP `Message` streams, `EntityEvent` triggers, and internal
//! transport responses.

use bevy_ecs::prelude::*;
use lsp_types::*;

use super::outbound::{CodeActionOrCommand, WorkspaceSymbolResponseItem};
use crate::routing::{LspAttachedDocuments, LspRequestOrigins};

macro_rules! lsp_stream_messages {
    ($( $(#[$meta:meta])* $name:ident { $($field:ident : $ty:ty),* $(,)? } ),* $(,)?) => {
        $(
            $(#[$meta])*
            #[derive(Message, Clone, Debug)]
            pub struct $name {
                pub entity: Entity,
                $(pub $field: $ty,)*
            }
        )*
    };
}

lsp_stream_messages! {
    /// Diagnostics published by the server for a document URI.
    LspDiagnosticsUpdated { uri: Url, version: Option<i32>, diagnostics: Vec<Diagnostic> },
    /// Log message notification (`window/logMessage`).
    LspLogMessage { typ: MessageType, message: String },
    /// User-visible message notification (`window/showMessage`).
    LspShowMessage { typ: MessageType, message: String },
    /// Work-done progress update (`$/progress`).
    LspProgress { token: ProgressToken, value: ProgressParamsValue },
    /// Telemetry event (`telemetry/event`).
    LspTelemetry { data: serde_json::Value },
    /// Trace log notification (`$/logTrace`).
    LspLogTrace { message: String, verbose: Option<String> },
}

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

macro_rules! define_lsp_entity_events {
    (
        broadcast {
            $( $(#[$b_meta:meta])* $b_var:ident => $b_struct:ident { $( $b_field:ident : $b_ty:ty ),* $(,)? } ),* $(,)?
        }
        inbound {
            $( $(#[$i_meta:meta])* $i_var:ident => $i_struct:ident { $( $i_field:ident : $i_ty:ty ),* $(,)? } ),* $(,)?
        }
        replies {
            $( $(#[$r_meta:meta])* $r_var:ident => $r_struct:ident { id: u64 $(, $r_field:ident : $r_ty:ty )* $(,)? } ),* $(,)?
        }
    ) => {
        $(
            $(#[$b_meta])*
            #[derive(EntityEvent, Clone, Debug)]
            pub struct $b_struct {
                pub entity: Entity,
                $(pub $b_field: $b_ty,)*
            }
        )*

        $(
            $(#[$i_meta])*
            #[derive(EntityEvent, Clone, Debug)]
            pub struct $i_struct {
                pub entity: Entity,
                $(pub $i_field: $i_ty,)*
            }
        )*

        $(
            $(#[$r_meta])*
            #[derive(EntityEvent, Clone, Debug)]
            pub struct $r_struct {
                pub entity: Entity,
                pub id: u64,
                $(pub $r_field: $r_ty,)*
            }
        )*

        /// Incoming message from the language server over the internal transport channel.
        #[derive(Debug, Clone)]
        pub(crate) enum LspResponse {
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
            $(
                $b_var {
                    $($b_field: $b_ty,)*
                },
            )*
            $(
                $i_var {
                    $($i_field: $i_ty,)*
                },
            )*
            $(
                $r_var {
                    id: u64,
                    $($r_field: $r_ty,)*
                },
            )*
        }

        impl LspResponse {
            /// Returns the request ID for request/response pairs, `None` for
            /// server-initiated notifications and inbound requests.
            pub fn response_id(&self) -> Option<u64> {
                match self {
                    $(Self::$r_var { id, .. } => Some(*id),)*
                    _ => None,
                }
            }

            /// Triggers the corresponding `EntityEvent` on the resolved target
            /// entity (and attached documents for broadcast events).
            ///
            /// Stream variants and `Initialized`/`InitFailed`/`Crashed` are
            /// handled by [`crate::plugin`] directly before calling this.
            pub(crate) fn trigger_entity_event(
                self,
                service_entity: Entity,
                attached: Option<&LspAttachedDocuments>,
                mut origins: Option<&mut LspRequestOrigins>,
                commands: &mut Commands,
            ) {
                match self {
                    $(
                        Self::$b_var { $($b_field,)* } => {
                            commands.trigger($b_struct {
                                entity: service_entity,
                                $($b_field: $b_field.clone(),)*
                            });
                            if let Some(attached) = attached {
                                for doc_entity in attached.iter() {
                                    commands.trigger($b_struct {
                                        entity: doc_entity,
                                        $($b_field: $b_field.clone(),)*
                                    });
                                }
                            }
                        }
                    )*
                    $(
                        Self::$i_var { $($i_field,)* } => {
                            commands.trigger($i_struct {
                                entity: service_entity,
                                $($i_field,)*
                            });
                        }
                    )*
                    $(
                        Self::$r_var { id, $($r_field,)* } => {
                            if origins.as_deref_mut().is_some_and(|o| o.take_cancelled(id)) {
                                return;
                            }
                            let target = origins
                                .and_then(|o| o.resolve(id))
                                .unwrap_or(service_entity);
                            commands.trigger($r_struct {
                                entity: target,
                                id,
                                $($r_field,)*
                            });
                        }
                    )*
                    Self::Initialized { .. }
                    | Self::InitFailed { .. }
                    | Self::Diagnostics { .. }
                    | Self::LogMessage { .. }
                    | Self::ShowMessage { .. }
                    | Self::Progress { .. }
                    | Self::Telemetry { .. }
                    | Self::LogTrace { .. } => {}
                }
            }
        }
    };
}

define_lsp_entity_events! {
    broadcast {
        /// Emitted when the language server transport disconnects unexpectedly.
        Crashed => LspServerCrashed {},
        /// Emitted when the server acknowledges an LSP `shutdown` request.
        ShutdownAck => LspShutdownAck {},
        /// Server requested clients refresh semantic tokens (`workspace/semanticTokens/refresh`).
        SemanticTokensRefreshRequested => LspSemanticTokensRefreshRequested {},
        /// Server requested clients refresh inlay hints (`workspace/inlayHint/refresh`).
        InlayHintRefreshRequested => LspInlayHintRefreshRequested {},
        /// Server requested clients refresh code lenses (`workspace/codeLens/refresh`).
        CodeLensRefreshRequested => LspCodeLensRefreshRequested {},
        /// Server requested clients refresh pull diagnostics (`workspace/diagnostic/refresh`).
        DiagnosticsRefreshRequested => LspDiagnosticsRefreshRequested {},
    }
    inbound {
        /// Server requested workspace configuration (`workspace/configuration`).
        ConfigurationRequested => LspConfigurationRequested {
            request_id: u64,
            items: Vec<ConfigurationItem>,
        },
        /// Server requested the client apply a `WorkspaceEdit` (`workspace/applyEdit`).
        ApplyEditRequested => LspApplyEditRequested {
            request_id: u64,
            label: Option<String>,
            edit: WorkspaceEdit,
        },
        /// Server requested a modal message choice (`window/showMessageRequest`).
        ShowMessageRequestRequested => LspShowMessageRequestRequested {
            request_id: u64,
            typ: MessageType,
            message: String,
            actions: Option<Vec<MessageActionItem>>,
        },
        /// Server requested opening/focusing a document (`window/showDocument`).
        ShowDocumentRequested => LspShowDocumentRequested {
            request_id: u64,
            uri: Url,
            external: Option<bool>,
            take_focus: Option<bool>,
            selection: Option<Range>,
        },
        /// Server requested creating a work-done progress token (`window/workDoneProgress/create`).
        WorkDoneProgressCreateRequested => LspWorkDoneProgressCreateRequested {
            request_id: u64,
            token: ProgressToken,
        },
        /// Server dynamically registered capabilities (`client/registerCapability`).
        RegisterCapabilityRequested => LspRegisterCapabilityRequested {
            request_id: u64,
            registrations: Vec<Registration>,
        },
        /// Server dynamically unregistered capabilities (`client/unregisterCapability`).
        UnregisterCapabilityRequested => LspUnregisterCapabilityRequested {
            request_id: u64,
            unregistrations: Vec<Unregistration>,
        },
        /// Server requested workspace folders (`workspace/workspaceFolders`).
        WorkspaceFoldersRequested => LspWorkspaceFoldersRequested {
            request_id: u64,
        },
    }
    replies {
        /// Response to `textDocument/completion`.
        Completion => LspCompletionResponse {
            id: u64,
            items: Vec<CompletionItem>,
            is_incomplete: bool,
        },
        /// Response to `completionItem/resolve`.
        ResolvedCompletionItem => LspResolvedCompletionItem {
            id: u64,
            item: CompletionItem,
        },
        /// Response to `textDocument/hover`.
        Hover => LspHoverResponse {
            id: u64,
            content: String,
            kind: MarkupKind,
            range: Option<Range>,
        },
        /// Response to `textDocument/signatureHelp`.
        SignatureHelp => LspSignatureHelpResponse {
            id: u64,
            signatures: Vec<SignatureInformation>,
            active_signature: Option<u32>,
            active_parameter: Option<u32>,
        },
        /// Response to `textDocument/declaration`.
        Declaration => LspDeclarationResponse {
            id: u64,
            locations: Vec<Location>,
        },
        /// Response to `textDocument/definition`.
        Definition => LspDefinitionResponse {
            id: u64,
            locations: Vec<Location>,
        },
        /// Response to `textDocument/typeDefinition`.
        TypeDefinition => LspTypeDefinitionResponse {
            id: u64,
            locations: Vec<Location>,
        },
        /// Response to `textDocument/implementation`.
        Implementation => LspImplementationResponse {
            id: u64,
            locations: Vec<Location>,
        },
        /// Response to `textDocument/references`.
        References => LspReferencesResponse {
            id: u64,
            locations: Vec<Location>,
        },
        /// Response to `textDocument/documentHighlight`.
        DocumentHighlights => LspDocumentHighlightsResponse {
            id: u64,
            highlights: Vec<DocumentHighlight>,
        },
        /// Response to `textDocument/documentSymbol`.
        DocumentSymbols => LspDocumentSymbolsResponse {
            id: u64,
            flat: Vec<SymbolInformation>,
            nested: Vec<DocumentSymbol>,
        },
        /// Response to `workspace/symbol`.
        WorkspaceSymbols => LspWorkspaceSymbolsResponse {
            id: u64,
            symbols: Vec<WorkspaceSymbolResponseItem>,
        },
        /// Response to `workspaceSymbol/resolve`.
        ResolvedWorkspaceSymbol => LspResolvedWorkspaceSymbol {
            id: u64,
            symbol: WorkspaceSymbol,
        },
        /// Response to `textDocument/foldingRange`.
        FoldingRanges => LspFoldingRangesResponse {
            id: u64,
            ranges: Vec<FoldingRange>,
        },
        /// Response to `textDocument/selectionRange`.
        SelectionRanges => LspSelectionRangesResponse {
            id: u64,
            ranges: Vec<SelectionRange>,
        },
        /// Response to `textDocument/codeAction`.
        CodeActions => LspCodeActionsResponse {
            id: u64,
            actions: Vec<CodeActionOrCommand>,
        },
        /// Response to `codeAction/resolve`.
        ResolvedCodeAction => LspResolvedCodeAction {
            id: u64,
            action: CodeAction,
        },
        /// Response to `textDocument/formatting`.
        Format => LspFormatResponse {
            id: u64,
            edits: Vec<TextEdit>,
        },
        /// Response to `textDocument/rangeFormatting`.
        RangeFormatting => LspRangeFormattingResponse {
            id: u64,
            edits: Vec<TextEdit>,
        },
        /// Response to `textDocument/onTypeFormatting`.
        OnTypeFormatting => LspOnTypeFormattingResponse {
            id: u64,
            edits: Vec<TextEdit>,
        },
        /// Response to `textDocument/willSaveWaitUntil`.
        WillSaveWaitUntil => LspWillSaveWaitUntilResponse {
            id: u64,
            edits: Vec<TextEdit>,
        },
        /// Response to `textDocument/inlayHint`.
        InlayHints => LspInlayHintsResponse {
            id: u64,
            hints: Vec<InlayHint>,
        },
        /// Response to `inlayHint/resolve`.
        ResolvedInlayHint => LspResolvedInlayHint {
            id: u64,
            hint: InlayHint,
        },
        /// Response to `textDocument/documentLink`.
        DocumentLinks => LspDocumentLinksResponse {
            id: u64,
            links: Vec<DocumentLink>,
        },
        /// Response to `documentLink/resolve`.
        ResolvedDocumentLink => LspResolvedDocumentLink {
            id: u64,
            link: DocumentLink,
        },
        /// Response to `textDocument/documentColor`.
        DocumentColors => LspDocumentColorsResponse {
            id: u64,
            colors: Vec<ColorInformation>,
        },
        /// Response to `textDocument/colorPresentation`.
        ColorPresentations => LspColorPresentationsResponse {
            id: u64,
            presentations: Vec<ColorPresentation>,
        },
        /// Response to `textDocument/linkedEditingRange`.
        LinkedEditingRanges => LspLinkedEditingRangesResponse {
            id: u64,
            ranges: Option<LinkedEditingRanges>,
        },
        /// Response to `textDocument/moniker`.
        Monikers => LspMonikersResponse {
            id: u64,
            monikers: Vec<Moniker>,
        },
        /// Response to `textDocument/prepareRename`.
        PrepareRename => LspPrepareRenameResponse {
            id: u64,
            range: Option<Range>,
            placeholder: Option<String>,
        },
        /// Response to `textDocument/rename`.
        Rename => LspRenameResponse {
            id: u64,
            edit: Option<WorkspaceEdit>,
        },
        /// Response to `textDocument/prepareCallHierarchy`.
        PrepareCallHierarchy => LspPrepareCallHierarchyResponse {
            id: u64,
            items: Vec<CallHierarchyItem>,
        },
        /// Response to `callHierarchy/incomingCalls`.
        CallHierarchyIncomingCalls => LspCallHierarchyIncomingCallsResponse {
            id: u64,
            calls: Vec<CallHierarchyIncomingCall>,
        },
        /// Response to `callHierarchy/outgoingCalls`.
        CallHierarchyOutgoingCalls => LspCallHierarchyOutgoingCallsResponse {
            id: u64,
            calls: Vec<CallHierarchyOutgoingCall>,
        },
        /// Response to `textDocument/prepareTypeHierarchy`.
        PrepareTypeHierarchy => LspPrepareTypeHierarchyResponse {
            id: u64,
            items: Vec<TypeHierarchyItem>,
        },
        /// Response to `typeHierarchy/supertypes`.
        TypeHierarchySupertypes => LspTypeHierarchySupertypesResponse {
            id: u64,
            items: Vec<TypeHierarchyItem>,
        },
        /// Response to `typeHierarchy/subtypes`.
        TypeHierarchySubtypes => LspTypeHierarchySubtypesResponse {
            id: u64,
            items: Vec<TypeHierarchyItem>,
        },
        /// Response to `textDocument/semanticTokens/full`.
        SemanticTokens => LspSemanticTokensResponse {
            id: u64,
            result: Option<SemanticTokensResult>,
        },
        /// Response to `textDocument/semanticTokens/full/delta`.
        SemanticTokensDelta => LspSemanticTokensDeltaResponse {
            id: u64,
            result: Option<SemanticTokensFullDeltaResult>,
        },
        /// Response to `textDocument/semanticTokens/range`.
        SemanticTokensRange => LspSemanticTokensRangeResponse {
            id: u64,
            result: Option<SemanticTokensRangeResult>,
        },
        /// Response to `textDocument/diagnostic`.
        DocumentDiagnostic => LspDocumentDiagnosticResponse {
            id: u64,
            report: DocumentDiagnosticReportResult,
        },
        /// Response to `workspace/diagnostic`.
        WorkspaceDiagnostic => LspWorkspaceDiagnosticResponse {
            id: u64,
            report: WorkspaceDiagnosticReportResult,
        },
        /// Emitted when an outbound request fails with an error response or transport error.
        RequestFailed => LspRequestFailed {
            id: u64,
            method: &'static str,
            code: Option<i32>,
            message: String,
        },
    }
}
