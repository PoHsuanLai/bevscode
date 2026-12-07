//! Which languages the app knows: a file's grammar and language server,
//! by extension. Starting a server spawns a process, so it is the app's
//! job, not the editor's; one server per language, started the first time
//! a file of that language opens.

use std::collections::HashMap;
use std::path::Path;

use bevy::prelude::*;
use bevy_lsp::{LspClient, LspOutbound, LspRequest};

/// A language the app can open.
pub struct Language {
    /// The LSP language id.
    pub id: &'static str,
    /// The name shown in the status bar.
    pub name: &'static str,
    pub extensions: &'static [&'static str],
    /// The language server's command and arguments, if the app starts one.
    pub server: Option<(&'static str, &'static [&'static str])>,
    /// The syntax-highlighting grammar, by its name in
    /// `bevy_tree_sitter::grammars`.
    pub grammar: &'static str,
}

pub const LANGUAGES: &[Language] = &[
    Language {
        id: "rust",
        name: "Rust",
        extensions: &["rs"],
        server: Some(("rust-analyzer", &[])),
        grammar: "rust",
    },
    Language {
        id: "c",
        name: "C",
        extensions: &["c", "h"],
        server: Some(("clangd", &[])),
        grammar: "c",
    },
    Language {
        id: "python",
        name: "Python",
        extensions: &["py"],
        server: Some(("pyright-langserver", &["--stdio"])),
        grammar: "python",
    },
    Language {
        id: "toml",
        name: "TOML",
        extensions: &["toml"],
        server: None,
        grammar: "toml",
    },
];

/// The language of `path`, by its extension.
pub fn language_for(path: &Path) -> Option<&'static Language> {
    let ext = path.extension()?.to_str()?;
    LANGUAGES.iter().find(|l| l.extensions.contains(&ext))
}

/// The running language servers, one `LspClient` entity per language id,
/// and why each server that stopped did.
#[derive(Resource, Default)]
pub struct LanguageServers {
    clients: HashMap<&'static str, Entity>,
    failures: HashMap<&'static str, String>,
}

impl LanguageServers {
    /// The running server for the language `id`, if any.
    pub fn get(&self, id: &str) -> Option<Entity> {
        self.clients.get(id).copied()
    }

    #[cfg(test)]
    pub(crate) fn insert_for_test(&mut self, id: &'static str, client: Entity) {
        self.clients.insert(id, client);
    }

    /// Whether any server stopped and hasn't been started again.
    pub fn any_failed(&self) -> bool {
        !self.failures.is_empty()
    }

