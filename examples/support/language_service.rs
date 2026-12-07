//! Starting a language server is the app's job: it spawns a process. The
//! examples' way, shared through `#[path]`. Needs the examples' `lsp`
//! feature (`bevy_code_editor_lsp`), and not on the web.

use bevy::prelude::*;
use bevy_lsp::{LspClient, LspOutbound, LspRequest};

/// Spawn an [`LspClient`] entity running `command args` and queue its
/// `initialize` request. Attach editors to it with
/// `bevy_code_editor_lsp::lsp_ui::attach_lsp`.
pub fn spawn_language_service(
    commands: &mut Commands,
    lsp_requests: &mut MessageWriter<LspRequest>,
    command: &str,
    args: &[&str],
    root_uri: lsp_types::Url,
    capabilities: lsp_types::ClientCapabilities,
) -> Entity {
    let mut client = LspClient::new();
    client.start(command, args);
    let client_entity = commands.spawn(client).id();
    lsp_requests.write(LspRequest::direct(
        client_entity,
        LspOutbound::Initialize {
            root_uri,
            capabilities: Box::new(capabilities),
        },
    ));
    client_entity
}
