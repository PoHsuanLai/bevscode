//! What the editor tells a language server it handles.

use lsp_types::{
    ClientCapabilities, CompletionClientCapabilities, CompletionItemCapability,
    CompletionItemCapabilityResolveSupport, HoverClientCapabilities,
    InlayHintWorkspaceClientCapabilities, MarkupKind, RenameClientCapabilities,
    SignatureHelpClientCapabilities, SignatureInformationSettings, TextDocumentClientCapabilities,
    TextDocumentSyncClientCapabilities, WindowClientCapabilities, WorkspaceClientCapabilities,
    WorkspaceEditClientCapabilities,
};

/// The capabilities to send in `initialize` for an editor driven by
/// `lsp_ui`: snippets, commit characters, `preselect` and lazy
/// `completionItem/resolve` for completion; markdown in hover, completion
/// and signature help; `workspace/applyEdit` with `documentChanges`;
/// `workspace/configuration` ([`LspWorkspaceSettings`](super::LspWorkspaceSettings));
/// `didSave` ([`DocumentSaved`](super::DocumentSaved)); prepare-rename;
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
