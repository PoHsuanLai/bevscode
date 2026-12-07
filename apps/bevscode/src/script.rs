//! What a `BEVSCODE_SCRIPT` run can wait for (`until <name>`), beyond
//! time: the app's own states.

use bevscode::popups::PopupCard;
use bevscode_headless::ScriptConditionsAppExt;
use bevy::prelude::*;
use bevy_code_editor::diagnostics::Diagnostics;
use bevy_code_editor::types::CodeEditor;
use bevy_lsp::{LspClient, LspDocumentOf};

use crate::language::LanguageServers;

/// - `server-ready`: an editor's language server answered `initialize`.
/// - `server-failed`: a language server stopped or couldn't start.
/// - `diagnostics`: an editor shows diagnostics.
/// - `popup`: a popup card (completion, hover, …) is shown.
/// - `no-popup`: none is.
pub struct ScriptConditionsPlugin;

impl Plugin for ScriptConditionsPlugin {
    fn build(&self, app: &mut App) {
        app.add_script_condition(
            "server-ready",
            |editors: Query<Option<&LspDocumentOf>, With<CodeEditor>>,
             clients: Query<&LspClient>| {
                editors
                    .iter()
                    .any(|of| crate::status::server_ready(of, &clients))
            },
        )
        .add_script_condition("server-failed", |servers: Res<LanguageServers>| {
            servers.any_failed()
        })
        .add_script_condition("diagnostics", |editors: Query<&Diagnostics>| {
            editors.iter().any(|d| !d.0.is_empty())
        })
        .add_script_condition("popup", |cards: Query<(), With<PopupCard>>| {
            !cards.is_empty()
        })
        .add_script_condition("no-popup", |cards: Query<(), With<PopupCard>>| {
            cards.is_empty()
        });
    }
}
