//! The bundled grammars: one module per enabled `lang-*` feature, each with
//! arborium's `language()` and `HIGHLIGHTS_QUERY`.
//!
//! `HIGHLIGHTS_QUERY` is a `&'static str` for most grammars, but a lazily
//! built `String` for the ones that combine queries (`typescript`, `tsx`,
//! `cpp`): pass `HIGHLIGHTS_QUERY.as_str()` for those.
//!
//! ```ignore
//! use bevy_tree_sitter::{grammars, TreeSitterGrammar};
//! let rust = TreeSitterGrammar::new(
//!     grammars::rust::language().into(),
//!     grammars::rust::HIGHLIGHTS_QUERY,
//! );
//! ```

#[cfg(feature = "lang-bash")]
pub use arborium::lang_bash as bash;
#[cfg(feature = "lang-c")]
pub use arborium::lang_c as c;
#[cfg(feature = "lang-cpp")]
pub use arborium::lang_cpp as cpp;
#[cfg(feature = "lang-css")]
pub use arborium::lang_css as css;
#[cfg(feature = "lang-go")]
pub use arborium::lang_go as go;
#[cfg(feature = "lang-html")]
pub use arborium::lang_html as html;
#[cfg(feature = "lang-javascript")]
pub use arborium::lang_javascript as javascript;
#[cfg(feature = "lang-json")]
pub use arborium::lang_json as json;
#[cfg(feature = "lang-markdown")]
pub use arborium::lang_markdown as markdown;
#[cfg(feature = "lang-python")]
pub use arborium::lang_python as python;
#[cfg(feature = "lang-ruby")]
pub use arborium::lang_ruby as ruby;
#[cfg(feature = "lang-rust")]
pub use arborium::lang_rust as rust;
#[cfg(feature = "lang-toml")]
pub use arborium::lang_toml as toml;
#[cfg(feature = "lang-tsx")]
pub use arborium::lang_tsx as tsx;
#[cfg(feature = "lang-typescript")]
pub use arborium::lang_typescript as typescript;
#[cfg(feature = "lang-yaml")]
pub use arborium::lang_yaml as yaml;
