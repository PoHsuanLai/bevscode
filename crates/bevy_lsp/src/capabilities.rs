//! Per-entity LSP server capabilities. All `supports_*` predicates return
//! `false` until [`LspResponse::Initialized`](crate::LspResponse::Initialized)
//! has been observed.

use bevy_ecs::prelude::*;
use lsp_types::*;

/// Parsed server capabilities cached on the [`crate::LspClient`] entity (and
/// optionally synced onto attached document/editor entities).
#[derive(Component, Debug, Default, Clone)]
pub struct ServerCapabilities {
    inner: Option<lsp_types::ServerCapabilities>,
}

fn one_of_bool<T>(cap: &Option<OneOf<bool, T>>) -> bool {
    match cap {
        Some(OneOf::Left(b)) => *b,
        Some(OneOf::Right(_)) => true,
        None => false,
    }
}

macro_rules! simple_cap {
    ($cap:expr, $enum_ty:ident) => {
        !matches!($cap, None | Some($enum_ty::Simple(false)))
    };
}

macro_rules! one_of_predicates {
    ($( $(#[$meta:meta])* $fn_name:ident => $field:ident ),* $(,)?) => {
        $(
            $(#[$meta])*
            pub fn $fn_name(&self) -> bool {
                self.cap(|c| one_of_bool(&c.$field))
            }
        )*
    };
}

macro_rules! simple_predicates {
    ($( $(#[$meta:meta])* $fn_name:ident => $field:ident : $enum_ty:ident ),* $(,)?) => {
        $(
            $(#[$meta])*
            pub fn $fn_name(&self) -> bool {
                self.cap(|c| simple_cap!(c.$field, $enum_ty))
            }
        )*
    };
}

impl ServerCapabilities {
    pub fn new() -> Self {
        Self { inner: None }
    }

    pub fn set(&mut self, capabilities: lsp_types::ServerCapabilities) {
        self.inner = Some(capabilities);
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

    one_of_predicates! {
        /// Returns `true` if the server supports `textDocument/definition`.
        supports_definition => definition_provider,
        /// Returns `true` if the server supports `textDocument/references`.
        supports_references => references_provider,
        /// Returns `true` if the server supports `textDocument/formatting`.
        supports_formatting => document_formatting_provider,
        /// Returns `true` if the server supports `textDocument/inlayHint`.
        supports_inlay_hints => inlay_hint_provider,
        /// Returns `true` if the server supports `textDocument/documentHighlight`.
        supports_document_highlight => document_highlight_provider,
        /// Returns `true` if the server supports `textDocument/rename`.
        supports_rename => rename_provider,
        /// Returns `true` if the server supports `textDocument/documentSymbol`.
        supports_document_symbol => document_symbol_provider,
        /// Returns `true` if the server supports `workspace/symbol`.
        supports_workspace_symbol => workspace_symbol_provider,
        /// Returns `true` if the server supports `textDocument/rangeFormatting`.
        supports_range_formatting => document_range_formatting_provider,
        /// Returns `true` if the server supports `textDocument/moniker`.
        supports_moniker => moniker_provider,
    }

    simple_predicates! {
        /// Returns `true` if the server supports `textDocument/hover`.
        supports_hover => hover_provider: HoverProviderCapability,
        /// Returns `true` if the server supports `textDocument/codeAction`.
        supports_code_actions => code_action_provider: CodeActionProviderCapability,
        /// Returns `true` if the server supports `textDocument/declaration`.
        supports_declaration => declaration_provider: DeclarationCapability,
        /// Returns `true` if the server supports `textDocument/typeDefinition`.
        supports_type_definition => type_definition_provider: TypeDefinitionProviderCapability,
        /// Returns `true` if the server supports `textDocument/implementation`.
        supports_implementation => implementation_provider: ImplementationProviderCapability,
        /// Returns `true` if the server supports `textDocument/foldingRange`.
        supports_folding_range => folding_range_provider: FoldingRangeProviderCapability,
        /// Returns `true` if the server supports `textDocument/selectionRange`.
        supports_selection_range => selection_range_provider: SelectionRangeProviderCapability,
        /// Returns `true` if the server supports `textDocument/documentColor`.
        supports_document_color => color_provider: ColorProviderCapability,
        /// Returns `true` if the server supports `textDocument/linkedEditingRange`.
        supports_linked_editing_range => linked_editing_range_provider: LinkedEditingRangeServerCapabilities,
        /// Returns `true` if the server supports `textDocument/prepareCallHierarchy`.
        supports_call_hierarchy => call_hierarchy_provider: CallHierarchyServerCapability,
    }

    /// Trigger characters advertised for `textDocument/signatureHelp`.
    pub fn signature_help_triggers(&self) -> Vec<String> {
        self.inner
            .as_ref()
            .and_then(|c| {
                c.signature_help_provider
                    .as_ref()
                    .and_then(|p| p.trigger_characters.clone())
            })
            .unwrap_or_default()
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
    pub fn completion_triggers(&self) -> Vec<String> {
        self.inner
            .as_ref()
            .and_then(|c| {
                c.completion_provider
                    .as_ref()
                    .and_then(|p| p.trigger_characters.clone())
            })
            .unwrap_or_default()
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
        let mut caps = ServerCapabilities::new();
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
