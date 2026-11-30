//! Per-feature request handlers and hover content formatting.

use async_lsp::ServerSocket;
use bevy_ecs::prelude::Entity;
use lsp_types::request::{
    CodeActionRequest, Completion, HoverRequest, PrepareRenameRequest, SignatureHelpRequest,
};
use lsp_types::*;

use crate::client::{emit, spawn_request, text_pos, InflightAborts, Tx};
use crate::messages::{
    CodeActionOrCommand, LspCodeActionsResponse, LspCompletionResponse, LspHoverResponse,
    LspPrepareRenameResponse, LspSignatureHelpResponse,
};

pub(crate) fn completion(
    server: &ServerSocket,
    tx: &Tx,
    aborts: &InflightAborts,
    uri: Url,
    position: Position,
    id: u64,
) {
    let params = CompletionParams {
        text_document_position: text_pos(uri, position),
        work_done_progress_params: Default::default(),
        partial_result_params: Default::default(),
        context: None,
    };
    spawn_request::<Completion>(server, tx, aborts, Some(id), params, move |result, tx| {
        let (items, is_incomplete) = match result {
            Some(CompletionResponse::Array(items)) => (items, false),
            Some(CompletionResponse::List(list)) => (list.items, list.is_incomplete),
            None => (Vec::new(), false),
        };
        emit(
            tx,
            LspCompletionResponse {
                entity: Entity::PLACEHOLDER,
                id,
                items,
                is_incomplete,
            }
            .into(),
        );
    });
}

pub(crate) fn hover(
    server: &ServerSocket,
    tx: &Tx,
    aborts: &InflightAborts,
    uri: Url,
    position: Position,
    id: u64,
) {
    let params = HoverParams {
        text_document_position_params: text_pos(uri, position),
        work_done_progress_params: Default::default(),
    };
    spawn_request::<HoverRequest>(server, tx, aborts, Some(id), params, move |result, tx| {
        let (content, kind, range) = match result {
            Some(h) => {
                let (content, kind) = extract_hover_content(&h.contents);
                (content, kind, h.range)
            }
            None => (String::new(), MarkupKind::PlainText, None),
        };
        emit(
            tx,
            LspHoverResponse {
                entity: Entity::PLACEHOLDER,
                id,
                content,
                kind,
                range,
            }
            .into(),
        );
    });
}

pub(crate) fn signature_help(
    server: &ServerSocket,
    tx: &Tx,
    aborts: &InflightAborts,
    uri: Url,
    position: Position,
    id: u64,
) {
    let params = SignatureHelpParams {
        text_document_position_params: text_pos(uri, position),
        work_done_progress_params: Default::default(),
        context: None,
    };
    spawn_request::<SignatureHelpRequest>(
        server,
        tx,
        aborts,
        Some(id),
        params,
        move |result, tx| {
            let (signatures, active_signature, active_parameter) = match result {
                Some(sig) => (sig.signatures, sig.active_signature, sig.active_parameter),
                None => (Vec::new(), None, None),
            };
            emit(
                tx,
                LspSignatureHelpResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    signatures,
                    active_signature,
                    active_parameter,
                }
                .into(),
            );
        },
    );
}

pub(crate) fn code_action(
    server: &ServerSocket,
    tx: &Tx,
    aborts: &InflightAborts,
    uri: Url,
    range: Range,
    diagnostics: Vec<Diagnostic>,
    id: u64,
) {
    let params = CodeActionParams {
        text_document: TextDocumentIdentifier { uri },
        range,
        context: CodeActionContext {
            diagnostics,
            only: None,
            trigger_kind: None,
        },
        work_done_progress_params: Default::default(),
        partial_result_params: Default::default(),
    };
    spawn_request::<CodeActionRequest>(
        server,
        tx,
        aborts,
        Some(id),
        params,
        move |result, tx| {
            let actions = result
                .unwrap_or_default()
                .into_iter()
                .map(|a| match a {
                    lsp_types::CodeActionOrCommand::CodeAction(a) => {
                        CodeActionOrCommand::Action(Box::new(a))
                    }
                    lsp_types::CodeActionOrCommand::Command(c) => CodeActionOrCommand::Command(c),
                })
                .collect();
            emit(
                tx,
                LspCodeActionsResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    actions,
                }
                .into(),
            );
        },
    );
}

pub(crate) fn prepare_rename(
    server: &ServerSocket,
    tx: &Tx,
    aborts: &InflightAborts,
    uri: Url,
    position: Position,
    id: u64,
) {
    spawn_request::<PrepareRenameRequest>(
        server,
        tx,
        aborts,
        Some(id),
        text_pos(uri, position),
        move |result, tx| {
            let (range, placeholder) = match result {
                Some(PrepareRenameResponse::Range(range)) => (Some(range), None),
                Some(PrepareRenameResponse::RangeWithPlaceholder { range, placeholder }) => {
                    (Some(range), Some(placeholder))
                }
                // DefaultBehavior needs identifier-at-cursor, which the protocol layer can't compute.
                Some(PrepareRenameResponse::DefaultBehavior { .. }) | None => (None, None),
            };
            emit(
                tx,
                LspPrepareRenameResponse {
                    entity: Entity::PLACEHOLDER,
                    id,
                    range,
                    placeholder,
                }
                .into(),
            );
        },
    );
}

fn format_marked_string(ms: &MarkedString, fenced: bool) -> String {
    match ms {
        MarkedString::String(s) => s.clone(),
        MarkedString::LanguageString(ls) => {
            if fenced {
                format!("```{}\n{}\n```", ls.language, ls.value)
            } else {
                ls.value.clone()
            }
        }
    }
}

fn extract_hover_content(contents: &HoverContents) -> (String, MarkupKind) {
    match contents {
        HoverContents::Markup(markup) => (markup.value.clone(), markup.kind.clone()),
        HoverContents::Scalar(s) => {
            let kind = match s {
                MarkedString::String(_) => MarkupKind::PlainText,
                MarkedString::LanguageString(_) => MarkupKind::Markdown,
            };
            (format_marked_string(s, true), kind)
        }
        HoverContents::Array(arr) => {
            let any_lang = arr
                .iter()
                .any(|ms| matches!(ms, MarkedString::LanguageString(_)));
            let mut out = String::new();
            for (i, ms) in arr.iter().enumerate() {
                if i > 0 {
                    out.push('\n');
                }
                out.push_str(&format_marked_string(ms, any_lang));
            }
            let kind = if any_lang {
                MarkupKind::Markdown
            } else {
                MarkupKind::PlainText
            };
            (out, kind)
        }
    }
}
