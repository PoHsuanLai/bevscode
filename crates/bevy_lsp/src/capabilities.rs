//! Per-entity LSP server capabilities. All `supports_*` predicates return
//! `false` until [`LspServerInitialized`](crate::LspServerInitialized)
//! has been observed.

use bevy_ecs::prelude::*;
use lsp_types::*;

/// Parsed server capabilities cached on the [`crate::LspClient`] entity (and
/// optionally synced onto attached document/editor entities).
#[derive(Component, Debug, Default, Clone)]
pub struct LspServerCapabilities {
    inner: Option<lsp_types::ServerCapabilities>,
}

fn one_of_bool<T>(cap: &Option<OneOf<bool, T>>) -> bool {
    match cap {
        Some(OneOf::Left(b)) => *b,
        Some(OneOf::Right(_)) => true,
        None => false,
    }
}

impl LspServerCapabilities {
    pub fn new() -> Self {
        Self { inner: None }
    }

    pub fn set(&mut self, capabilities: lsp_types::ServerCapabilities) {
        self.inner = Some(capabilities);
    }

    /// Forget them, as when the server stopped: every `supports_*` is
    /// `false` again.
    pub fn clear(&mut self) {
        self.inner = None;
    }

    pub fn get(&self) -> Option<&lsp_types::ServerCapabilities> {
        self.inner.as_ref()
    }

    fn cap<F>(&self, f: F) -> bool
    where
        F: FnOnce(&lsp_types::ServerCapabilities) -> bool,
    {
        self.inner.as_ref().is_some_and(f)
    }

    /// Returns `true` if the server supports `textDocument/completion`.
    pub fn supports_completion(&self) -> bool {
        self.cap(|c| c.completion_provider.is_some())
    }

    /// Falls back to `false` when the server omits `completionProvider.resolveProvider`.
    pub fn supports_completion_resolve(&self) -> bool {
        self.inner
            .as_ref()
            .and_then(|c| c.completion_provider.as_ref())
            .and_then(|p| p.resolve_provider)
            .unwrap_or(false)
    }

    /// Returns `true` if the server supports `textDocument/signatureHelp`.
    pub fn supports_signature_help(&self) -> bool {
        self.cap(|c| c.signature_help_provider.is_some())
    }

    /// Returns `true` if the server supports `textDocument/onTypeFormatting`.
    pub fn supports_on_type_formatting(&self) -> bool {
        self.cap(|c| c.document_on_type_formatting_provider.is_some())
    }

    /// Returns `true` if the server supports `textDocument/documentLink`.
    pub fn supports_document_link(&self) -> bool {
        self.cap(|c| c.document_link_provider.is_some())
    }

    /// Returns `true` if the server supports semantic tokens.
    pub fn supports_semantic_tokens(&self) -> bool {
        self.cap(|c| c.semantic_tokens_provider.is_some())
    }

    /// Returns `true` if the server supports pull diagnostics (`textDocument/diagnostic`).
    pub fn supports_pull_diagnostics(&self) -> bool {
        self.cap(|c| c.diagnostic_provider.is_some())
    }

    /// Returns `true` if the server supports `textDocument/definition`.
    pub fn supports_definition(&self) -> bool {
        self.cap(|c| one_of_bool(&c.definition_provider))
    }

    /// Returns `true` if the server supports `textDocument/references`.
    pub fn supports_references(&self) -> bool {
        self.cap(|c| one_of_bool(&c.references_provider))
    }

    /// Returns `true` if the server supports `textDocument/formatting`.
    pub fn supports_formatting(&self) -> bool {
        self.cap(|c| one_of_bool(&c.document_formatting_provider))
    }

    /// Returns `true` if the server supports `textDocument/inlayHint`.
    pub fn supports_inlay_hints(&self) -> bool {
        self.cap(|c| one_of_bool(&c.inlay_hint_provider))
    }

    /// Returns `true` if the server supports `textDocument/documentHighlight`.
    pub fn supports_document_highlight(&self) -> bool {
        self.cap(|c| one_of_bool(&c.document_highlight_provider))
    }

    /// Returns `true` if the server supports `textDocument/rename`.
    pub fn supports_rename(&self) -> bool {
        self.cap(|c| one_of_bool(&c.rename_provider))
    }

    /// Returns `true` if the server supports `textDocument/documentSymbol`.
    pub fn supports_document_symbol(&self) -> bool {
        self.cap(|c| one_of_bool(&c.document_symbol_provider))
    }

