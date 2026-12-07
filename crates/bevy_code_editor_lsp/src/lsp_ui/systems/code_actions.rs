//! Code actions: answers into the popup state, and running an action.

use bevy::prelude::*;

use bevy_code_editor::types::CodeEditor;

use super::super::state::{CodeActionsLifecycle, LspCodeActionsPopup};
use crate::lsp_ui::workspace_edit::{is_empty, WorkspaceEditRequested, WorkspaceEdits};
use bevy_lsp::{
    CodeActionOrCommand, LspCodeActionsResponse, LspDocumentOf, LspOutbound, LspRequest,
    LspRequestId,
};

pub fn on_lsp_code_actions(
    trigger: On<LspCodeActionsResponse>,
    mut query: Query<(&mut LspCodeActionsPopup, &mut CodeActionsLifecycle), With<CodeEditor>>,
) {
    let ev = trigger.event();
    let Ok((mut action_state, mut actions_lifecycle)) = query.get_mut(ev.entity) else {
        return;
    };
    #[cfg(debug_assertions)]
    debug!(
        "[LSP] CodeActions(id={}): {} action(s)",
        ev.id,
        ev.actions.len()
    );
    if !actions_lifecycle.accept_response(ev.id) {
        return;
    }
    action_state.actions = ev.actions.clone();
    // Grouped before the cut, so quick fixes aren't the ones cut.
    super::super::state::group_code_actions(&mut action_state.actions);
    action_state
        .actions
        .truncate(super::super::state::CODE_ACTIONS_MAX);
    action_state.selected_index = 0;
}

/// Execute a code action (emitting workspace edits if present, then dispatching
/// any attached command).
pub fn execute_code_action(
    entity: Entity,
    document_of: Option<&LspDocumentOf>,
    action: &CodeActionOrCommand,
    lsp_requests: &mut MessageWriter<LspRequest>,
    edits: &mut WorkspaceEdits,
    commands: &mut Commands,
) {
    match action {
        CodeActionOrCommand::Action(action) => {
            if let Some(edit) = &action.edit {
                match edits.apply(document_of.map_or(entity, |l| l.0), edit) {
                    Ok(rest) if is_empty(&rest) => {}
                    Ok(rest) => commands.trigger(WorkspaceEditRequested {
                        entity,
                        edit: rest,
                        reply: None,
                    }),
                    Err(err) => {
                        warn!("bevy_code_editor: code action not applied: {err}");
                        return;
                    }
                }
            }

            if let Some(command) = &action.command {
                lsp_requests.write(LspRequest::routed(
                    entity,
                    document_of,
                    LspOutbound::ExecuteCommand {
                        command: command.command.clone(),
                        arguments: command.arguments.clone().unwrap_or_default(),
                        id: LspRequestId::next(),
                    },
                ));
            }
        }
        CodeActionOrCommand::Command(command) => {
            lsp_requests.write(LspRequest::routed(
                entity,
                document_of,
                LspOutbound::ExecuteCommand {
                    command: command.command.clone(),
                    arguments: command.arguments.clone().unwrap_or_default(),
                    id: LspRequestId::next(),
                },
            ));
        }
    }
}
