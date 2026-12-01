use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy_instanced_text_editor::{
    AnchorBias, EditHistoryState, EditKind, RopeBuffer, SelectionState,
};
use bevy_lsp::{LspDocumentOf, LspOutbound, LspRequest, LspRequestId, LspServerCapabilities};

use crate::text_view::InstancedText;
use crate::types::events::{CompletionApplied, CompletionDismissed};
use crate::types::{CodeEditor, CursorState};

use super::super::completion::{CompletionResolveState, LspCompletionPopup, UnifiedCompletionItem};
use super::super::snippet;
use super::super::state::{CompletionLifecycle, SessionTabstop, TabstopSession};
use super::tabstops::focus_tabstop;

type ApplyCompletionQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut SelectionState,
        &'static mut EditHistoryState,
        &'static mut CursorState,
        &'static mut InstancedText<RopeBuffer>,
        &'static mut LspCompletionPopup,
        &'static mut CompletionLifecycle,
        &'static mut TabstopSession,
    ),
    With<CodeEditor>,
>;

type DismissCompletionQuery<'w, 's> = Query<
    'w,
    's,
    (
        Ref<'static, CursorState>,
        &'static InstancedText<RopeBuffer>,
        &'static mut LspCompletionPopup,
        &'static mut CompletionLifecycle,
    ),
    With<CodeEditor>,
>;

pub fn listen_dismiss_completion(
    mut events: MessageReader<CompletionDismissed>,
    mut query: Query<(&mut LspCompletionPopup, &mut CompletionLifecycle), With<CodeEditor>>,
    input_focus: Res<InputFocus>,
) {
    let Some(focused) = input_focus.get() else {
        return;
    };
    let Ok((mut completion_state, mut completion_lifecycle)) = query.get_mut(focused) else {
        return;
    };
    for _event in events.read() {
        completion_state.dismiss();
        completion_lifecycle.dismiss();
    }
}

/// Selection-change driver for `completionItem/resolve`. Owns the `&mut`
/// access to the popup; reads the local "last selected" cursor and fires
/// the resolve request when the selection has moved to an item we don't
/// have cached docs for.
pub fn drive_completion_resolve(
    mut query: Query<
        (
            Entity,
            &mut LspCompletionPopup,
            &LspServerCapabilities,
            Option<&LspDocumentOf>,
        ),
        With<CodeEditor>,
    >,
    mut lsp_requests: MessageWriter<LspRequest>,
    mut last_selected: Local<Option<(Entity, usize)>>,
    input_focus: Res<InputFocus>,
) {
    let Some(focused) = input_focus.get() else {
        *last_selected = None;
        return;
    };
    let Ok((entity, mut popup, caps, document_of)) = query.get_mut(focused) else {
        *last_selected = None;
        return;
    };
    if !popup.visible {
        *last_selected = None;
        return;
    }
    if !caps.supports_completion_resolve() {
        return;
    }
    let current = popup.selected_index;
    if *last_selected == Some((entity, current)) {
        return;
    }
    *last_selected = Some((entity, current));

    let filtered = popup.filtered_items();
    let Some(item) = filtered.get(current).cloned() else {
        return;
    };
    let UnifiedCompletionItem::Lsp(lsp_item) = item else {
        return;
    };
    if popup.resolved.contains_key(&lsp_item.label) {
        return;
    }
    if matches!(
        &popup.resolve_state,
        CompletionResolveState::InFlight { label, .. } if label == &lsp_item.label
    ) {
        return;
    }
    let id = LspRequestId::next();
    popup.resolve_state = CompletionResolveState::InFlight {
        label: lsp_item.label.clone(),
        request_id: id,
    };
    lsp_requests.write(LspRequest::routed(
        entity,
        document_of,
        LspOutbound::ResolveCompletionItem { item: lsp_item, id },
    ));
}

