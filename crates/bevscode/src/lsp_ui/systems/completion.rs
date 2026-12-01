//! Completion: handle completion + resolved-completion responses into popup state.

use bevy::ecs::query::QueryData;
use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;

use crate::text_view::InstancedText;
use crate::types::{CodeEditor, CursorState};

use super::super::completion::{CompletionResolveState, LspCompletionPopup};
use super::super::state::CompletionLifecycle;
use bevy_lsp::{LspCompletionItemResolveResponse, LspCompletionResponse};

#[derive(QueryData)]
#[query_data(mutable)]
pub struct CompletionResponseRow {
    cursor_state: &'static CursorState,
    buffer: &'static InstancedText<RopeBuffer>,
    completion_state: &'static mut LspCompletionPopup,
    completion_lifecycle: &'static mut CompletionLifecycle,
    suggest: Option<&'static crate::settings::Suggest>,
}

/// Drop stale completion responses, reset resolve cache, and decide visibility
/// based on whether the cursor is still in the prefix word.
pub fn on_lsp_completion(
    trigger: On<LspCompletionResponse>,
    mut query: Query<CompletionResponseRow, With<CodeEditor>>,
) {
    let ev = trigger.event();
    let Ok(row) = query.get_mut(ev.entity) else {
        return;
    };
    let CompletionResponseRowItem {
        cursor_state,
        buffer,
        mut completion_state,
        mut completion_lifecycle,
        suggest,
    } = row;
    trace!(
        "[LSP] Completion(id={}): {} items, incomplete={}",
        ev.id,
        ev.items.len(),
        ev.is_incomplete
    );
    if !completion_lifecycle.accept_response(ev.id) {
        return;
    }
    let cursor_in_prefix = {
        let pos = cursor_state.cursor_pos;
        let start = completion_state.start_char_index;
        let max_prefix_len = buffer.len_chars().saturating_sub(start);
        let end_max = start + max_prefix_len;
        if pos < start || pos > end_max {
            false
        } else {
            let slice: String = buffer.slice(start..pos).chars().collect();
            slice.chars().all(|c| c.is_alphanumeric() || c == '_')
        }
    };
    completion_state.items = ev.items.clone();
    completion_state.is_incomplete = ev.is_incomplete;
    completion_state.visible = cursor_in_prefix && !completion_state.items.is_empty();
    let mode = suggest
        .map(|s| s.selection_mode)
        .unwrap_or(crate::settings::SuggestSelection::First);
    let filtered = completion_state.filtered_items();
    completion_state.selected_index = completion_state
        .preselect_index(&filtered, mode)
        .unwrap_or(0);
    completion_state.invalidate_resolves();
}

pub fn on_lsp_resolved_completion(
    trigger: On<LspCompletionItemResolveResponse>,
    mut query: Query<&mut LspCompletionPopup, With<CodeEditor>>,
) {
    let ev = trigger.event();
    let Ok(mut completion_state) = query.get_mut(ev.entity) else {
        return;
    };
    trace!(
        "[LSP] CompletionItemResolve(id={}, label={})",
        ev.id,
        ev.item.label
    );
    if matches!(
        &completion_state.resolve_state,
        CompletionResolveState::InFlight { label, request_id }
            if *request_id == ev.id && label == &ev.item.label
    ) {
        completion_state
            .resolved
            .insert(ev.item.label.clone(), (*ev.item).clone());
        completion_state.resolve_state = CompletionResolveState::Idle;
    }
}
