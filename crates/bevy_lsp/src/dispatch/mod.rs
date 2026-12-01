//! Dispatches outgoing [`LspMessage`] values over an `async_lsp::ServerSocket`.

mod features;

use std::sync::Arc;

use async_lsp::ServerSocket;
use bevy_ecs::prelude::Entity;
use lsp_types::notification::{
    DidChangeConfiguration, DidChangeTextDocument, DidChangeWatchedFiles,
    DidChangeWorkspaceFolders, DidCloseTextDocument, DidOpenTextDocument, DidSaveTextDocument,
    WillSaveTextDocument, WorkDoneProgressCancel,
};
use lsp_types::request::{
    CallHierarchyIncomingCalls, CallHierarchyOutgoingCalls, CallHierarchyPrepare,
    CodeActionResolveRequest, ColorPresentationRequest, DocumentColor, DocumentDiagnosticRequest,
    DocumentHighlightRequest, DocumentLinkRequest, DocumentLinkResolve, DocumentSymbolRequest,
    ExecuteCommand, FoldingRangeRequest, Formatting, GotoDeclaration, GotoDefinition,
    GotoImplementation, GotoTypeDefinition, InlayHintRequest, InlayHintResolveRequest,
    LinkedEditingRange, MonikerRequest, OnTypeFormatting, RangeFormatting, References, Rename,
    Request as LspRequestTrait, ResolveCompletionItem, SelectionRangeRequest,
    SemanticTokensFullDeltaRequest, SemanticTokensFullRequest, SemanticTokensRangeRequest,
    TypeHierarchyPrepare, TypeHierarchySubtypes, TypeHierarchySupertypes, WillSaveWaitUntil,
    WorkspaceDiagnosticRequest, WorkspaceSymbolRequest, WorkspaceSymbolResolve,
};
use lsp_types::*;

use crate::client::fulfill_slot;
use crate::client::{emit, fire, spawn_request, text_pos, InboundReplySlots, InflightAborts, Tx};
use crate::messages::{
    LspCallHierarchyIncomingCallsResponse, LspCallHierarchyOutgoingCallsResponse,
    LspColorPresentationsResponse, LspDeclarationResponse, LspDefinitionResponse,
    LspDocumentColorsResponse, LspDocumentDiagnosticResponse, LspDocumentHighlightsResponse,
    LspDocumentLinksResponse, LspDocumentSymbolsResponse, LspFoldingRangesResponse,
    LspFormatResponse, LspImplementationResponse, LspInlayHintsResponse,
    LspLinkedEditingRangesResponse, LspMessage, LspMonikersResponse, LspOnTypeFormattingResponse,
    LspPrepareCallHierarchyResponse, LspPrepareTypeHierarchyResponse, LspRangeFormattingResponse,
    LspReferencesResponse, LspRenameResponse, LspResolvedCodeAction, LspResolvedCompletionItem,
    LspResolvedDocumentLink, LspResolvedInlayHint, LspResolvedWorkspaceSymbol, LspResponse,
    LspSelectionRangesResponse, LspSemanticTokensDeltaResponse, LspSemanticTokensRangeResponse,
    LspSemanticTokensResponse, LspTypeDefinitionResponse, LspTypeHierarchySubtypesResponse,
    LspTypeHierarchySupertypesResponse, LspWillSaveWaitUntilResponse,
    LspWorkspaceDiagnosticResponse, LspWorkspaceSymbolsResponse, WorkspaceSymbolResponseItem,
};
use crate::transport::MaybeSend;

fn spawn_reply<R, F>(
    server: &ServerSocket,
    tx: &Tx,
    aborts: &InflightAborts,
    id: u64,
    params: R::Params,
    into_response: F,
) where
    R: LspRequestTrait + 'static,
    R::Params: MaybeSend + 'static,
    R::Result: MaybeSend + 'static,
    F: FnOnce(u64, R::Result) -> LspResponse + MaybeSend + 'static,
{
    spawn_request::<R>(server, tx, aborts, Some(id), params, move |result, tx| {
        emit(tx, into_response(id, result));
    });
}