    /// Why the server for the language `id` stopped, until it is started
    /// again.
    pub fn failure(&self, id: &str) -> Option<&str> {
        self.failures.get(id).map(String::as_str)
    }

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
        self.failures.remove(language.id);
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

/// A server that couldn't start or died: keep why (the status bar shows
/// it), say so in the log, and forget the server, so the next file of its
/// language starts it again. Despawning the client detaches its editors.
///
/// The crash also reaches each document attached to the server (the
/// editors): only the app's own clients are handled, or the editor would
/// be despawned with them.
pub(crate) fn forget_crashed_server(
    crashed: On<bevy_lsp::LspServerCrashed>,
    names: Query<&Name>,
    servers: ResMut<LanguageServers>,
    commands: Commands,
) {
    let why = failure_message(&crashed);
    forget_server(crashed.entity, why, names, servers, commands);
}

/// A server that rejected `initialize` is forgotten too, or it would show
/// as starting for ever.
pub(crate) fn forget_uninitialized_server(
    failed: On<bevy_lsp::LspServerInitFailed>,
    names: Query<&Name>,
    servers: ResMut<LanguageServers>,
    commands: Commands,
) {
    let why = format!("initialize failed: {}", failed.error);
    forget_server(failed.entity, why, names, servers, commands);
}

fn forget_server(
    client: Entity,
    why: String,
    names: Query<&Name>,
    mut servers: ResMut<LanguageServers>,
    mut commands: Commands,
) {
    let servers = &mut *servers;
    let Some(language) = servers
        .clients
        .iter()
        .find_map(|(&language, &c)| (c == client).then_some(language))
    else {
        return;
    };
    let name = names.get(client).map_or("language server", |n| n.as_str());
    warn!("{name} stopped: {why}");
    servers.clients.remove(language);
    servers.failures.insert(language, why);
    if let Ok(mut client) = commands.get_entity(client) {
        client.despawn();
    }
}

/// What to say about a server that stopped: its last line on stderr that
/// reads as the cause (a rustup proxy's "error: Unknown binary
/// 'rust-analyzer' …", a panic), else the reason the client saw. The
/// last line alone is often a backtrace's tail.
fn failure_message(crashed: &bevy_lsp::LspServerCrashed) -> String {
    let cause = |line: &&String| {
        let line = line.to_ascii_lowercase();
        line.contains("error") || line.contains("panicked")
    };
    match crashed.stderr.iter().rev().find(cause) {
        Some(line) => line.clone(),
        None => crashed.reason.to_string(),
    }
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

    /// Review of #67: a server that couldn't start stayed in the map, so
    /// every later file of its language attached to the dead client.
    #[test]
    fn a_crashed_server_is_forgotten() {
        let mut app = App::new();
        app.init_resource::<LanguageServers>()
            .add_observer(forget_crashed_server);
        let client = app.world_mut().spawn(Name::new("rust-analyzer")).id();
        app.world_mut()
            .resource_mut::<LanguageServers>()
            .clients
            .insert("rust", client);
        app.world_mut().trigger(bevy_lsp::LspServerCrashed {
            entity: client,
            reason: bevy_lsp::LspCrashReason::ConnectFailed {
                message: "not found".into(),
            },
            stderr: Vec::new(),
        });
        app.world_mut().flush();
        let servers = app.world().resource::<LanguageServers>();
        assert_eq!(servers.get("rust"), None);
        assert_eq!(
            servers.failure("rust"),
            Some("transport connect failed: not found")
        );
        assert!(app.world().get_entity(client).is_err());
    }

    /// Review of #78: a server that rejected `initialize` showed as
    /// starting for ever.
    #[test]
    fn a_server_that_fails_to_initialize_is_forgotten() {
        let mut app = App::new();
        app.init_resource::<LanguageServers>()
            .add_observer(forget_uninitialized_server);
        let client = app.world_mut().spawn(Name::new("pyright")).id();
        app.world_mut()
            .resource_mut::<LanguageServers>()
            .clients
            .insert("python", client);
        app.world_mut().trigger(bevy_lsp::LspServerInitFailed {
            entity: client,
            error: bevy_lsp::LspProtocolError::ConnectionClosed,
        });
        app.world_mut().flush();
        let servers = app.world().resource::<LanguageServers>();
        assert_eq!(servers.get("python"), None);
        assert!(servers
            .failure("python")
            .is_some_and(|why| why.starts_with("initialize failed: ")));
        assert!(app.world().get_entity(client).is_err());
    }

    /// The crash reaches the server's documents too; an editor used to be
    /// despawned with its server (the window was left with no editor).
    #[test]
    fn a_crash_leaves_the_servers_editors() {
        let mut app = App::new();
        app.init_resource::<LanguageServers>()
            .add_observer(forget_crashed_server);
        let client = app.world_mut().spawn(Name::new("rust-analyzer")).id();
        let editor = app.world_mut().spawn(Name::new("CodeEditor")).id();
        app.world_mut()
            .resource_mut::<LanguageServers>()
            .insert_for_test("rust", client);
        for entity in [editor, client] {
            app.world_mut().trigger(bevy_lsp::LspServerCrashed {
                entity,
                reason: bevy_lsp::LspCrashReason::UnexpectedExit,
                stderr: Vec::new(),
            });
        }
        app.world_mut().flush();
        assert!(app.world().get_entity(editor).is_ok());
        assert!(app.world().get_entity(client).is_err());
        assert!(app.world().resource::<LanguageServers>().any_failed());
    }

    /// The server's own last word wins over the client's view of the exit.
    #[test]
    fn a_failure_says_what_the_server_printed() {
        let crashed = |stderr: &[&str]| bevy_lsp::LspServerCrashed {
            entity: Entity::PLACEHOLDER,
            reason: bevy_lsp::LspCrashReason::UnexpectedExit,
            stderr: stderr.iter().map(|s| s.to_string()).collect(),
        };
        assert_eq!(
            failure_message(&crashed(&["info: syncing", "error: Unknown binary"])),
            "error: Unknown binary"
        );
        assert_eq!(
            failure_message(&crashed(&[
                "thread 'main' panicked at src/main.rs:3:5",
                "note: run with `RUST_BACKTRACE=1` to display a backtrace",
            ])),
            "thread 'main' panicked at src/main.rs:3:5"
        );
        assert_eq!(
            failure_message(&crashed(&["info: syncing channel updates"])),
            "language server exited unexpectedly"
        );
        assert_eq!(
            failure_message(&crashed(&[])),
            "language server exited unexpectedly"
        );
    }

    #[test]
    fn every_grammar_compiles() {
        for language in LANGUAGES {
            assert!(
                bevy_tree_sitter::grammars::by_name(language.grammar)
                    .and_then(|grammar| grammar.create_provider())
                    .is_some(),
                "{}: highlight query",
                language.id
            );
        }
    }
}
