//! Dispatches outgoing [`LspMessage`] values over an `async_lsp::ServerSocket`.

mod features;

use std::sync::Arc;

use async_lsp::ServerSocket;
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
    ResolveCompletionItem, SelectionRangeRequest, SemanticTokensFullDeltaRequest,
    SemanticTokensFullRequest, SemanticTokensRangeRequest, TypeHierarchyPrepare,
    TypeHierarchySubtypes, TypeHierarchySupertypes, WillSaveWaitUntil, WorkspaceDiagnosticRequest,
    WorkspaceSymbolRequest, WorkspaceSymbolResolve,
};
use lsp_types::*;

use crate::client::fulfill_slot;
use crate::client::{emit, fire, spawn_request, text_pos, InboundReplySlots, InflightAborts, Tx};
use crate::messages::{LspMessage, LspResponse, WorkspaceSymbolResponseItem};

pub(crate) fn dispatch(
    server: &ServerSocket,
    tx: &Tx,
    slots: &Arc<InboundReplySlots>,
    aborts: &InflightAborts,
    message: LspMessage,
) {
    use LspMessage as M;

    macro_rules! goto_req {
        ($req:ty, $resp_var:ident, $uri:expr, $pos:expr, $id:expr) => {{
            let id = $id;
            let params = GotoDefinitionParams {
                text_document_position_params: text_pos($uri, $pos),
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            };
            spawn_request::<$req>(server, tx, aborts, Some(id), params, move |result, tx| {
                emit(
                    tx,
                    LspResponse::$resp_var {
                        id,
                        locations: flatten_goto(result),
                    },
                );
            });
        }};
    }

    macro_rules! opt_req {
        ($req:ty, $params:expr, $id:expr, $resp_var:ident . $field:ident) => {{
            let id = $id;
            spawn_request::<$req>(server, tx, aborts, Some(id), $params, move |result, tx| {
                emit(
                    tx,
                    LspResponse::$resp_var {
                        id,
                        $field: result.unwrap_or_default(),
                    },
                );
            });
        }};
    }

    macro_rules! raw_req {
        ($req:ty, $params:expr, $id:expr, $resp_var:ident . $field:ident) => {{
            let id = $id;
            spawn_request::<$req>(server, tx, aborts, Some(id), $params, move |result, tx| {
                emit(
                    tx,
                    LspResponse::$resp_var {
                        id,
                        $field: result,
                    },
                );
            });
        }};
    }

    macro_rules! doc_params {
        ($ty:ident, $uri:expr) => {
            $ty {
                text_document: TextDocumentIdentifier { uri: $uri },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            }
        };
    }

    macro_rules! pos_params {
        ($ty:ident, $uri:expr, $pos:expr) => {
            $ty {
                text_document_position_params: text_pos($uri, $pos),
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            }
        };
    }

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
        M::WillSaveWaitUntil { uri, reason, id } => opt_req!(
            WillSaveWaitUntil,
            WillSaveTextDocumentParams {
                text_document: TextDocumentIdentifier { uri },
                reason,
            },
            id,
            WillSaveWaitUntil.edits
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
            raw_req!(ResolveCompletionItem, *item, id, ResolvedCompletionItem.item)
        }
        M::Hover { uri, position, id } => features::hover(server, tx, aborts, uri, position, id),
        M::SignatureHelp { uri, position, id } => {
            features::signature_help(server, tx, aborts, uri, position, id)
        }

        M::GotoDeclaration { uri, position, id } => {
            goto_req!(GotoDeclaration, Declaration, uri, position, id)
        }
        M::GotoDefinition { uri, position, id } => {
            goto_req!(GotoDefinition, Definition, uri, position, id)
        }
        M::GotoTypeDefinition { uri, position, id } => {
            goto_req!(GotoTypeDefinition, TypeDefinition, uri, position, id)
        }
        M::GotoImplementation { uri, position, id } => {
            goto_req!(GotoImplementation, Implementation, uri, position, id)
        }

        M::References { uri, position, id } => opt_req!(
            References,
            ReferenceParams {
                text_document_position: text_pos(uri, position),
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
                context: ReferenceContext {
                    include_declaration: true,
                },
            },
            id,
            References.locations
        ),
        M::DocumentHighlight { uri, position, id } => opt_req!(
            DocumentHighlightRequest,
            pos_params!(DocumentHighlightParams, uri, position),
            id,
            DocumentHighlights.highlights
        ),
        M::DocumentSymbol { uri, id } => spawn_request::<DocumentSymbolRequest>(
            server,
            tx,
            aborts,
            Some(id),
            doc_params!(DocumentSymbolParams, uri),
            move |result, tx| {
                let (flat, nested) = match result {
                    Some(DocumentSymbolResponse::Flat(items)) => (items, Vec::new()),
                    Some(DocumentSymbolResponse::Nested(items)) => (Vec::new(), items),
                    None => (Vec::new(), Vec::new()),
                };
                emit(tx, LspResponse::DocumentSymbols { id, flat, nested });
            },
        ),
        M::WorkspaceSymbol { query, id } => spawn_request::<WorkspaceSymbolRequest>(
            server,
            tx,
            aborts,
            Some(id),
            WorkspaceSymbolParams {
                query,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            move |result, tx| {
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
                emit(tx, LspResponse::WorkspaceSymbols { id, symbols });
            },
        ),
        M::WorkspaceSymbolResolve { symbol, id } => {
            raw_req!(
                WorkspaceSymbolResolve,
                symbol,
                id,
                ResolvedWorkspaceSymbol.symbol
            )
        }

        M::FoldingRange { uri, id } => opt_req!(
            FoldingRangeRequest,
            doc_params!(FoldingRangeParams, uri),
            id,
            FoldingRanges.ranges
        ),
        M::SelectionRange { uri, positions, id } => opt_req!(
            SelectionRangeRequest,
            SelectionRangeParams {
                text_document: TextDocumentIdentifier { uri },
                positions,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            id,
            SelectionRanges.ranges
        ),

        M::CodeAction {
            uri,
            range,
            diagnostics,
            id,
        } => features::code_action(server, tx, aborts, uri, range, diagnostics, id),
        M::CodeActionResolve { action, id } => {
            raw_req!(
                CodeActionResolveRequest,
                *action,
                id,
                ResolvedCodeAction.action
            )
        }
        M::Format { uri, options, id } => opt_req!(
            Formatting,
            DocumentFormattingParams {
                text_document: TextDocumentIdentifier { uri },
                options,
                work_done_progress_params: Default::default(),
            },
            id,
            Format.edits
        ),
        M::RangeFormatting {
            uri,
            range,
            options,
            id,
        } => opt_req!(
            RangeFormatting,
            DocumentRangeFormattingParams {
                text_document: TextDocumentIdentifier { uri },
                range,
                options,
                work_done_progress_params: Default::default(),
            },
            id,
            RangeFormatting.edits
        ),
        M::OnTypeFormatting {
            uri,
            position,
            ch,
            options,
            id,
        } => opt_req!(
            OnTypeFormatting,
            DocumentOnTypeFormattingParams {
                text_document_position: text_pos(uri, position),
                ch,
                options,
            },
            id,
            OnTypeFormatting.edits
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

        M::InlayHint { uri, range, id } => opt_req!(
            InlayHintRequest,
            InlayHintParams {
                text_document: TextDocumentIdentifier { uri },
                range,
                work_done_progress_params: Default::default(),
            },
            id,
            InlayHints.hints
        ),
        M::InlayHintResolve { hint, id } => {
            raw_req!(InlayHintResolveRequest, hint, id, ResolvedInlayHint.hint)
        }
        M::DocumentLink { uri, id } => opt_req!(
            DocumentLinkRequest,
            doc_params!(DocumentLinkParams, uri),
            id,
            DocumentLinks.links
        ),
        M::DocumentLinkResolve { link, id } => {
            raw_req!(DocumentLinkResolve, link, id, ResolvedDocumentLink.link)
        }
        M::DocumentColor { uri, id } => raw_req!(
            DocumentColor,
            doc_params!(DocumentColorParams, uri),
            id,
            DocumentColors.colors
        ),
        M::ColorPresentation {
            uri,
            color,
            range,
            id,
        } => raw_req!(
            ColorPresentationRequest,
            ColorPresentationParams {
                text_document: TextDocumentIdentifier { uri },
                color,
                range,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            id,
            ColorPresentations.presentations
        ),
        M::LinkedEditingRange { uri, position, id } => raw_req!(
            LinkedEditingRange,
            LinkedEditingRangeParams {
                text_document_position_params: text_pos(uri, position),
                work_done_progress_params: Default::default(),
            },
            id,
            LinkedEditingRanges.ranges
        ),
        M::Moniker { uri, position, id } => opt_req!(
            MonikerRequest,
            pos_params!(MonikerParams, uri, position),
            id,
            Monikers.monikers
        ),

        M::PrepareRename { uri, position, id } => {
            features::prepare_rename(server, tx, aborts, uri, position, id)
        }
        M::Rename {
            uri,
            position,
            new_name,
            id,
        } => raw_req!(
            Rename,
            RenameParams {
                text_document_position: text_pos(uri, position),
                new_name,
                work_done_progress_params: Default::default(),
            },
            id,
            Rename.edit
        ),

        M::PrepareCallHierarchy { uri, position, id } => opt_req!(
            CallHierarchyPrepare,
            CallHierarchyPrepareParams {
                text_document_position_params: text_pos(uri, position),
                work_done_progress_params: Default::default(),
            },
            id,
            PrepareCallHierarchy.items
        ),
        M::CallHierarchyIncomingCalls { item, id } => opt_req!(
            CallHierarchyIncomingCalls,
            CallHierarchyIncomingCallsParams {
                item,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            id,
            CallHierarchyIncomingCalls.calls
        ),
        M::CallHierarchyOutgoingCalls { item, id } => opt_req!(
            CallHierarchyOutgoingCalls,
            CallHierarchyOutgoingCallsParams {
                item,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            id,
            CallHierarchyOutgoingCalls.calls
        ),

        M::PrepareTypeHierarchy { uri, position, id } => opt_req!(
            TypeHierarchyPrepare,
            TypeHierarchyPrepareParams {
                text_document_position_params: text_pos(uri, position),
                work_done_progress_params: Default::default(),
            },
            id,
            PrepareTypeHierarchy.items
        ),
        M::TypeHierarchySupertypes { item, id } => opt_req!(
            TypeHierarchySupertypes,
            TypeHierarchySupertypesParams {
                item,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            id,
            TypeHierarchySupertypes.items
        ),
        M::TypeHierarchySubtypes { item, id } => opt_req!(
            TypeHierarchySubtypes,
            TypeHierarchySubtypesParams {
                item,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            id,
            TypeHierarchySubtypes.items
        ),

        M::SemanticTokensFull { uri, id } => raw_req!(
            SemanticTokensFullRequest,
            doc_params!(SemanticTokensParams, uri),
            id,
            SemanticTokens.result
        ),
        M::SemanticTokensFullDelta {
            uri,
            previous_result_id,
            id,
        } => raw_req!(
            SemanticTokensFullDeltaRequest,
            SemanticTokensDeltaParams {
                text_document: TextDocumentIdentifier { uri },
                previous_result_id,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            id,
            SemanticTokensDelta.result
        ),
        M::SemanticTokensRange { uri, range, id } => raw_req!(
            SemanticTokensRangeRequest,
            SemanticTokensRangeParams {
                text_document: TextDocumentIdentifier { uri },
                range,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            id,
            SemanticTokensRange.result
        ),

        M::DocumentDiagnostic {
            uri,
            identifier,
            previous_result_id,
            id,
        } => raw_req!(
            DocumentDiagnosticRequest,
            DocumentDiagnosticParams {
                text_document: TextDocumentIdentifier { uri },
                identifier,
                previous_result_id,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            id,
            DocumentDiagnostic.report
        ),
        M::WorkspaceDiagnostic {
            identifier,
            previous_result_ids,
            id,
        } => raw_req!(
            WorkspaceDiagnosticRequest,
            WorkspaceDiagnosticParams {
                identifier,
                previous_result_ids,
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
            id,
            WorkspaceDiagnostic.report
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
