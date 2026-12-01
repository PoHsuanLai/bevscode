//! Proc macros internal to `bevy_lsp`.

use proc_macro::TokenStream;
use quote::quote;
use syn::{parse_macro_input, Data, DeriveInput, Error, Fields, Result, Type};

enum DispatchKind {
    /// Handled directly by the plugin; the derive generates no dispatch for it.
    Local,
    Broadcast,
    Inbound,
    Reply,
}

struct DispatchedVariant {
    ident: syn::Ident,
    event_ty: Type,
    kind: DispatchKind,
}

fn classify_variant(variant: &syn::Variant) -> Result<Option<DispatchKind>> {
    let mut found: Option<DispatchKind> = None;
    for attr in &variant.attrs {
        let kind = if attr.path().is_ident("broadcast") {
            Some(DispatchKind::Broadcast)
        } else if attr.path().is_ident("inbound") {
            Some(DispatchKind::Inbound)
        } else if attr.path().is_ident("reply") {
            Some(DispatchKind::Reply)
        } else if attr.path().is_ident("local") {
            Some(DispatchKind::Local)
        } else {
            None
        };

        if let Some(k) = kind {
            if !matches!(attr.meta, syn::Meta::Path(_)) {
                return Err(Error::new_spanned(
                    attr,
                    "expected bare attribute (`#[broadcast]`, `#[inbound]`, `#[reply]`, or `#[local]`)",
                ));
            }
            if found.is_some() {
                return Err(Error::new_spanned(
                    attr,
                    "variant may only have one of `#[broadcast]`, `#[inbound]`, `#[reply]`, or `#[local]`",
                ));
            }
            found = Some(k);
        }
    }
    Ok(found)
}

fn extract_single_tuple_type(variant: &syn::Variant) -> Result<Type> {
    match &variant.fields {
        Fields::Unnamed(fields) if fields.unnamed.len() == 1 => {
            Ok(fields.unnamed.first().expect("len == 1").ty.clone())
        }
        _ => Err(Error::new_spanned(
            variant,
            "annotated LspDispatch variants must be single-element tuple variants like `Hover(LspHoverResponse)`",
        )),
    }
}

fn expand_lsp_dispatch(input: &DeriveInput) -> Result<proc_macro2::TokenStream> {
    let Data::Enum(data_enum) = &input.data else {
        return Err(Error::new_spanned(
            input,
            "LspDispatch can only be derived on enums",
        ));
    };

    let mut dispatched = Vec::new();
    for variant in &data_enum.variants {
        let Some(kind) = classify_variant(variant)? else {
            // An unannotated variant would otherwise fall into `_ => {}` and silently drop events.
            return Err(Error::new_spanned(
                variant,
                "every LspDispatch variant needs `#[broadcast]`, `#[inbound]`, `#[reply]`, or `#[local]` (handled outside the derive)",
            ));
        };
        if matches!(kind, DispatchKind::Local) {
            continue;
        }
        let event_ty = extract_single_tuple_type(variant)?;
        dispatched.push(DispatchedVariant {
            ident: variant.ident.clone(),
            event_ty,
            kind,
        });
    }

    let enum_ident = &input.ident;
    let reply_idents: Vec<_> = dispatched
        .iter()
        .filter(|v| matches!(v.kind, DispatchKind::Reply))
        .map(|v| &v.ident)
        .collect();
    let broadcast_idents: Vec<_> = dispatched
        .iter()
        .filter(|v| matches!(v.kind, DispatchKind::Broadcast))
        .map(|v| &v.ident)
        .collect();
    let inbound_idents: Vec<_> = dispatched
        .iter()
        .filter(|v| matches!(v.kind, DispatchKind::Inbound))
        .map(|v| &v.ident)
        .collect();

    let from_impls = dispatched.iter().map(|v| {
        let var_ident = &v.ident;
        let event_ty = &v.event_ty;
        quote! {
            impl ::core::convert::From<#event_ty> for #enum_ident {
                fn from(event: #event_ty) -> Self {
                    Self::#var_ident(event)
                }
            }
        }
    });

    Ok(quote! {
        impl #enum_ident {
            /// Returns the request ID for request/response pairs, `None` for
            /// server-initiated notifications and inbound requests.
            pub(crate) fn response_id(&self) -> ::core::option::Option<crate::types::LspRequestId> {
                match self {
                    #(Self::#reply_idents(event) => ::core::option::Option::Some(event.id),)*
                    _ => ::core::option::Option::None,
                }
            }

            /// Triggers the corresponding `EntityEvent` on the resolved target
            /// entity (and attached documents for broadcast events).
            pub(crate) fn trigger_entity_event(
                self,
                service_entity: ::bevy_ecs::prelude::Entity,
                attached: ::core::option::Option<&crate::routing::LspAttachedDocuments>,
                mut origins: ::core::option::Option<&mut crate::routing::LspRequestOrigins>,
                commands: &mut ::bevy_ecs::prelude::Commands,
            ) {
                match self {
                    #(
                        Self::#broadcast_idents(event) => {
                            let mut service_event = event.clone();
                            service_event.entity = service_entity;
                            commands.trigger(service_event);
                            if let ::core::option::Option::Some(attached) = attached {
                                for doc_entity in attached.iter() {
                                    let mut doc_event = event.clone();
                                    doc_event.entity = doc_entity;
                                    commands.trigger(doc_event);
                                }
                            }
                        }
                    )*
                    #(
                        Self::#inbound_idents(mut event) => {
                            event.entity = service_entity;
                            commands.trigger(event);
                        }
                    )*
                    #(
                        Self::#reply_idents(mut event) => {
                            if origins
                                .as_deref_mut()
                                .is_some_and(|o| o.take_cancelled(event.id))
                            {
                                return;
                            }
                            let target = origins
                                .and_then(|o| o.resolve(event.id))
                                .unwrap_or(service_entity);
                            event.entity = target;
                            commands.trigger(event);
                        }
                    )*
                    _ => {}
                }
            }
        }

        #(#from_impls)*
    })
}

/// Derives `response_id`, `trigger_entity_event`, and `From<Event>` conversions
/// for `LspResponse` variants annotated with `#[broadcast]`, `#[inbound]`, or `#[reply]`.
/// Variants the plugin handles itself must say so with `#[local]`; any other unannotated
/// variant is a compile error.
///
/// Internal to `bevy_lsp`: the expansion refers to `::bevy_ecs`, `crate::routing` and
/// `crate::types`, so it only works inside that crate.
#[proc_macro_derive(LspDispatch, attributes(broadcast, inbound, reply, local))]
pub fn derive_lsp_dispatch(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match expand_lsp_dispatch(&input) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.to_compile_error().into(),
    }
}
