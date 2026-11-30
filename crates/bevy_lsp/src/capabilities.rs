//! Per-entity LSP server capabilities. All `supports_*` predicates return
//! `false` until [`LspServerInitialized`](crate::LspServerInitialized)
//! has been observed.

use bevy_ecs::prelude::*;
use lsp_types::*;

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

    pub fn supports_hover(&self) -> bool {
        self.cap(|c| simple_cap!(c.hover_provider, HoverProviderCapability))
    }

    pub fn supports_definition(&self) -> bool {
        self.cap(|c| one_of_bool(&c.definition_provider))
    }

    pub fn supports_references(&self) -> bool {
        self.cap(|c| one_of_bool(&c.references_provider))
    }

    pub fn supports_formatting(&self) -> bool {
        self.cap(|c| one_of_bool(&c.document_formatting_provider))
    }

    pub fn supports_signature_help(&self) -> bool {
        self.cap(|c| c.signature_help_provider.is_some())
    }

    pub fn supports_code_actions(&self) -> bool {
        self.cap(|c| simple_cap!(c.code_action_provider, CodeActionProviderCapability))
    }

    pub fn supports_inlay_hints(&self) -> bool {
        self.cap(|c| one_of_bool(&c.inlay_hint_provider))
    }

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

    pub fn supports_document_highlight(&self) -> bool {
        self.cap(|c| one_of_bool(&c.document_highlight_provider))
    }

    pub fn supports_rename(&self) -> bool {
        self.cap(|c| one_of_bool(&c.rename_provider))
    }

    pub fn supports_prepare_rename(&self) -> bool {
        self.cap(|c| match &c.rename_provider {
            Some(OneOf::Right(opts)) => opts.prepare_provider.unwrap_or(false),
            _ => false,
        })
    }

    pub fn supports_declaration(&self) -> bool {
        self.cap(|c| simple_cap!(c.declaration_provider, DeclarationCapability))
    }

    pub fn supports_type_definition(&self) -> bool {
        self.cap(|c| simple_cap!(c.type_definition_provider, TypeDefinitionProviderCapability))
    }

    pub fn supports_implementation(&self) -> bool {
        self.cap(|c| simple_cap!(c.implementation_provider, ImplementationProviderCapability))
    }

    pub fn supports_document_symbol(&self) -> bool {
        self.cap(|c| one_of_bool(&c.document_symbol_provider))
    }

    pub fn supports_workspace_symbol(&self) -> bool {
        self.cap(|c| one_of_bool(&c.workspace_symbol_provider))
    }

    pub fn supports_folding_range(&self) -> bool {
        self.cap(|c| simple_cap!(c.folding_range_provider, FoldingRangeProviderCapability))
    }

    pub fn supports_selection_range(&self) -> bool {
        self.cap(|c| simple_cap!(c.selection_range_provider, SelectionRangeProviderCapability))
    }

    pub fn supports_range_formatting(&self) -> bool {
        self.cap(|c| one_of_bool(&c.document_range_formatting_provider))
    }

    pub fn supports_on_type_formatting(&self) -> bool {
        self.cap(|c| c.document_on_type_formatting_provider.is_some())
    }

    pub fn supports_document_link(&self) -> bool {
        self.cap(|c| c.document_link_provider.is_some())
    }

    pub fn supports_document_color(&self) -> bool {
        self.cap(|c| simple_cap!(c.color_provider, ColorProviderCapability))
    }

    pub fn supports_linked_editing_range(&self) -> bool {
        self.cap(|c| {
            simple_cap!(
                c.linked_editing_range_provider,
                LinkedEditingRangeServerCapabilities
            )
        })
    }

    pub fn supports_moniker(&self) -> bool {
        self.cap(|c| one_of_bool(&c.moniker_provider))
    }

    pub fn supports_call_hierarchy(&self) -> bool {
        self.cap(|c| simple_cap!(c.call_hierarchy_provider, CallHierarchyServerCapability))
    }

    pub fn supports_semantic_tokens(&self) -> bool {
        self.cap(|c| c.semantic_tokens_provider.is_some())
    }

    pub fn supports_pull_diagnostics(&self) -> bool {
        self.cap(|c| c.diagnostic_provider.is_some())
    }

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
