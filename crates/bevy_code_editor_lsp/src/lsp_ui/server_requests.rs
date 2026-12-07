//! Answers to the requests a language server sends the client, for the ones
//! an editor widget can answer. Without an answer `bevy_lsp` fails the
//! request after a timeout and the server logs an error.
//!
//! - `workspace/applyEdit`: [`on_lsp_apply_edit`](super::workspace_edit::on_lsp_apply_edit).
//! - `workspace/configuration`: from [`LspWorkspaceSettings`] on the
//!   `LspClient`, `null` for every item without it.
//! - `client/registerCapability`, `client/unregisterCapability`,
//!   `window/workDoneProgress/create`: acknowledged.
//! - `workspace/workspaceFolders`: `null` (no folders).
//! - `workspace/inlayHint/refresh`: the editor's hints are requested again.
//!
//! `window/showMessageRequest` and `window/showDocument` need UI, so they are
//! the app's: observe `LspMessagePromptRequested` / `LspShowDocumentRequested`
//! on the `LspClient` and reply with `LspOutbound::RespondShowMessageRequest` /
//! `RespondShowDocument`.

use bevy::prelude::*;
use bevy_lsp::{
    LspConfigurationRequested, LspInlayHintRefreshRequested, LspOutbound,
    LspRegisterCapabilityRequested, LspRequest, LspUnregisterCapabilityRequested,
    LspWorkDoneProgressCreateRequested, LspWorkspaceFoldersRequested,
};

use bevy_code_editor::types::CodeEditor;

/// The settings a language server reads with `workspace/configuration`, on
/// the `LspClient` entity. An item's `section` (`"rust-analyzer.cargo"`) is a
/// dotted path into this value.
#[derive(Component, Clone, Debug, Default)]
pub struct LspWorkspaceSettings(pub serde_json::Value);

impl LspWorkspaceSettings {
    /// The value at `section`, or the whole value without one; `null` when
    /// the path doesn't exist.
    pub fn section(&self, section: Option<&str>) -> serde_json::Value {
        let Some(section) = section.filter(|s| !s.is_empty()) else {
            return self.0.clone();
        };
        section
            .split('.')
            .try_fold(&self.0, |value, key| value.get(key))
            .cloned()
            .unwrap_or(serde_json::Value::Null)
    }
}

pub(crate) fn on_lsp_configuration(
    trigger: On<LspConfigurationRequested>,
    settings: Query<&LspWorkspaceSettings>,
    mut lsp_requests: MessageWriter<LspRequest>,
) {
    let ev = trigger.event();
    let settings = settings.get(ev.entity).ok();
    let items = ev
        .items
        .iter()
        .map(|item| {
            settings.map_or(serde_json::Value::Null, |s| {
                s.section(item.section.as_deref())
            })
        })
        .collect();
    lsp_requests.write(LspRequest::direct(
        ev.entity,
        LspOutbound::RespondConfiguration {
            request_id: ev.request_id,
            items,
        },
    ));
}

pub(crate) fn on_lsp_register_capability(
    trigger: On<LspRegisterCapabilityRequested>,
    mut lsp_requests: MessageWriter<LspRequest>,
) {
    let ev = trigger.event();
    lsp_requests.write(LspRequest::direct(
        ev.entity,
        LspOutbound::RespondRegisterCapability {
            request_id: ev.request_id,
        },
    ));
}

pub(crate) fn on_lsp_unregister_capability(
    trigger: On<LspUnregisterCapabilityRequested>,
    mut lsp_requests: MessageWriter<LspRequest>,
) {
    let ev = trigger.event();
    lsp_requests.write(LspRequest::direct(
        ev.entity,
        LspOutbound::RespondUnregisterCapability {
            request_id: ev.request_id,
        },
    ));
}

pub(crate) fn on_lsp_work_done_progress_create(
    trigger: On<LspWorkDoneProgressCreateRequested>,
    mut lsp_requests: MessageWriter<LspRequest>,
) {
    let ev = trigger.event();
    lsp_requests.write(LspRequest::direct(
        ev.entity,
        LspOutbound::RespondWorkDoneProgressCreate {
            request_id: ev.request_id,
        },
    ));
}

pub(crate) fn on_lsp_workspace_folders(
    trigger: On<LspWorkspaceFoldersRequested>,
    mut lsp_requests: MessageWriter<LspRequest>,
) {
    let ev = trigger.event();
    lsp_requests.write(LspRequest::direct(
        ev.entity,
        LspOutbound::RespondWorkspaceFolders {
            request_id: ev.request_id,
            folders: None,
        },
    ));
}

/// The refresh is broadcast to the client and each attached document; the
/// editors drop their hints so the next tick requests them again.
pub(crate) fn on_lsp_inlay_hint_refresh(
    trigger: On<LspInlayHintRefreshRequested>,
    mut editors: Query<&mut crate::lsp_ui::state::LspInlayHints, With<CodeEditor>>,
) {
    if let Ok(mut hints) = editors.get_mut(trigger.event().entity) {
        hints.invalidate();
    }
}
