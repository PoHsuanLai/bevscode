use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy_instanced_text_editor::{
    ClearSelectionRequested, EditHistoryState, InsertTabRequested, RopeBuffer, SelectionCollection,
    SelectionState,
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

pub(super) fn focus_tabstop(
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

/// Advance the tabstop session on `Tab` / `Shift+Tab`, and end it on
/// `Escape`. Runs **before** `bevy_instanced_text_editor::handlers::edit::handle_insert_tab`
/// so we drain `InsertTabRequested` events when a session is active —
/// the underlying handler then sees no events and inserts no tabs.
///
/// `Escape` is intercepted via `ClearSelectionRequested` since that's
/// the action the dispatcher emits for Esc.
pub fn advance_tabstop_session(
    mut tab_events: MessageReader<InsertTabRequested>,
    mut clear_events: MessageReader<ClearSelectionRequested>,
    mut query: AdvanceTabstopQuery,
    input_focus: Res<InputFocus>,
) {
    let focused = input_focus.get();
    let editor = focused.and_then(|e| query.get_mut(e).ok());
    let Some((mut sel, hist, mut cursor, buffer, mut session)) = editor else {
        let _ = tab_events.read().count();
        let _ = clear_events.read().count();
        return;
    };

    if !session.is_active() {
        // Session dormant — let the events flow through to the normal
        // handlers untouched.
        let _ = tab_events.read().count();
        let _ = clear_events.read().count();
        return;
    }

    // Esc ends the session.
    if clear_events.read().next().is_some() {
        session.end();
        // Drain remaining tab events so they don't trigger the underlying
        // tab handler this frame on a dead session.
        let _ = tab_events.read().count();
        return;
    }

    let tab_pressed = tab_events.read().next().is_some();
    if !tab_pressed {
        return;
    }

    // Drain any remaining Tab events — we consume the whole burst.
    let _ = tab_events.read().count();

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
