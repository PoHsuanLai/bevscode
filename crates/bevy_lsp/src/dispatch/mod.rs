//! Dispatches outgoing [`LspOutbound`] values over an `async_lsp::ServerSocket`.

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

use crate::client::{
    emit, fire, spawn_request, text_pos, InboundReply, InboundReplySlots, InflightAborts, Tx,
};
use crate::messages::{
    DocumentSymbols, LspCallHierarchyIncomingCallsResponse, LspCallHierarchyOutgoingCallsResponse,
    LspCodeActionResolveResponse, LspColorPresentationsResponse, LspCompletionItemResolveResponse,
    LspDeclarationResponse, LspDefinitionResponse, LspDocumentColorsResponse,
    LspDocumentDiagnosticResponse, LspDocumentHighlightsResponse, LspDocumentLinkResolveResponse,
    LspDocumentLinksResponse, LspDocumentSymbolsResponse, LspExecuteCommandResponse,
    LspFoldingRangesResponse, LspFormattingResponse, LspImplementationResponse,
    LspInlayHintResolveResponse, LspInlayHintsResponse, LspLinkedEditingRangesResponse,
    LspMonikersResponse, LspOnTypeFormattingResponse, LspOutbound, LspPrepareCallHierarchyResponse,
    LspPrepareTypeHierarchyResponse, LspRangeFormattingResponse, LspReferencesResponse,
    LspRenameResponse, LspResponse, LspSelectionRangesResponse, LspSemanticTokensDeltaResponse,
    LspSemanticTokensRangeResponse, LspSemanticTokensResponse, LspTypeDefinitionResponse,
    LspTypeHierarchySubtypesResponse, LspTypeHierarchySupertypesResponse,
    LspWillSaveWaitUntilResponse, LspWorkspaceDiagnosticResponse,
    LspWorkspaceSymbolResolveResponse, LspWorkspaceSymbolsResponse, WorkspaceSymbolResponseItem,
};
use crate::transport::MaybeSend;
use crate::types::{LspMethod, LspRequestId};

struct SpawnReplyCtx<'a> {
    server: &'a ServerSocket,
    tx: &'a Tx,
    aborts: &'a InflightAborts,
}

fn spawn_reply<R, F>(
    ctx: SpawnReplyCtx<'_>,
    id: LspRequestId,
    method: LspMethod,
    params: R::Params,
    into_response: F,
) where
    R: LspRequestTrait + 'static,
    R::Params: MaybeSend + 'static,
    R::Result: MaybeSend + 'static,
    F: FnOnce(LspRequestId, R::Result) -> LspResponse + MaybeSend + 'static,
{
    spawn_request::<R>(
        ctx.server,
        ctx.tx,
        ctx.aborts,
        id,
        method,
        params,
        move |result, tx| {
            emit(tx, into_response(id, result));
        },
    );
}

fn spawn_goto<R, F>(
    ctx: SpawnReplyCtx<'_>,
    method: LspMethod,
    uri: Url,
    position: Position,
    id: LspRequestId,
    build: F,
) where
    R: LspRequestTrait<Params = GotoDefinitionParams, Result = Option<GotoDefinitionResponse>>
        + 'static,
    F: FnOnce(LspRequestId, Vec<Location>) -> LspResponse + MaybeSend + 'static,
{
    let params = GotoDefinitionParams {
        text_document_position_params: text_pos(uri, position),
        work_done_progress_params: Default::default(),
        partial_result_params: Default::default(),
    };
    spawn_reply::<R, _>(ctx, id, method, params, move |id, result| {
        build(id, flatten_goto(result))
    });
}

