//! LSP message types — full LSP 3.17 spec coverage.
//!
//! - Outbound requests flow through the buffered [`LspRequest`] `Message`
//!   channel into [`crate::LspClient`].
//! - High-frequency / stream server feeds (`Diagnostics`, `LogMessage`,
//!   `ShowMessage`, `Progress`, `Telemetry`, `LogTrace`) are emitted as buffered
//!   Bevy `Message`s.
//! - Targeted request replies, lifecycle notifications (`Initialized`,
//!   `InitFailed`, `Crashed`, `ShutdownAck`, `RequestFailed`), and inbound
//!   server-to-client requests are fired as Bevy `EntityEvent`s (`On<E>`).

use bevy_ecs::prelude::*;
use lsp_types::*;
use serde::{Deserialize, Serialize};

/// Outgoing message to the language server. Variants with `id` echo it back
/// on their response; variants without are fire-and-forget notifications.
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
        id: u64,
        items: Vec<serde_json::Value>,
    },

    RespondApplyEdit {
        id: u64,
        response: ApplyWorkspaceEditResponse,
    },

    RespondShowMessageRequest {
        id: u64,
        action: Option<MessageActionItem>,
    },

    RespondShowDocument {
        id: u64,
        success: bool,
    },

    RespondWorkDoneProgressCreate {
        id: u64,
    },

    RespondRegisterCapability {
        id: u64,
    },
    RespondUnregisterCapability {
        id: u64,
    },

    RespondWorkspaceFolders {
        id: u64,
        folders: Option<Vec<WorkspaceFolder>>,
    },

    WorkDoneProgressCancel {
        token: ProgressToken,
    },

    Shutdown {
        id: u64,
    },

    Exit,
}