/// Dismiss the completion popup when the cursor moves out of a position
/// where completions make sense. Mirrors Zed's logic: keep the menu
/// only when (a) the cursor is at-or-after the menu's anchor and (b) the
/// character just before the cursor is a word character. Anything else
/// (clicked elsewhere, typed `;` / `(` / space, hit Backspace past the
/// anchor) hides the menu immediately.
pub fn dismiss_completion_on_cursor_move(
    mut query: DismissCompletionQuery,
    input_focus: Res<InputFocus>,
) {
    let Some(focused) = input_focus.get() else {
        return;
    };
    let Ok((cursor, buffer, mut completion_state, mut completion_lifecycle)) =
        query.get_mut(focused)
    else {
        return;
    };
    if !completion_state.visible || !cursor.is_changed() {
        return;
    }
    let start = completion_state.start_char_index;
    let pos = cursor.cursor_pos;
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let in_anchor_range = pos >= start && pos <= buffer.len_chars();
    let prev_is_word = pos > 0 && is_word(buffer.char(pos - 1));
    if !in_anchor_range || !prev_is_word {
        completion_state.dismiss();
        completion_lifecycle.dismiss();
    }
}

/// Listens to CompletionApplied. Applies the edit synchronously via
/// `EditHistoryState::replace_range` (rather than emitting
/// `ReplaceRangeRequested`) so that, when the inserted item carries
/// snippet syntax, we can immediately create anchors for the tabstops
/// from the post-edit rope and start a `TabstopSession`.
pub fn listen_apply_completion(
    mut events: MessageReader<CompletionApplied>,
    mut query: ApplyCompletionQuery,
    input_focus: Res<InputFocus>,
) {
    let Some(focused) = input_focus.get() else {
        return;
    };
    let Ok((
        mut sel,
        mut hist,
        mut cursor_state,
        mut buffer,
        mut completion_state,
        mut completion_lifecycle,
        mut session,
    )) = query.get_mut(focused)
    else {
        return;
    };
    for event in events.read() {
        let filtered = completion_state.filtered_items();
        if event.item_index >= filtered.len() {
            continue;
        }
        let item = &filtered[event.item_index];

        let cursor_pos = cursor_state.cursor_pos.min(buffer.len_chars());
        let line = buffer.char_to_line(cursor_pos);
        let line_start = buffer.line_to_char(line);
        let start_pos = completion_state
            .start_char_index
            .max(line_start)
            .min(cursor_pos);

        // Decide whether the item carries snippet syntax. LSP marks this
        // explicitly via `insert_text_format`; we only treat snippet items
        // (rust-analyzer marks function calls / for-loops / etc.) — word
        // completions go through verbatim.
        let parsed = match item {
            UnifiedCompletionItem::Lsp(lsp_item)
                if lsp_item.insert_text_format == Some(lsp_types::InsertTextFormat::SNIPPET) =>
            {
                Some(snippet::parse(
                    lsp_item.insert_text.as_deref().unwrap_or(&lsp_item.label),
                ))
            }
            _ => None,
        };
        let plain_text = match &parsed {
            Some(p) => p.text.clone(),
            None => item.insert_text().to_string(),
        };

        let outcome = hist.replace_range(
            &mut buffer,
            start_pos,
            cursor_pos,
            &plain_text,
            EditKind::Other,
            true,
        );

        // Build a tabstop session from the parsed snippet.
        if let Some(parsed) = parsed {
            if parsed.has_tabstops() {
                session.end();
                let mut stops_sorted = parsed.tabstops.clone();
                // LSP semantics: walk in ascending id, with `0` (final
                // stop) at the end.
                stops_sorted.sort_by_key(|t| if t.id == 0 { u32::MAX } else { t.id });
                let inserted_start = outcome.start;
                let mut session_stops = Vec::with_capacity(stops_sorted.len());
                for stop in stops_sorted {
                    let abs_start = inserted_start + stop.start;
                    let abs_end = inserted_start + stop.end;
                    let start_anchor =
                        hist.create_anchor(buffer.rope(), abs_start, AnchorBias::Left);
                    let end_anchor = hist.create_anchor(buffer.rope(), abs_end, AnchorBias::Right);
                    session_stops.push(SessionTabstop {
                        id: stop.id,
                        start: start_anchor,
                        end: end_anchor,
                    });
                }
                session.stops = session_stops;
                session.current = 0;
                // Move cursor to first tabstop and select its placeholder
                // range (if any).
                if let Some(first) = session.stops.first() {
                    focus_tabstop(&mut sel, &mut cursor_state, &hist, &buffer, first);
                }
            } else {
                cursor_state.cursor_pos = outcome.new_cursor_pos;
                sel.apply_primary_cursor(&cursor_state);
            }
        } else {
            cursor_state.cursor_pos = outcome.new_cursor_pos;
            sel.apply_primary_cursor(&cursor_state);
        }
        completion_state.dismiss();
        completion_lifecycle.dismiss();
    }
}