    /// Returns `true` if the server supports `workspace/symbol`.
    pub fn supports_workspace_symbol(&self) -> bool {
        self.cap(|c| one_of_bool(&c.workspace_symbol_provider))
    }

    /// Returns `true` if the server supports `textDocument/rangeFormatting`.
    pub fn supports_range_formatting(&self) -> bool {
        self.cap(|c| one_of_bool(&c.document_range_formatting_provider))
    }

    /// Returns `true` if the server supports `textDocument/moniker`.
    pub fn supports_moniker(&self) -> bool {
        self.cap(|c| one_of_bool(&c.moniker_provider))
    }

    /// Returns `true` if the server supports `textDocument/hover`.
    pub fn supports_hover(&self) -> bool {
        self.cap(|c| {
            !matches!(
                c.hover_provider,
                None | Some(HoverProviderCapability::Simple(false))
            )
        })
    }

    /// Returns `true` if the server supports `textDocument/codeAction`.
    pub fn supports_code_actions(&self) -> bool {
        self.cap(|c| {
            !matches!(
                c.code_action_provider,
                None | Some(CodeActionProviderCapability::Simple(false))
            )
        })
    }

    /// Returns `true` if the server supports `textDocument/declaration`.
    pub fn supports_declaration(&self) -> bool {
        self.cap(|c| {
            !matches!(
                c.declaration_provider,
                None | Some(DeclarationCapability::Simple(false))
            )
        })
    }

    /// Returns `true` if the server supports `textDocument/typeDefinition`.
    pub fn supports_type_definition(&self) -> bool {
        self.cap(|c| {
            !matches!(
                c.type_definition_provider,
                None | Some(TypeDefinitionProviderCapability::Simple(false))
            )
        })
    }

    /// Returns `true` if the server supports `textDocument/implementation`.
    pub fn supports_implementation(&self) -> bool {
        self.cap(|c| {
            !matches!(
                c.implementation_provider,
                None | Some(ImplementationProviderCapability::Simple(false))
            )
        })
    }

    /// Returns `true` if the server supports `textDocument/foldingRange`.
    pub fn supports_folding_range(&self) -> bool {
        self.cap(|c| {
            !matches!(
                c.folding_range_provider,
                None | Some(FoldingRangeProviderCapability::Simple(false))
            )
        })
    }

    /// Returns `true` if the server supports `textDocument/selectionRange`.
    pub fn supports_selection_range(&self) -> bool {
        self.cap(|c| {
            !matches!(
                c.selection_range_provider,
                None | Some(SelectionRangeProviderCapability::Simple(false))
            )
        })
    }

    /// Returns `true` if the server supports `textDocument/documentColor`.
    pub fn supports_document_color(&self) -> bool {
        self.cap(|c| {
            !matches!(
                c.color_provider,
                None | Some(ColorProviderCapability::Simple(false))
            )
        })
    }

    /// Returns `true` if the server supports `textDocument/linkedEditingRange`.
    pub fn supports_linked_editing_range(&self) -> bool {
        self.cap(|c| {
            !matches!(
                c.linked_editing_range_provider,
                None | Some(LinkedEditingRangeServerCapabilities::Simple(false))
            )
        })
    }

    /// Returns `true` if the server supports `textDocument/prepareCallHierarchy`.
    pub fn supports_call_hierarchy(&self) -> bool {
        self.cap(|c| {
            !matches!(
                c.call_hierarchy_provider,
                None | Some(CallHierarchyServerCapability::Simple(false))
            )
        })
    }

    /// Trigger characters advertised for `textDocument/signatureHelp`.
    pub fn signature_help_triggers(&self) -> &[String] {
        self.inner
            .as_ref()
            .and_then(|c| c.signature_help_provider.as_ref())
            .and_then(|p| p.trigger_characters.as_deref())
            .unwrap_or(&[])
    }

    /// Whether `textDocument/didSave` should carry the document text
    /// (`textDocumentSync.save.includeText`).
    pub fn save_includes_text(&self) -> bool {
        use lsp_types::{TextDocumentSyncCapability, TextDocumentSyncSaveOptions};
        self.cap(|c| {
            matches!(
                &c.text_document_sync,
                Some(TextDocumentSyncCapability::Options(o))
                    if matches!(
                        &o.save,
                        Some(TextDocumentSyncSaveOptions::SaveOptions(s)) if s.include_text == Some(true)
                    )
            )
        })
    }

