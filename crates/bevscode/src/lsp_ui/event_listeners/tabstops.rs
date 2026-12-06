use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::text::TextEdit;
use bevy_instanced_text_editor::{
    CodeEdit, CodeEditQueue, EditHistoryState, RopeBuffer, SelectionCollection, SelectionState,
    TextEditQueue,
};

use crate::text_view::InstancedText;
use crate::types::{CodeEditor, CursorState};

use super::super::state::{SessionTabstop, TabstopSession};

type AdvanceTabstopQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut SelectionState,
        &'static mut EditHistoryState,
        &'static mut CursorState,
        &'static InstancedText<RopeBuffer>,
        &'static mut TabstopSession,
        &'static mut TextEditQueue,
        &'static mut CodeEditQueue,
    ),
    With<CodeEditor>,
>;

type EndTabstopQuery<'w, 's> = Query<
    'w,
    's,
    (
        Ref<'static, CursorState>,
        &'static InstancedText<RopeBuffer>,
        &'static mut EditHistoryState,
        &'static mut TabstopSession,
    ),
    With<CodeEditor>,
>;

pub(crate) fn focus_tabstop(
    sel: &mut SelectionState,
    cursor: &mut CursorState,
    hist: &EditHistoryState,
    buffer: &InstancedText<RopeBuffer>,
    stop: &SessionTabstop,
) {
    let rope = buffer.rope();
    let s = hist.resolve_anchor(rope, &stop.start);
    let e = hist.resolve_anchor(rope, &stop.end);
    cursor.position.0 = e;
    sel.selections = if s != e {
        SelectionCollection::with_selection(e, s)
    } else {
        SelectionCollection::with_cursor(e)
    };
}

/// Advance the tabstop session on `Tab`, and end it on `Escape`.
///
/// Runs before the editor applies its queue: with a session active, a queued
/// [`CodeEdit::Tab`] is taken off the queue and moves to the next stop
/// instead of indenting, and a queued `CollapseSelection` (Escape) ends the
/// session.
pub fn advance_tabstop_session(mut query: AdvanceTabstopQuery, input_focus: Res<InputFocus>) {
    let Some(focused) = input_focus.get() else {
        return;
    };
    let Ok((mut sel, hist, mut cursor, buffer, mut session, text_queue, mut code_queue)) =
        query.get_mut(focused)
    else {
        return;
    };
    if !session.is_active() {
        return;
    }

    if text_queue
        .pending()
        .iter()
        .any(|e| matches!(e, TextEdit::CollapseSelection))
    {
        session.end();
        return;
    }

    let tab_pressed = code_queue.pending().contains(&CodeEdit::Tab);
    if !tab_pressed {
        return;
    }
    code_queue.retain(|e| *e != CodeEdit::Tab);

    let next = session.current + 1;
    if next >= session.stops.len() {
        // Last stop was just visited; end the session and let cursor
        // remain wherever the user moved it. Final stop ($0) typically
        // sits where they want the caret to land.
        session.end();
        return;
    }
    session.current = next;
    let stop = session.stops[next].clone();
    focus_tabstop(&mut sel, &mut cursor, &hist, buffer, &stop);
}

/// End an active tabstop session when the cursor moves outside the
/// covered range (e.g. user clicked elsewhere) or when a non-snippet
/// edit happens. Cheap when no session is active.
pub fn end_tabstop_session_on_cursor_leave(
    mut query: EndTabstopQuery,
    input_focus: Res<InputFocus>,
) {
    let Some(focused) = input_focus.get() else {
        return;
    };
    let Ok((cursor, buffer, hist, mut session)) = query.get_mut(focused) else {
        return;
    };
    if !session.is_active() || !cursor.is_changed() {
        return;
    }
    // Compute the covered range as [min(start), max(end)] across all
    // remaining stops. If the cursor leaves it, end.
    let mut min_start = usize::MAX;
    let mut max_end = 0;
    for stop in session.stops.iter().skip(session.current) {
        let s = hist.resolve_anchor(buffer.rope(), &stop.start);
        let e = hist.resolve_anchor(buffer.rope(), &stop.end);
        min_start = min_start.min(s);
        max_end = max_end.max(e);
    }
    let pos = cursor.position.0;
    if pos < min_start || pos > max_end {
        session.end();
    }
}
