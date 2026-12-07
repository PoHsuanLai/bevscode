//! The bundled grammars: one module per enabled `lang-*` feature, each with
//! arborium's `language()` and `HIGHLIGHTS_QUERY`.
//!
//! `HIGHLIGHTS_QUERY` is a `&'static str` for most grammars, but a lazily
//! built `String` for the ones that combine queries (`typescript`, `tsx`,
//! `cpp`): pass `HIGHLIGHTS_QUERY.as_str()` for those.
//!
//! [`by_name`] builds a [`TreeSitterGrammar`] from one by its module's name,
//! and [`GrammarName`](crate::GrammarName) does it from a component (in a
//! scene, `GrammarName("rust")`).
//!
//! ```ignore
//! use bevy_tree_sitter::grammars;
//! let rust = grammars::by_name("rust").unwrap();
//! ```

use crate::TreeSitterGrammar;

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

/// The names [`by_name`] knows: the grammars this build bundles.
pub const NAMES: &[&str] = &[
    #[cfg(feature = "lang-bash")]
    "bash",
    #[cfg(feature = "lang-c")]
    "c",
    #[cfg(feature = "lang-cpp")]
    "cpp",
    #[cfg(feature = "lang-css")]
    "css",
    #[cfg(feature = "lang-go")]
    "go",
    #[cfg(feature = "lang-html")]
    "html",
    #[cfg(feature = "lang-javascript")]
    "javascript",
    #[cfg(feature = "lang-json")]
    "json",
    #[cfg(feature = "lang-markdown")]
    "markdown",
    #[cfg(feature = "lang-python")]
    "python",
    #[cfg(feature = "lang-ruby")]
    "ruby",
    #[cfg(feature = "lang-rust")]
    "rust",
    #[cfg(feature = "lang-toml")]
    "toml",
    #[cfg(feature = "lang-tsx")]
    "tsx",
    #[cfg(feature = "lang-typescript")]
    "typescript",
    #[cfg(feature = "lang-yaml")]
    "yaml",
];

/// The bundled grammar called `name` (its module's name here, as in
/// [`NAMES`]), or `None` if this build doesn't bundle it.
pub fn by_name(name: &str) -> Option<TreeSitterGrammar> {
    match name {
        #[cfg(feature = "lang-bash")]
        "bash" => Some(TreeSitterGrammar::new(
            bash::language().into(),
            bash::HIGHLIGHTS_QUERY,
        )),
        #[cfg(feature = "lang-c")]
        "c" => Some(TreeSitterGrammar::new(
            c::language().into(),
            c::HIGHLIGHTS_QUERY,
        )),
        #[cfg(feature = "lang-cpp")]
        "cpp" => Some(TreeSitterGrammar::new(
            cpp::language().into(),
            cpp::HIGHLIGHTS_QUERY.as_str(),
        )),
        #[cfg(feature = "lang-css")]
        "css" => Some(TreeSitterGrammar::new(
            css::language().into(),
            css::HIGHLIGHTS_QUERY,
        )),
        #[cfg(feature = "lang-go")]
        "go" => Some(TreeSitterGrammar::new(
            go::language().into(),
            go::HIGHLIGHTS_QUERY,
        )),
        #[cfg(feature = "lang-html")]
        "html" => Some(TreeSitterGrammar::new(
            html::language().into(),
            html::HIGHLIGHTS_QUERY,
        )),
        #[cfg(feature = "lang-javascript")]
        "javascript" => Some(TreeSitterGrammar::new(
            javascript::language().into(),
            javascript::HIGHLIGHTS_QUERY,
        )),
        #[cfg(feature = "lang-json")]
        "json" => Some(TreeSitterGrammar::new(
            json::language().into(),
            json::HIGHLIGHTS_QUERY,
        )),
        #[cfg(feature = "lang-markdown")]
        "markdown" => Some(TreeSitterGrammar::new(
            markdown::language().into(),
            markdown::HIGHLIGHTS_QUERY,
        )),
        #[cfg(feature = "lang-python")]
        "python" => Some(TreeSitterGrammar::new(
            python::language().into(),
            python::HIGHLIGHTS_QUERY,
        )),
        #[cfg(feature = "lang-ruby")]
        "ruby" => Some(TreeSitterGrammar::new(
            ruby::language().into(),
            ruby::HIGHLIGHTS_QUERY,
        )),
        #[cfg(feature = "lang-rust")]
        "rust" => Some(TreeSitterGrammar::new(
            rust::language().into(),
            rust::HIGHLIGHTS_QUERY,
        )),
        #[cfg(feature = "lang-toml")]
        "toml" => Some(TreeSitterGrammar::new(
            toml::language().into(),
            toml::HIGHLIGHTS_QUERY,
        )),
        #[cfg(feature = "lang-tsx")]
        "tsx" => Some(TreeSitterGrammar::new(
            tsx::language().into(),
            tsx::HIGHLIGHTS_QUERY.as_str(),
        )),
        #[cfg(feature = "lang-typescript")]
        "typescript" => Some(TreeSitterGrammar::new(
            typescript::language().into(),
            typescript::HIGHLIGHTS_QUERY.as_str(),
        )),
        #[cfg(feature = "lang-yaml")]
        "yaml" => Some(TreeSitterGrammar::new(
            yaml::language().into(),
            yaml::HIGHLIGHTS_QUERY,
        )),
        _ => None,
    }
}