impl LspMessage {
    /// Returns the client-allocated request ID, if this is a
    /// request/response message (not a notification).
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
            | Self::WorkspaceDiagnostic { id, .. }
            | Self::Shutdown { id, .. } => Some(*id),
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

#[derive(Message, Clone, Debug)]
pub struct LspRequest {
    /// Entity carrying the [`crate::LspClient`] that should handle this
    /// request.
    pub entity: Entity,
    /// If set and the target entity has [`crate::LspRequestOrigins`],
    /// responses for this request will be targeted at `origin` instead
    /// of `entity`.
    pub origin: Option<Entity>,
    pub msg: LspMessage,
}

macro_rules! lsp_stream_messages {
    ($($name:ident { $($field:ident : $ty:ty),* $(,)? }),* $(,)?) => {
        $(
            #[derive(Message, Clone, Debug)]
            pub struct $name {
                pub entity: Entity,
                $(pub $field: $ty,)*
            }
        )*
    };
}

lsp_stream_messages! {
    LspDiagnosticsUpdated { uri: Url, version: Option<i32>, diagnostics: Vec<Diagnostic> },
    LspLogMessage { typ: MessageType, message: String },
    LspShowMessage { typ: MessageType, message: String },
    LspProgress { token: ProgressToken, value: ProgressParamsValue },
    LspTelemetry { data: serde_json::Value },
    LspLogTrace { message: String, verbose: Option<String> },
}

#[derive(EntityEvent, Clone, Debug)]
pub struct LspServerInitialized {
    pub entity: Entity,
    pub capabilities: ServerCapabilities,
}

#[derive(EntityEvent, Clone, Debug)]
pub struct LspServerInitFailed {
    pub entity: Entity,
    pub message: String,
}

macro_rules! define_lsp_entity_events {
    (
        broadcast {
            $( $b_var:ident => $b_struct:ident { $( $b_field:ident : $b_ty:ty ),* $(,)? } ),* $(,)?
        }
        inbound {
            $( $i_var:ident => $i_struct:ident { $( $i_field:ident : $i_ty:ty ),* $(,)? } ),* $(,)?
        }
        replies {
            $( $r_var:ident => $r_struct:ident { id: u64 $(, $r_field:ident : $r_ty:ty )* $(,)? } ),* $(,)?
        }
    ) => {
        $(
            #[derive(EntityEvent, Clone, Debug)]
            pub struct $b_struct {
                pub entity: Entity,
                $(pub $b_field: $b_ty,)*
            }
        )*

        $(
            #[derive(EntityEvent, Clone, Debug)]
            pub struct $i_struct {
                pub entity: Entity,
                $(pub $i_field: $i_ty,)*
            }
        )*

        $(
            #[derive(EntityEvent, Clone, Debug)]
            pub struct $r_struct {
                pub entity: Entity,
                pub id: u64,
                $(pub $r_field: $r_ty,)*
            }
        )*

        /// Incoming message from the language server over the internal transport channel.
        #[derive(Debug, Clone)]
        pub enum LspResponse {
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
            /// Stream variants and `Initialized`/`InitFailed` are handled by
            /// [`crate::plugin`] directly before calling this.
            pub(crate) fn trigger_entity_event(
                self,
                service_entity: Entity,
                attached: Option<&crate::document::LspAttachedDocuments>,
                origins: Option<&mut crate::origins::LspRequestOrigins>,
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
        Crashed => LspServerCrashed {},
        SemanticTokensRefreshRequested => LspSemanticTokensRefreshRequested {},
        InlayHintRefreshRequested => LspInlayHintRefreshRequested {},
        CodeLensRefreshRequested => LspCodeLensRefreshRequested {},
        DiagnosticsRefreshRequested => LspDiagnosticsRefreshRequested {},
    }
    inbound {
        ConfigurationRequested => LspConfigurationRequested {
            request_id: u64,
            items: Vec<ConfigurationItem>,
        },
        ApplyEditRequested => LspApplyEditRequested {
            request_id: u64,
            label: Option<String>,
            edit: WorkspaceEdit,
        },
        ShowMessageRequestRequested => LspShowMessageRequestRequested {
            request_id: u64,
            typ: MessageType,
            message: String,
            actions: Option<Vec<MessageActionItem>>,
        },
        ShowDocumentRequested => LspShowDocumentRequested {
            request_id: u64,
            uri: Url,
            external: Option<bool>,
            take_focus: Option<bool>,
            selection: Option<Range>,
        },
        WorkDoneProgressCreateRequested => LspWorkDoneProgressCreateRequested {
            request_id: u64,
            token: ProgressToken,
        },
        RegisterCapabilityRequested => LspRegisterCapabilityRequested {
            request_id: u64,
            registrations: Vec<Registration>,
        },
        UnregisterCapabilityRequested => LspUnregisterCapabilityRequested {
            request_id: u64,
            unregistrations: Vec<Unregistration>,
        },
        WorkspaceFoldersRequested => LspWorkspaceFoldersRequested {
            request_id: u64,
        },
    }
    replies {
        Completion => LspCompletionResponse {
            id: u64,
            items: Vec<CompletionItem>,
            is_incomplete: bool,
        },
        ResolvedCompletionItem => LspResolvedCompletionItem {
            id: u64,
            item: CompletionItem,
        },
        Hover => LspHoverResponse {
            id: u64,
            content: String,
            kind: MarkupKind,
            range: Option<Range>,
        },
        SignatureHelp => LspSignatureHelpResponse {
            id: u64,
            signatures: Vec<SignatureInformation>,
            active_signature: Option<u32>,
            active_parameter: Option<u32>,
        },
        Declaration => LspDeclarationResponse {
            id: u64,
            locations: Vec<Location>,
        },
        Definition => LspDefinitionResponse {
            id: u64,
            locations: Vec<Location>,
        },
        TypeDefinition => LspTypeDefinitionResponse {
            id: u64,
            locations: Vec<Location>,
        },
        Implementation => LspImplementationResponse {
            id: u64,
            locations: Vec<Location>,
        },
        References => LspReferencesResponse {
            id: u64,
            locations: Vec<Location>,
        },
        DocumentHighlights => LspDocumentHighlightsResponse {
            id: u64,
            highlights: Vec<DocumentHighlight>,
        },
        DocumentSymbols => LspDocumentSymbolsResponse {
            id: u64,
            flat: Vec<SymbolInformation>,
            nested: Vec<DocumentSymbol>,
        },
        WorkspaceSymbols => LspWorkspaceSymbolsResponse {
            id: u64,
            symbols: Vec<WorkspaceSymbolResponseItem>,
        },
        ResolvedWorkspaceSymbol => LspResolvedWorkspaceSymbol {
            id: u64,
            symbol: WorkspaceSymbol,
        },
        FoldingRanges => LspFoldingRangesResponse {
            id: u64,
            ranges: Vec<FoldingRange>,
        },
        SelectionRanges => LspSelectionRangesResponse {
            id: u64,
            ranges: Vec<SelectionRange>,
        },
        CodeActions => LspCodeActionsResponse {
            id: u64,
            actions: Vec<CodeActionOrCommand>,
        },
        ResolvedCodeAction => LspResolvedCodeAction {
            id: u64,
            action: CodeAction,
        },
        Format => LspFormatResponse {
            id: u64,
            edits: Vec<TextEdit>,
        },
        RangeFormatting => LspRangeFormattingResponse {
            id: u64,
            edits: Vec<TextEdit>,
        },
        OnTypeFormatting => LspOnTypeFormattingResponse {
            id: u64,
            edits: Vec<TextEdit>,
        },
        WillSaveWaitUntil => LspWillSaveWaitUntilResponse {
            id: u64,
            edits: Vec<TextEdit>,
        },
        InlayHints => LspInlayHintsResponse {
            id: u64,
            hints: Vec<InlayHint>,
        },
        ResolvedInlayHint => LspResolvedInlayHint {
            id: u64,
            hint: InlayHint,
        },
        DocumentLinks => LspDocumentLinksResponse {
            id: u64,
            links: Vec<DocumentLink>,
        },
        ResolvedDocumentLink => LspResolvedDocumentLink {
            id: u64,
            link: DocumentLink,
        },
        DocumentColors => LspDocumentColorsResponse {
            id: u64,
            colors: Vec<ColorInformation>,
        },
        ColorPresentations => LspColorPresentationsResponse {
            id: u64,
            presentations: Vec<ColorPresentation>,
        },
        LinkedEditingRanges => LspLinkedEditingRangesResponse {
            id: u64,
            ranges: Option<LinkedEditingRanges>,
        },
        Monikers => LspMonikersResponse {
            id: u64,
            monikers: Vec<Moniker>,
        },
        PrepareRename => LspPrepareRenameResponse {
            id: u64,
            range: Option<Range>,
            placeholder: Option<String>,
        },
        Rename => LspRenameResponse {
            id: u64,
            edit: Option<WorkspaceEdit>,
        },
        PrepareCallHierarchy => LspPrepareCallHierarchyResponse {
            id: u64,
            items: Vec<CallHierarchyItem>,
        },
        CallHierarchyIncomingCalls => LspCallHierarchyIncomingCallsResponse {
            id: u64,
            calls: Vec<CallHierarchyIncomingCall>,
        },
        CallHierarchyOutgoingCalls => LspCallHierarchyOutgoingCallsResponse {
            id: u64,
            calls: Vec<CallHierarchyOutgoingCall>,
        },
        PrepareTypeHierarchy => LspPrepareTypeHierarchyResponse {
            id: u64,
            items: Vec<TypeHierarchyItem>,
        },
        TypeHierarchySupertypes => LspTypeHierarchySupertypesResponse {
            id: u64,
            items: Vec<TypeHierarchyItem>,
        },
        TypeHierarchySubtypes => LspTypeHierarchySubtypesResponse {
            id: u64,
            items: Vec<TypeHierarchyItem>,
        },
        SemanticTokens => LspSemanticTokensResponse {
            id: u64,
            result: Option<SemanticTokensResult>,
        },
        SemanticTokensDelta => LspSemanticTokensDeltaResponse {
            id: u64,
            result: Option<SemanticTokensFullDeltaResult>,
        },
        SemanticTokensRange => LspSemanticTokensRangeResponse {
            id: u64,
            result: Option<SemanticTokensRangeResult>,
        },
        DocumentDiagnostic => LspDocumentDiagnosticResponse {
            id: u64,
            report: DocumentDiagnosticReportResult,
        },
        WorkspaceDiagnostic => LspWorkspaceDiagnosticResponse {
            id: u64,
            report: WorkspaceDiagnosticReportResult,
        },
        ShutdownAck => LspShutdownAck {
            id: u64,
        },
        RequestFailed => LspRequestFailed {
            id: u64,
            method: &'static str,
            code: Option<i32>,
            message: String,
        },
    }
}
