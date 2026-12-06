//! LSP completion glue shared by the keyboard follow-up and the popup
//! interceptors.

#[cfg(feature = "lsp")]
use crate::types::*;
#[cfg(feature = "lsp")]
use bevy::prelude::{Entity, MessageWriter};
#[cfg(feature = "lsp")]
use ropey::Rope;

#[cfg(feature = "lsp")]
use crate::lsp_ui::completion::LspCompletionPopup;
#[cfg(feature = "lsp")]
use bevy::log::trace;
#[cfg(feature = "lsp")]
use bevy_lsp::{
    CharOffset, LspDocument, LspDocumentOf, LspOutbound, LspRequest, LspServerCapabilities,
    PositionEncoding,
};

#[cfg(feature = "lsp")]
pub fn apply_completion(
    cursor_pos: usize,
    completion_state: &mut LspCompletionPopup,
    completion_lifecycle: &mut crate::lsp_ui::state::CompletionLifecycle,
    queue: &mut bevy_instanced_text_editor::CodeEditQueue,
) {
    let filtered = completion_state.filtered_items();
    if let Some(item) = filtered.get(completion_state.selected_index) {
        // Up to the caret as the editor applies it, so a char typed in the
        // same frame is covered too.
        let start = completion_state.start_char_index;
        if start <= cursor_pos {
            queue.push(bevy_instanced_text_editor::CodeEdit::ReplaceToCaret {
                start,
                text: item.insert_text().to_string(),
            });
        }
    }
    completion_state.dismiss();
    completion_lifecycle.dismiss();
}

#[cfg(feature = "lsp")]
pub fn find_word_start(rope: &ropey::Rope, cursor_pos: usize) -> usize {
    if cursor_pos == 0 {
        return 0;
    }

    let mut pos = cursor_pos;
    while pos > 0 {
        let prev_char = rope.char(pos - 1);
        if prev_char.is_alphanumeric() || prev_char == '_' {
            pos -= 1;
        } else {
            break;
        }
    }
    pos
}

#[cfg(feature = "lsp")]
pub fn update_completion_filter(
    cursor: &CursorState,
    rope: &Rope,
    completion_state: &mut LspCompletionPopup,
) {
    let cursor_pos = cursor.position.0.min(rope.len_chars());
    let start = completion_state.start_char_index;

    if cursor_pos > start && start <= rope.len_chars() {
        let filter_text: String = rope.slice(start..cursor_pos).chars().collect();
        completion_state.filter = filter_text;
        completion_state.selected_index = 0;
        completion_state.scroll_offset = 0;

        trace!("[LSP] Filter updated: '{}'", completion_state.filter);
    } else {
        completion_state.filter.clear();
        completion_state.scroll_offset = 0;
    }
}

#[cfg(feature = "lsp")]
#[allow(clippy::too_many_arguments)]
pub fn request_completion(
    entity: Entity,
    document_of: Option<&LspDocumentOf>,
    capabilities: Option<&LspServerCapabilities>,
    cursor: &CursorState,
    rope: &Rope,
    completion_state: &mut LspCompletionPopup,
    completion_lifecycle: &mut crate::lsp_ui::state::CompletionLifecycle,
    lsp_document: Option<&LspDocument>,
    lsp_requests: &mut MessageWriter<LspRequest>,
) {
    let cursor_pos = cursor.position.0.min(rope.len_chars());
    let encoding = capabilities
        .map(LspServerCapabilities::position_encoding)
        .unwrap_or(PositionEncoding::Utf16);
    let lsp_position = bevy_lsp::rope_char_to_lsp_position(rope, CharOffset(cursor_pos), encoding);

    if let Some(doc) = lsp_document {
        trace!(
            "[LSP] Requesting completion at line={}, char={}, visible={}, start_idx={}",
            lsp_position.line,
            lsp_position.character,
            completion_state.visible,
            completion_state.start_char_index
        );

        if !completion_state.visible {
            completion_state.start_char_index = find_word_start(rope, cursor_pos);
            completion_state.items.clear();
            completion_state.selected_index = 0;
            completion_state.filter.clear();
            completion_state.initial_query.clear();
            completion_state.is_incomplete = false;
        }

        // Skip the LSP round-trip when the previous result was complete and
        // the new prefix is just an extension of the initial query — local
        // refilter is enough.
        let new_query: String = rope
            .slice(completion_state.start_char_index..cursor_pos)
            .chars()
            .collect();
        let can_refilter_locally = !completion_state.is_incomplete
            && !completion_state.items.is_empty()
            && !completion_state.initial_query.is_empty()
            && new_query.starts_with(&completion_state.initial_query);

        if !can_refilter_locally {
            let id = completion_lifecycle.new_request();
            lsp_requests.write(LspRequest::routed(
                entity,
                document_of,
                LspOutbound::Completion {
                    uri: doc.uri.clone(),
                    position: lsp_position,
                    id,
                },
            ));
            if completion_state.initial_query.is_empty() {
                completion_state.initial_query = new_query.clone();
            }
        }

        completion_state.filter = new_query;
        completion_state.update_word_completions(rope, CharOffset(cursor_pos));
        completion_state.visible =
            !completion_state.word_items.is_empty() || !completion_state.items.is_empty();
    } else {
        if !completion_state.visible {
            completion_state.start_char_index = find_word_start(rope, cursor_pos);
            completion_state.items.clear();
            completion_state.selected_index = 0;
            completion_state.filter.clear();
        }

        completion_state.update_word_completions(rope, CharOffset(cursor_pos));
        completion_state.visible = true;

        trace!(
            "[bevy_code_editor] No LSP document URI - using word completions only ({} words)",
            completion_state.word_items.len()
        );
    }
}