pub(crate) fn dispatch(
    server: &ServerSocket,
    tx: &Tx,
    slots: &Arc<InboundReplySlots>,
    aborts: &InflightAborts,
    outbound: LspOutbound,
) {
    use LspOutbound as O;

    let ctx = || SpawnReplyCtx { server, tx, aborts };

    match outbound {
        // Handled directly in `LspClient::send`.
        O::Initialize { .. } | O::CancelRequest { .. } | O::Shutdown | O::Exit => {}

        O::WorkDoneProgressCancel { token } => {
            fire::<WorkDoneProgressCancel>(server, WorkDoneProgressCancelParams { token })
        }
        O::DidOpen {
            uri,
            language_id,
            version,
            text,
        } => fire::<DidOpenTextDocument>(
            server,
            DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri,
                    language_id: language_id.into_inner(),
                    version: version.get(),
                    text,
                },
            },
        ),
        O::DidChange {
            uri,
            version,
            changes,
        } => fire::<DidChangeTextDocument>(
            server,
            DidChangeTextDocumentParams {
                text_document: VersionedTextDocumentIdentifier {
                    uri,
                    version: version.get(),
                },
                content_changes: changes,
            },
        ),
        O::DidSave { uri, text } => fire::<DidSaveTextDocument>(
            server,
            DidSaveTextDocumentParams {
                text_document: TextDocumentIdentifier { uri },
                text,
            },
        ),
        O::DidClose { uri } => fire::<DidCloseTextDocument>(
            server,
            DidCloseTextDocumentParams {
                text_document: TextDocumentIdentifier { uri },
            },
        ),
        O::WillSave { uri, reason } => fire::<WillSaveTextDocument>(
            server,
            WillSaveTextDocumentParams {
                text_document: TextDocumentIdentifier { uri },
                reason,
            },
        ),
        O::WillSaveWaitUntil { uri, reason, id } => spawn_reply::<WillSaveWaitUntil, _>(
            ctx(),
            id,
            LspMethod::WillSaveWaitUntil,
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
        O::DidChangeConfiguration { settings } => {
            fire::<DidChangeConfiguration>(server, DidChangeConfigurationParams { settings })
        }
        O::DidChangeWatchedFiles { changes } => {
            fire::<DidChangeWatchedFiles>(server, DidChangeWatchedFilesParams { changes })
        }
        O::DidChangeWorkspaceFolders { event } => fire::<DidChangeWorkspaceFolders>(
            server,
            DidChangeWorkspaceFoldersParams { event: *event },
        ),

        O::Completion { uri, position, id } => {
            features::completion(server, tx, aborts, uri, position, id)
        }
        O::ResolveCompletionItem { item, id } => spawn_reply::<ResolveCompletionItem, _>(
            ctx(),
            id,
            LspMethod::ResolveCompletionItem,
            *item,
            |id, item| {
                LspCompletionItemResolveResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    item: Box::new(item),
                }
                .into()
            },
        ),
        O::Hover { uri, position, id } => features::hover(server, tx, aborts, uri, position, id),
        O::SignatureHelp { uri, position, id } => {
            features::signature_help(server, tx, aborts, uri, position, id)
        }

        O::GotoDeclaration { uri, position, id } => spawn_goto::<GotoDeclaration, _>(
            ctx(),
            LspMethod::GotoDeclaration,
            uri,
            position,
            id,
            |id, locations| {
                LspDeclarationResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    locations,
                }
                .into()
            },
        ),
        O::GotoDefinition { uri, position, id } => spawn_goto::<GotoDefinition, _>(
            ctx(),
            LspMethod::GotoDefinition,
            uri,
            position,
            id,
            |id, locations| {
                LspDefinitionResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    locations,
                }
                .into()
            },
        ),
        O::GotoTypeDefinition { uri, position, id } => spawn_goto::<GotoTypeDefinition, _>(
            ctx(),
            LspMethod::GotoTypeDefinition,
            uri,
            position,
            id,
            |id, locations| {
                LspTypeDefinitionResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    locations,
                }
                .into()
            },
        ),
        O::GotoImplementation { uri, position, id } => spawn_goto::<GotoImplementation, _>(
            ctx(),
            LspMethod::GotoImplementation,
            uri,
            position,
            id,
            |id, locations| {
                LspImplementationResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    locations,
                }
                .into()
            },
        ),

        O::References { uri, position, id } => spawn_reply::<References, _>(
            ctx(),
            id,
            LspMethod::References,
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
        O::DocumentHighlight { uri, position, id } => spawn_reply::<DocumentHighlightRequest, _>(
            ctx(),
            id,
            LspMethod::DocumentHighlight,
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
        O::DocumentSymbol { uri, id } => spawn_reply::<DocumentSymbolRequest, _>(
            ctx(),
            id,
            LspMethod::DocumentSymbol,
            DocumentSymbolParams {
                text_document: TextDocumentIdentifier { uri },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            |id, result| {
                let symbols = match result {
                    Some(DocumentSymbolResponse::Flat(items)) => DocumentSymbols::Flat(items),
                    Some(DocumentSymbolResponse::Nested(items)) => DocumentSymbols::Nested(items),
                    None => DocumentSymbols::Empty,
                };
                LspDocumentSymbolsResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    symbols,
                }
                .into()
            },
        ),
        O::WorkspaceSymbol { query, id } => spawn_reply::<WorkspaceSymbolRequest, _>(
            ctx(),
            id,
            LspMethod::WorkspaceSymbol,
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
        O::WorkspaceSymbolResolve { symbol, id } => spawn_reply::<WorkspaceSymbolResolve, _>(
            ctx(),
            id,
            LspMethod::WorkspaceSymbolResolve,
            *symbol,
            |id, symbol| {
                LspWorkspaceSymbolResolveResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    symbol: Box::new(symbol),
                }
                .into()
            },
        ),

        O::FoldingRange { uri, id } => spawn_reply::<FoldingRangeRequest, _>(
            ctx(),
            id,
            LspMethod::FoldingRange,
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
        O::SelectionRange { uri, positions, id } => spawn_reply::<SelectionRangeRequest, _>(
            ctx(),
            id,
            LspMethod::SelectionRange,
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

        O::CodeAction {
            uri,
            range,
            diagnostics,
            id,
        } => features::code_action(server, tx, aborts, uri, range, diagnostics, id),
        O::CodeActionResolve { action, id } => spawn_reply::<CodeActionResolveRequest, _>(
            ctx(),
            id,
            LspMethod::CodeActionResolve,
            *action,
            |id, action| {
                LspCodeActionResolveResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    action: Box::new(action),
                }
                .into()
            },
        ),
        O::Formatting { uri, options, id } => spawn_reply::<Formatting, _>(
            ctx(),
            id,
            LspMethod::Formatting,
            DocumentFormattingParams {
                text_document: TextDocumentIdentifier { uri },
                options,
                work_done_progress_params: Default::default(),
            },
            |id, result| {
                LspFormattingResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    edits: result.unwrap_or_default(),
                }
                .into()
            },
        ),
        O::RangeFormatting {
            uri,
            range,
            options,
            id,
        } => spawn_reply::<RangeFormatting, _>(
            ctx(),
            id,
            LspMethod::RangeFormatting,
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
        O::OnTypeFormatting {
            uri,
            position,
            ch,
            options,
            id,
        } => spawn_reply::<OnTypeFormatting, _>(
            ctx(),
            id,
            LspMethod::OnTypeFormatting,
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
        O::ExecuteCommand {
            command,
            arguments,
            id,
        } => spawn_reply::<ExecuteCommand, _>(
            ctx(),
            id,
            LspMethod::ExecuteCommand,
            ExecuteCommandParams {
                command,
                arguments,
                work_done_progress_params: Default::default(),
            },
            |id, result| {
                LspExecuteCommandResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    result,
                }
                .into()
            },
        ),

        O::InlayHint { uri, range, id } => spawn_reply::<InlayHintRequest, _>(
            ctx(),
            id,
            LspMethod::InlayHint,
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
        O::InlayHintResolve { hint, id } => spawn_reply::<InlayHintResolveRequest, _>(
            ctx(),
            id,
            LspMethod::InlayHintResolve,
            *hint,
            |id, hint| {
                LspInlayHintResolveResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    hint: Box::new(hint),
                }
                .into()
            },
        ),
        O::DocumentLink { uri, id } => spawn_reply::<DocumentLinkRequest, _>(
            ctx(),
            id,
            LspMethod::DocumentLink,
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
        O::DocumentLinkResolve { link, id } => spawn_reply::<DocumentLinkResolve, _>(
            ctx(),
            id,
            LspMethod::DocumentLinkResolve,
            *link,
            |id, link| {
                LspDocumentLinkResolveResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    link: Box::new(link),
                }
                .into()
            },
        ),
        O::DocumentColor { uri, id } => spawn_reply::<DocumentColor, _>(
            ctx(),
            id,
            LspMethod::DocumentColor,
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
        O::ColorPresentation {
            uri,
            color,
            range,
            id,
        } => spawn_reply::<ColorPresentationRequest, _>(
            ctx(),
            id,
            LspMethod::ColorPresentation,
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
        O::LinkedEditingRange { uri, position, id } => spawn_reply::<LinkedEditingRange, _>(
            ctx(),
            id,
            LspMethod::LinkedEditingRange,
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
        O::Moniker { uri, position, id } => spawn_reply::<MonikerRequest, _>(
            ctx(),
            id,
            LspMethod::Moniker,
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

        O::PrepareRename { uri, position, id } => {
            features::prepare_rename(server, tx, aborts, uri, position, id)
        }
        O::Rename {
            uri,
            position,
            new_name,
            id,
        } => spawn_reply::<Rename, _>(
            ctx(),
            id,
            LspMethod::Rename,
            RenameParams {
                text_document_position: text_pos(uri, position),
                new_name,
                work_done_progress_params: Default::default(),
            },
            |id, edit| {
                LspRenameResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    edit: edit.map(Box::new),
                }
                .into()
            },
        ),

        O::PrepareCallHierarchy { uri, position, id } => spawn_reply::<CallHierarchyPrepare, _>(
            ctx(),
            id,
            LspMethod::PrepareCallHierarchy,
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
        O::CallHierarchyIncomingCalls { item, id } => spawn_reply::<CallHierarchyIncomingCalls, _>(
            ctx(),
            id,
            LspMethod::CallHierarchyIncomingCalls,
            CallHierarchyIncomingCallsParams {
                item: *item,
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
        O::CallHierarchyOutgoingCalls { item, id } => spawn_reply::<CallHierarchyOutgoingCalls, _>(
            ctx(),
            id,
            LspMethod::CallHierarchyOutgoingCalls,
            CallHierarchyOutgoingCallsParams {
                item: *item,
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

        O::PrepareTypeHierarchy { uri, position, id } => spawn_reply::<TypeHierarchyPrepare, _>(
            ctx(),
            id,
            LspMethod::PrepareTypeHierarchy,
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
        O::TypeHierarchySupertypes { item, id } => spawn_reply::<TypeHierarchySupertypes, _>(
            ctx(),
            id,
            LspMethod::TypeHierarchySupertypes,
            TypeHierarchySupertypesParams {
                item: *item,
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
        O::TypeHierarchySubtypes { item, id } => spawn_reply::<TypeHierarchySubtypes, _>(
            ctx(),
            id,
            LspMethod::TypeHierarchySubtypes,
            TypeHierarchySubtypesParams {
                item: *item,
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

        O::SemanticTokensFull { uri, id } => spawn_reply::<SemanticTokensFullRequest, _>(
            ctx(),
            id,
            LspMethod::SemanticTokensFull,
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
        O::SemanticTokensFullDelta {
            uri,
            previous_result_id,
            id,
        } => spawn_reply::<SemanticTokensFullDeltaRequest, _>(
            ctx(),
            id,
            LspMethod::SemanticTokensFullDelta,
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
        O::SemanticTokensRange { uri, range, id } => spawn_reply::<SemanticTokensRangeRequest, _>(
            ctx(),
            id,
            LspMethod::SemanticTokensRange,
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

        O::DocumentDiagnostic {
            uri,
            identifier,
            previous_result_id,
            id,
        } => spawn_reply::<DocumentDiagnosticRequest, _>(
            ctx(),
            id,
            LspMethod::DocumentDiagnostic,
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
                    report: Box::new(report),
                }
                .into()
            },
        ),
        O::WorkspaceDiagnostic {
            identifier,
            previous_result_ids,
            id,
        } => spawn_reply::<WorkspaceDiagnosticRequest, _>(
            ctx(),
            id,
            LspMethod::WorkspaceDiagnostic,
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
                    report: Box::new(report),
                }
                .into()
            },
        ),

        O::RespondConfiguration { request_id, items } => {
            slots.fulfill(request_id, InboundReply::Configuration(items))
        }
        O::RespondApplyEdit {
            request_id,
            response,
        } => slots.fulfill(request_id, InboundReply::ApplyEdit(response)),
        O::RespondShowMessageRequest { request_id, action } => {
            slots.fulfill(request_id, InboundReply::ShowMessage(action))
        }
        O::RespondShowDocument {
            request_id,
            success,
        } => slots.fulfill(
            request_id,
            InboundReply::ShowDocument(ShowDocumentResult { success }),
        ),
        O::RespondWorkDoneProgressCreate { request_id } => {
            slots.fulfill(request_id, InboundReply::WorkDoneProgressCreate)
        }
        O::RespondRegisterCapability { request_id } => {
            slots.fulfill(request_id, InboundReply::RegisterCapability)
        }
        O::RespondUnregisterCapability { request_id } => {
            slots.fulfill(request_id, InboundReply::UnregisterCapability)
        }
        O::RespondWorkspaceFolders {
            request_id,
            folders,
        } => slots.fulfill(request_id, InboundReply::WorkspaceFolders(folders)),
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
