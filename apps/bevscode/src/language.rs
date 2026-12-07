//! Which languages the app knows: a file's grammar and language server,
//! by extension. Starting a server spawns a process, so it is the app's
//! job, not the editor's; one server per language, started the first time
//! a file of that language opens.

use std::collections::HashMap;
use std::path::Path;

use bevy::prelude::*;
use bevy_lsp::{LspClient, LspOutbound, LspRequest};
use bevy_tree_sitter::{grammars, TreeSitterGrammar};

/// A language the app can open.
pub struct Language {
    /// The LSP language id.
    pub id: &'static str,
    pub extensions: &'static [&'static str],
    /// The language server's command and arguments, if the app starts one.
    pub server: Option<(&'static str, &'static [&'static str])>,
    grammar: fn() -> TreeSitterGrammar,
}

impl Language {
    /// The syntax-highlighting grammar.
    pub fn grammar(&self) -> TreeSitterGrammar {
        (self.grammar)()
    }
}

pub const LANGUAGES: &[Language] = &[
    Language {
        id: "rust",
        extensions: &["rs"],
        server: Some(("rust-analyzer", &[])),
        grammar: || {
            TreeSitterGrammar::new(
                grammars::rust::language().into(),
                grammars::rust::HIGHLIGHTS_QUERY,
            )
        },
    },
    Language {
        id: "c",
        extensions: &["c", "h"],
        server: Some(("clangd", &[])),
        grammar: || {
            TreeSitterGrammar::new(
                grammars::c::language().into(),
                grammars::c::HIGHLIGHTS_QUERY,
            )
        },
    },
    Language {
        id: "python",
        extensions: &["py"],
        server: Some(("pyright-langserver", &["--stdio"])),
        grammar: || {
            TreeSitterGrammar::new(
                grammars::python::language().into(),
                grammars::python::HIGHLIGHTS_QUERY,
            )
        },
    },
    Language {
        id: "toml",
        extensions: &["toml"],
        server: None,
        grammar: || {
            TreeSitterGrammar::new(
                grammars::toml::language().into(),
                grammars::toml::HIGHLIGHTS_QUERY,
            )
        },
    },
];

/// The language of `path`, by its extension.
pub fn language_for(path: &Path) -> Option<&'static Language> {
    let ext = path.extension()?.to_str()?;
    LANGUAGES.iter().find(|l| l.extensions.contains(&ext))
}

/// The running language servers, one `LspClient` entity per language id.
#[derive(Resource, Default)]
pub struct LanguageServers {
    clients: HashMap<&'static str, Entity>,
}

impl LanguageServers {
    /// The server for `language`, started (and sent `initialize` with
    /// `root`) if it isn't running yet. `None` if the app starts no server
    /// for it.
    pub fn get_or_start(
        &mut self,
        language: &'static Language,
        root: &Path,
        commands: &mut Commands,
        lsp_requests: &mut MessageWriter<LspRequest>,
    ) -> Option<Entity> {
        if let Some(&client) = self.clients.get(language.id) {
            return Some(client);
        }
        let (command, args) = language.server?;
        let root_uri = lsp_types::Url::from_directory_path(root).ok()?;
        let mut client = LspClient::new();
        client.start(command, args);
        let client = commands.spawn((client, Name::new(command))).id();
        lsp_requests.write(LspRequest::direct(
            client,
            LspOutbound::Initialize {
                root_uri,
                capabilities: Box::new(bevy_code_editor_lsp::lsp_ui::client_capabilities()),
            },
        ));
        self.clients.insert(language.id, client);
        Some(client)
    }
}

/// A server that couldn't start or died: say so, once, in the log.
pub(crate) fn report_crashed_server(crashed: On<bevy_lsp::LspServerCrashed>, names: Query<&Name>) {
    let name = names
        .get(crashed.entity)
        .map_or("language server", |n| n.as_str());
    warn!("{name} stopped: {:?}", crashed.reason);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_are_found_by_extension() {
        assert_eq!(language_for(Path::new("src/main.rs")).unwrap().id, "rust");
        assert_eq!(language_for(Path::new("x.h")).unwrap().id, "c");
        assert_eq!(language_for(Path::new("Cargo.toml")).unwrap().id, "toml");
        assert!(language_for(Path::new("README")).is_none());
        assert!(language_for(Path::new("notes.txt")).is_none());
    }

    #[test]
    fn every_grammar_compiles() {
        for language in LANGUAGES {
            assert!(
                language.grammar().create_provider().is_some(),
                "{}: highlight query",
                language.id
            );
        }
    }
}