    /// Negotiated per LSP 3.17+. Spec default (omitted field) is UTF-16.
    pub fn position_encoding(&self) -> crate::pos::PositionEncoding {
        use lsp_types::PositionEncodingKind;
        let raw = self
            .inner
            .as_ref()
            .and_then(|c| c.position_encoding.as_ref());
        match raw {
            Some(k) if *k == PositionEncodingKind::UTF8 => crate::pos::PositionEncoding::Utf8,
            Some(k) if *k == PositionEncodingKind::UTF32 => crate::pos::PositionEncoding::Utf32,
            _ => crate::pos::PositionEncoding::Utf16,
        }
    }

    /// Trigger characters advertised for `textDocument/completion`.
    pub fn completion_triggers(&self) -> &[String] {
        self.inner
            .as_ref()
            .and_then(|c| c.completion_provider.as_ref())
            .and_then(|p| p.trigger_characters.as_deref())
            .unwrap_or(&[])
    }

    /// Characters that accept any completion item, from
    /// `completionProvider.allCommitCharacters`.
    pub fn completion_commit_characters(&self) -> &[String] {
        self.inner
            .as_ref()
            .and_then(|c| c.completion_provider.as_ref())
            .and_then(|p| p.all_commit_characters.as_deref())
            .unwrap_or(&[])
    }

    /// Returns `true` if the server supports `textDocument/prepareRename`.
    pub fn supports_prepare_rename(&self) -> bool {
        self.cap(|c| match &c.rename_provider {
            Some(OneOf::Right(opts)) => opts.prepare_provider.unwrap_or(false),
            _ => false,
        })
    }

    /// Returns `true` if the server supports `codeAction/resolve`.
    pub fn supports_code_action_resolve(&self) -> bool {
        self.inner
            .as_ref()
            .and_then(|c| c.code_action_provider.as_ref())
            .and_then(|p| match p {
                CodeActionProviderCapability::Options(opts) => opts.resolve_provider,
                _ => None,
            })
            .unwrap_or(false)
    }

    /// Returns `true` if the server supports `inlayHint/resolve`.
    pub fn supports_inlay_hint_resolve(&self) -> bool {
        self.inner
            .as_ref()
            .and_then(|c| match c.inlay_hint_provider.as_ref()? {
                OneOf::Right(InlayHintServerCapabilities::Options(opts)) => opts.resolve_provider,
                OneOf::Right(InlayHintServerCapabilities::RegistrationOptions(opts)) => {
                    opts.inlay_hint_options.resolve_provider
                }
                _ => None,
            })
            .unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_false_capabilities_report_unsupported() {
        let mut caps = LspServerCapabilities::new();
        assert!(!caps.supports_declaration());
        assert!(!caps.supports_hover());

        caps.set(lsp_types::ServerCapabilities {
            hover_provider: Some(HoverProviderCapability::Simple(false)),
            declaration_provider: Some(DeclarationCapability::Simple(false)),
            type_definition_provider: Some(TypeDefinitionProviderCapability::Simple(false)),
            implementation_provider: Some(ImplementationProviderCapability::Simple(false)),
            workspace_symbol_provider: Some(OneOf::Left(false)),
            folding_range_provider: Some(FoldingRangeProviderCapability::Simple(false)),
            selection_range_provider: Some(SelectionRangeProviderCapability::Simple(false)),
            color_provider: Some(ColorProviderCapability::Simple(false)),
            linked_editing_range_provider: Some(LinkedEditingRangeServerCapabilities::Simple(
                false,
            )),
            moniker_provider: Some(OneOf::Left(false)),
            call_hierarchy_provider: Some(CallHierarchyServerCapability::Simple(false)),
            ..Default::default()
        });

        assert!(!caps.supports_hover());
        assert!(!caps.supports_declaration());
        assert!(!caps.supports_type_definition());
        assert!(!caps.supports_implementation());
        assert!(!caps.supports_workspace_symbol());
        assert!(!caps.supports_folding_range());
        assert!(!caps.supports_selection_range());
        assert!(!caps.supports_document_color());
        assert!(!caps.supports_linked_editing_range());
        assert!(!caps.supports_moniker());
        assert!(!caps.supports_call_hierarchy());
    }
}
