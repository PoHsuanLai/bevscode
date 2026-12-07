//! What the editor tells a language server it handles.

use lsp_types::{
    ClientCapabilities, CodeActionCapabilityResolveSupport, CodeActionClientCapabilities,
    CodeActionKind, CodeActionKindLiteralSupport, CodeActionLiteralSupport,
    CompletionClientCapabilities, CompletionItemCapability, CompletionItemCapabilityResolveSupport,
    HoverClientCapabilities, InlayHintWorkspaceClientCapabilities, MarkupKind,
    RenameClientCapabilities, SignatureHelpClientCapabilities, SignatureInformationSettings,
    TextDocumentClientCapabilities, TextDocumentSyncClientCapabilities, WindowClientCapabilities,
    WorkspaceClientCapabilities, WorkspaceEditClientCapabilities,
};

/// The capabilities to send in `initialize` for an editor driven by
/// `lsp_ui`: snippets, commit characters, `preselect` and lazy
/// `completionItem/resolve` for completion; markdown in hover, completion
/// and signature help; `workspace/applyEdit` with `documentChanges`;
/// `workspace/configuration` ([`LspWorkspaceSettings`](super::LspWorkspaceSettings));
/// `didSave` ([`DocumentSaved`](super::DocumentSaved)); code actions as
/// literals (quick fixes, refactors, source actions; servers such as
/// rust-analyzer send none to a client that doesn't say so), resolved for
/// their edit when applied; prepare-rename;
/// inlay-hint refresh; work-done progress. Start from it and add what the
/// app handles itself.
pub fn client_capabilities() -> ClientCapabilities {
    let markdown = || Some(vec![MarkupKind::Markdown, MarkupKind::PlainText]);
    ClientCapabilities {
        workspace: Some(WorkspaceClientCapabilities {
            apply_edit: Some(true),
            workspace_edit: Some(WorkspaceEditClientCapabilities {
                document_changes: Some(true),
                ..Default::default()
            }),
            configuration: Some(true),
            inlay_hint: Some(InlayHintWorkspaceClientCapabilities {
                refresh_support: Some(true),
            }),
            ..Default::default()
        }),
        text_document: Some(TextDocumentClientCapabilities {
            synchronization: Some(TextDocumentSyncClientCapabilities {
                did_save: Some(true),
                ..Default::default()
            }),
            completion: Some(CompletionClientCapabilities {
                completion_item: Some(CompletionItemCapability {
                    snippet_support: Some(true),
                    commit_characters_support: Some(true),
                    documentation_format: markdown(),
                    preselect_support: Some(true),
                    insert_replace_support: Some(true),
                    // A label's signature and origin apart from it, to
                    // draw dimmed; without it a server joins them to the
                    // label (`clone()(as Clone)`).
                    label_details_support: Some(true),
                    resolve_support: Some(CompletionItemCapabilityResolveSupport {
                        properties: vec![
                            "documentation".into(),
                            "detail".into(),
                            "additionalTextEdits".into(),
                        ],
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            code_action: Some(CodeActionClientCapabilities {
                code_action_literal_support: Some(CodeActionLiteralSupport {
                    code_action_kind: CodeActionKindLiteralSupport {
                        value_set: [
                            CodeActionKind::EMPTY,
                            CodeActionKind::QUICKFIX,
                            CodeActionKind::REFACTOR,
                            CodeActionKind::REFACTOR_EXTRACT,
                            CodeActionKind::REFACTOR_INLINE,
                            CodeActionKind::REFACTOR_REWRITE,
                            CodeActionKind::SOURCE,
                            CodeActionKind::SOURCE_ORGANIZE_IMPORTS,
                        ]
                        .into_iter()
                        .map(|kind| kind.as_str().to_string())
                        .collect(),
                    },
                }),
                is_preferred_support: Some(true),
                data_support: Some(true),
                resolve_support: Some(CodeActionCapabilityResolveSupport {
                    properties: vec!["edit".into()],
                }),
                ..Default::default()
            }),
            hover: Some(HoverClientCapabilities {
                content_format: markdown(),
                ..Default::default()
            }),
            signature_help: Some(SignatureHelpClientCapabilities {
                signature_information: Some(SignatureInformationSettings {
                    documentation_format: markdown(),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            rename: Some(RenameClientCapabilities {
                prepare_support: Some(true),
                ..Default::default()
            }),
            ..Default::default()
        }),
        window: Some(WindowClientCapabilities {
            work_done_progress: Some(true),
            ..Default::default()
        }),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// rust-analyzer answers code actions with nothing at all unless the
    /// client takes them as literals: the popup always came up empty.
    #[test]
    fn code_actions_are_taken_as_literals() {
        let actions = client_capabilities()
            .text_document
            .and_then(|t| t.code_action)
            .expect("code action capabilities");
        let kinds = actions
            .code_action_literal_support
            .expect("literal support")
            .code_action_kind
            .value_set;
        for kind in [CodeActionKind::QUICKFIX, CodeActionKind::REFACTOR] {
            assert!(kinds.iter().any(|k| k == kind.as_str()), "{kind:?}");
        }
        assert!(actions.resolve_support.is_some());
    }
}