fn spawn_goto<R, F>(
    server: &ServerSocket,
    tx: &Tx,
    aborts: &InflightAborts,
    uri: Url,
    position: Position,
    id: u64,
    build: F,
) where
    R: LspRequestTrait<Params = GotoDefinitionParams, Result = Option<GotoDefinitionResponse>>
        + 'static,
    F: FnOnce(u64, Vec<Location>) -> LspResponse + MaybeSend + 'static,
{
    let params = GotoDefinitionParams {
        text_document_position_params: text_pos(uri, position),
        work_done_progress_params: Default::default(),
        partial_result_params: Default::default(),
    };
    spawn_reply::<R, _>(server, tx, aborts, id, params, move |id, result| {
        build(id, flatten_goto(result))
    });
}

pub(crate) fn dispatch(
    server: &ServerSocket,
    tx: &Tx,
    slots: &Arc<InboundReplySlots>,
    aborts: &InflightAborts,
    message: LspMessage,
) {
    use LspMessage as M;

    match message {
        // Handled directly in `LspClient::send`.
        M::Initialize { .. } | M::CancelRequest { .. } | M::Shutdown | M::Exit => {}

        M::WorkDoneProgressCancel { token } => {
            fire::<WorkDoneProgressCancel>(server, WorkDoneProgressCancelParams { token })
        }
        M::DidOpen {
            uri,
            language_id,
            version,
            text,
        } => fire::<DidOpenTextDocument>(
            server,
            DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri,
                    language_id,
                    version,
                    text,
                },
            },
        ),
        M::DidChange {
            uri,
            version,
            changes,
        } => fire::<DidChangeTextDocument>(
            server,
            DidChangeTextDocumentParams {
                text_document: VersionedTextDocumentIdentifier { uri, version },
                content_changes: changes,
            },
        ),
        M::DidSave { uri, text } => fire::<DidSaveTextDocument>(
            server,
            DidSaveTextDocumentParams {
                text_document: TextDocumentIdentifier { uri },
                text,
            },
        ),
        M::DidClose { uri } => fire::<DidCloseTextDocument>(
            server,
            DidCloseTextDocumentParams {
                text_document: TextDocumentIdentifier { uri },
            },
        ),
        M::WillSave { uri, reason } => fire::<WillSaveTextDocument>(
            server,
            WillSaveTextDocumentParams {
                text_document: TextDocumentIdentifier { uri },
                reason,
            },
        ),
        M::WillSaveWaitUntil { uri, reason, id } => spawn_reply::<WillSaveWaitUntil, _>(
            server,
            tx,
            aborts,
            id,
            WillSaveTextDocumentParams {
                text_document: TextDocumentIdentifier { uri },
                reason,
            },
            |id, result| {
                LspWillSaveWaitUntilResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    edits: result.unwrap_or_default(),
                }
                .into()
            },
        ),
        M::DidChangeConfiguration { settings } => {
            fire::<DidChangeConfiguration>(server, DidChangeConfigurationParams { settings })
        }
        M::DidChangeWatchedFiles { changes } => {
            fire::<DidChangeWatchedFiles>(server, DidChangeWatchedFilesParams { changes })
        }
        M::DidChangeWorkspaceFolders { event } => {
            fire::<DidChangeWorkspaceFolders>(server, DidChangeWorkspaceFoldersParams { event })
        }

        M::Completion { uri, position, id } => {
            features::completion(server, tx, aborts, uri, position, id)
        }
        M::ResolveCompletionItem { item, id } => {
            spawn_reply::<ResolveCompletionItem, _>(server, tx, aborts, id, *item, |id, item| {
                LspResolvedCompletionItem {
                    entity: Entity::PLACEHOLDER,
                    id,
                    item,
                }
                .into()
            })
        }
        M::Hover { uri, position, id } => features::hover(server, tx, aborts, uri, position, id),
        M::SignatureHelp { uri, position, id } => {
            features::signature_help(server, tx, aborts, uri, position, id)
        }

        M::GotoDeclaration { uri, position, id } => {
            spawn_goto::<GotoDeclaration, _>(server, tx, aborts, uri, position, id, |id, locs| {
                LspDeclarationResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    locations: locs,
                }
                .into()
            })
        }
        M::GotoDefinition { uri, position, id } => {
            spawn_goto::<GotoDefinition, _>(server, tx, aborts, uri, position, id, |id, locs| {
                LspDefinitionResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    locations: locs,
                }
                .into()
            })
        }
        M::GotoTypeDefinition { uri, position, id } => spawn_goto::<GotoTypeDefinition, _>(
            server,
            tx,
            aborts,
            uri,
            position,
            id,
            |id, locs| {
                LspTypeDefinitionResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    locations: locs,
                }
                .into()
            },
        ),
        M::GotoImplementation { uri, position, id } => spawn_goto::<GotoImplementation, _>(
            server,
            tx,
            aborts,
            uri,
            position,
            id,
            |id, locs| {
                LspImplementationResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    locations: locs,
                }
                .into()
            },
        ),

        M::References { uri, position, id } => spawn_reply::<References, _>(
            server,
            tx,
            aborts,
            id,
            ReferenceParams {
                text_document_position: text_pos(uri, position),
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
                context: ReferenceContext {
                    include_declaration: true,
                },
            },
            |id, result| {
                LspReferencesResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    locations: result.unwrap_or_default(),
                }
                .into()
            },
        ),
        M::DocumentHighlight { uri, position, id } => spawn_reply::<DocumentHighlightRequest, _>(
            server,
            tx,
            aborts,
            id,
            DocumentHighlightParams {
                text_document_position_params: text_pos(uri, position),
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            |id, result| {
                LspDocumentHighlightsResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    highlights: result.unwrap_or_default(),
                }
                .into()
            },
        ),
        M::DocumentSymbol { uri, id } => spawn_reply::<DocumentSymbolRequest, _>(
            server,
            tx,
            aborts,
            id,
            DocumentSymbolParams {
                text_document: TextDocumentIdentifier { uri },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            |id, result| {
                let (flat, nested) = match result {
                    Some(DocumentSymbolResponse::Flat(items)) => (items, Vec::new()),
                    Some(DocumentSymbolResponse::Nested(items)) => (Vec::new(), items),
                    None => (Vec::new(), Vec::new()),
                };
                LspDocumentSymbolsResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    flat,
                    nested,
                }
                .into()
            },
        ),
        M::WorkspaceSymbol { query, id } => spawn_reply::<WorkspaceSymbolRequest, _>(
            server,
            tx,
            aborts,
            id,
            WorkspaceSymbolParams {
                query,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            |id, result| {
                let symbols = match result {
                    Some(WorkspaceSymbolResponse::Flat(items)) => items
                        .into_iter()
                        .map(WorkspaceSymbolResponseItem::Information)
                        .collect(),
                    Some(WorkspaceSymbolResponse::Nested(items)) => items
                        .into_iter()
                        .map(WorkspaceSymbolResponseItem::Symbol)
                        .collect(),
                    None => Vec::new(),
                };
                LspWorkspaceSymbolsResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    symbols,
                }
                .into()
            },
        ),
        M::WorkspaceSymbolResolve { symbol, id } => spawn_reply::<WorkspaceSymbolResolve, _>(
            server,
            tx,
            aborts,
            id,
            symbol,
            |id, symbol| {
                LspResolvedWorkspaceSymbol {
                    entity: Entity::PLACEHOLDER,
                    id,
                    symbol,
                }
                .into()
            },
        ),

        M::FoldingRange { uri, id } => spawn_reply::<FoldingRangeRequest, _>(
            server,
            tx,
            aborts,
            id,
            FoldingRangeParams {
                text_document: TextDocumentIdentifier { uri },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            |id, result| {
                LspFoldingRangesResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    ranges: result.unwrap_or_default(),
                }
                .into()
            },
        ),
        M::SelectionRange { uri, positions, id } => spawn_reply::<SelectionRangeRequest, _>(
            server,
            tx,
            aborts,
            id,
            SelectionRangeParams {
                text_document: TextDocumentIdentifier { uri },
                positions,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            |id, result| {
                LspSelectionRangesResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    ranges: result.unwrap_or_default(),
                }
                .into()
            },
        ),

        M::CodeAction {
            uri,
            range,
            diagnostics,
            id,
        } => features::code_action(server, tx, aborts, uri, range, diagnostics, id),
        M::CodeActionResolve { action, id } => spawn_reply::<CodeActionResolveRequest, _>(
            server,
            tx,
            aborts,
            id,
            *action,
            |id, action| {
                LspResolvedCodeAction {
                    entity: Entity::PLACEHOLDER,
                    id,
                    action,
                }
                .into()
            },
        ),
        M::Format { uri, options, id } => spawn_reply::<Formatting, _>(
            server,
            tx,
            aborts,
            id,
            DocumentFormattingParams {
                text_document: TextDocumentIdentifier { uri },
                options,
                work_done_progress_params: Default::default(),
            },
            |id, result| {
                LspFormatResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    edits: result.unwrap_or_default(),
                }
                .into()
            },
        ),
        M::RangeFormatting {
            uri,
            range,
            options,
            id,
        } => spawn_reply::<RangeFormatting, _>(
            server,
            tx,
            aborts,
            id,
            DocumentRangeFormattingParams {
                text_document: TextDocumentIdentifier { uri },
                range,
                options,
                work_done_progress_params: Default::default(),
            },
            |id, result| {
                LspRangeFormattingResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    edits: result.unwrap_or_default(),
                }
                .into()
            },
        ),
        M::OnTypeFormatting {
            uri,
            position,
            ch,
            options,
            id,
        } => spawn_reply::<OnTypeFormatting, _>(
            server,
            tx,
            aborts,
            id,
            DocumentOnTypeFormattingParams {
                text_document_position: text_pos(uri, position),
                ch,
                options,
            },
            |id, result| {
                LspOnTypeFormattingResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    edits: result.unwrap_or_default(),
                }
                .into()
            },
        ),
        M::ExecuteCommand { command, arguments } => spawn_request::<ExecuteCommand>(
            server,
            tx,
            aborts,
            None,
            ExecuteCommandParams {
                command,
                arguments: arguments.unwrap_or_default(),
                work_done_progress_params: Default::default(),
            },
            |_result, _tx| {},
        ),

        M::InlayHint { uri, range, id } => spawn_reply::<InlayHintRequest, _>(
            server,
            tx,
            aborts,
            id,
            InlayHintParams {
                text_document: TextDocumentIdentifier { uri },
                range,
                work_done_progress_params: Default::default(),
            },
            |id, result| {
                LspInlayHintsResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    hints: result.unwrap_or_default(),
                }
                .into()
            },
        ),
        M::InlayHintResolve { hint, id } => {
            spawn_reply::<InlayHintResolveRequest, _>(server, tx, aborts, id, hint, |id, hint| {
                LspResolvedInlayHint {
                    entity: Entity::PLACEHOLDER,
                    id,
                    hint,
                }
                .into()
            })
        }
        M::DocumentLink { uri, id } => spawn_reply::<DocumentLinkRequest, _>(
            server,
            tx,
            aborts,
            id,
            DocumentLinkParams {
                text_document: TextDocumentIdentifier { uri },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            |id, result| {
                LspDocumentLinksResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    links: result.unwrap_or_default(),
                }
                .into()
            },
        ),
        M::DocumentLinkResolve { link, id } => {
            spawn_reply::<DocumentLinkResolve, _>(server, tx, aborts, id, link, |id, link| {
                LspResolvedDocumentLink {
                    entity: Entity::PLACEHOLDER,
                    id,
                    link,
                }
                .into()
            })
        }
        M::DocumentColor { uri, id } => spawn_reply::<DocumentColor, _>(
            server,
            tx,
            aborts,
            id,
            DocumentColorParams {
                text_document: TextDocumentIdentifier { uri },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            |id, colors| {
                LspDocumentColorsResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    colors,
                }
                .into()
            },
        ),
        M::ColorPresentation {
            uri,
            color,
            range,
            id,
        } => spawn_reply::<ColorPresentationRequest, _>(
            server,
            tx,
            aborts,
            id,
            ColorPresentationParams {
                text_document: TextDocumentIdentifier { uri },
                color,
                range,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            |id, presentations| {
                LspColorPresentationsResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    presentations,
                }
                .into()
            },
        ),
        M::LinkedEditingRange { uri, position, id } => spawn_reply::<LinkedEditingRange, _>(
            server,
            tx,
            aborts,
            id,
            LinkedEditingRangeParams {
                text_document_position_params: text_pos(uri, position),
                work_done_progress_params: Default::default(),
            },
            |id, ranges| {
                LspLinkedEditingRangesResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    ranges,
                }
                .into()
            },
        ),
        M::Moniker { uri, position, id } => spawn_reply::<MonikerRequest, _>(
            server,
            tx,
            aborts,
            id,
            MonikerParams {
                text_document_position_params: text_pos(uri, position),
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            |id, result| {
                LspMonikersResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    monikers: result.unwrap_or_default(),
                }
                .into()
            },
        ),

        M::PrepareRename { uri, position, id } => {
            features::prepare_rename(server, tx, aborts, uri, position, id)
        }
        M::Rename {
            uri,
            position,
            new_name,
            id,
        } => spawn_reply::<Rename, _>(
            server,
            tx,
            aborts,
            id,
            RenameParams {
                text_document_position: text_pos(uri, position),
                new_name,
                work_done_progress_params: Default::default(),
            },
            |id, edit| {
                LspRenameResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    edit,
                }
                .into()
            },
        ),

        M::PrepareCallHierarchy { uri, position, id } => spawn_reply::<CallHierarchyPrepare, _>(
            server,
            tx,
            aborts,
            id,
            CallHierarchyPrepareParams {
                text_document_position_params: text_pos(uri, position),
                work_done_progress_params: Default::default(),
            },
            |id, result| {
                LspPrepareCallHierarchyResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    items: result.unwrap_or_default(),
                }
                .into()
            },
        ),
        M::CallHierarchyIncomingCalls { item, id } => spawn_reply::<CallHierarchyIncomingCalls, _>(
            server,
            tx,
            aborts,
            id,
            CallHierarchyIncomingCallsParams {
                item,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            |id, result| {
                LspCallHierarchyIncomingCallsResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    calls: result.unwrap_or_default(),
                }
                .into()
            },
        ),
        M::CallHierarchyOutgoingCalls { item, id } => spawn_reply::<CallHierarchyOutgoingCalls, _>(
            server,
            tx,
            aborts,
            id,
            CallHierarchyOutgoingCallsParams {
                item,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            |id, result| {
                LspCallHierarchyOutgoingCallsResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    calls: result.unwrap_or_default(),
                }
                .into()
            },
        ),

        M::PrepareTypeHierarchy { uri, position, id } => spawn_reply::<TypeHierarchyPrepare, _>(
            server,
            tx,
            aborts,
            id,
            TypeHierarchyPrepareParams {
                text_document_position_params: text_pos(uri, position),
                work_done_progress_params: Default::default(),
            },
            |id, result| {
                LspPrepareTypeHierarchyResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    items: result.unwrap_or_default(),
                }
                .into()
            },
        ),
        M::TypeHierarchySupertypes { item, id } => spawn_reply::<TypeHierarchySupertypes, _>(
            server,
            tx,
            aborts,
            id,
            TypeHierarchySupertypesParams {
                item,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            |id, result| {
                LspTypeHierarchySupertypesResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    items: result.unwrap_or_default(),
                }
                .into()
            },
        ),
        M::TypeHierarchySubtypes { item, id } => spawn_reply::<TypeHierarchySubtypes, _>(
            server,
            tx,
            aborts,
            id,
            TypeHierarchySubtypesParams {
                item,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            |id, result| {
                LspTypeHierarchySubtypesResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    items: result.unwrap_or_default(),
                }
                .into()
            },
        ),

        M::SemanticTokensFull { uri, id } => spawn_reply::<SemanticTokensFullRequest, _>(
            server,
            tx,
            aborts,
            id,
            SemanticTokensParams {
                text_document: TextDocumentIdentifier { uri },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            |id, result| {
                LspSemanticTokensResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    result,
                }
                .into()
            },
        ),
        M::SemanticTokensFullDelta {
            uri,
            previous_result_id,
            id,
        } => spawn_reply::<SemanticTokensFullDeltaRequest, _>(
            server,
            tx,
            aborts,
            id,
            SemanticTokensDeltaParams {
                text_document: TextDocumentIdentifier { uri },
                previous_result_id,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            |id, result| {
                LspSemanticTokensDeltaResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    result,
                }
                .into()
            },
        ),
        M::SemanticTokensRange { uri, range, id } => spawn_reply::<SemanticTokensRangeRequest, _>(
            server,
            tx,
            aborts,
            id,
            SemanticTokensRangeParams {
                text_document: TextDocumentIdentifier { uri },
                range,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            |id, result| {
                LspSemanticTokensRangeResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    result,
                }
                .into()
            },
        ),

        M::DocumentDiagnostic {
            uri,
            identifier,
            previous_result_id,
            id,
        } => spawn_reply::<DocumentDiagnosticRequest, _>(
            server,
            tx,
            aborts,
            id,
            DocumentDiagnosticParams {
                text_document: TextDocumentIdentifier { uri },
                identifier,
                previous_result_id,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            |id, report| {
                LspDocumentDiagnosticResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    report,
                }
                .into()
            },
        ),
        M::WorkspaceDiagnostic {
            identifier,
            previous_result_ids,
            id,
        } => spawn_reply::<WorkspaceDiagnosticRequest, _>(
            server,
            tx,
            aborts,
            id,
            WorkspaceDiagnosticParams {
                identifier,
                previous_result_ids,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            |id, report| {
                LspWorkspaceDiagnosticResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    report,
                }
                .into()
            },
        ),

        M::RespondConfiguration { request_id, items } => {
            fulfill_slot(&slots.configuration, request_id, items)
        }
        M::RespondApplyEdit {
            request_id,
            response,
        } => fulfill_slot(&slots.apply_edit, request_id, response),
        M::RespondShowMessageRequest { request_id, action } => {
            fulfill_slot(&slots.show_message, request_id, action)
        }
        M::RespondShowDocument {
            request_id,
            success,
        } => fulfill_slot(
            &slots.show_document,
            request_id,
            ShowDocumentResult { success },
        ),
        M::RespondWorkDoneProgressCreate { request_id } => {
            fulfill_slot(&slots.work_done_progress_create, request_id, ())
        }
        M::RespondRegisterCapability { request_id } => {
            fulfill_slot(&slots.register_capability, request_id, ())
        }
        M::RespondUnregisterCapability { request_id } => {
            fulfill_slot(&slots.unregister_capability, request_id, ())
        }
        M::RespondWorkspaceFolders {
            request_id,
            folders,
        } => fulfill_slot(&slots.workspace_folders, request_id, folders),
    }
}

fn flatten_goto(r: Option<GotoDefinitionResponse>) -> Vec<Location> {
    match r {
        Some(GotoDefinitionResponse::Scalar(loc)) => vec![loc],
        Some(GotoDefinitionResponse::Array(locs)) => locs,
        Some(GotoDefinitionResponse::Link(links)) => links
            .into_iter()
            .map(|link| Location {
                uri: link.target_uri,
                range: link.target_selection_range,
            })
            .collect(),
        None => Vec::new(),
    }
}
