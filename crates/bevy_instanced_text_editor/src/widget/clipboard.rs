//! Clipboard handler systems: Copy, Cut, Paste, through Bevy's [`Clipboard`].
//!
//! Reads can be asynchronous (wasm), so a paste whose text is not ready yet is
//! parked in [`PendingPaste`] and applied by [`apply_pending_paste`] once it
//! arrives.

use crate::history::EditKind;
use crate::text::RopeBuffer;
use crate::text_edit::*;
use crate::text_state::{EditHistoryState, TextEditor};
use bevy::clipboard::ClipboardRead;
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy_instanced_text::InstancedText;
use bevy_instanced_text::{Clipboard, CursorState, SelectionState};

pub fn handle_copy(
    mut events: MessageReader<CopyRequested>,
    input_focus: Res<InputFocus>,
    mut clipboard: ResMut<Clipboard>,
    q: Query<(&SelectionState, &InstancedText<RopeBuffer>), With<TextEditor>>,
) {
    if events.read().next().is_none() {
        return;
    }
    let Some(entity) = input_focus.get() else {
        return;
    };
    let Ok((sel, buffer)) = q.get(entity) else {
        return;
    };
    if let Some((start, end)) = sel.primary_range() {
        let start = start.0.min(buffer.len_chars());
        let end = end.0.min(buffer.len_chars());
        let text = buffer.slice(start..end).to_string();
        if let Err(err) = clipboard.set_text(text) {
            warn!("copy failed: {err}");
        }
    }
}

pub fn handle_cut(
    mut events: MessageReader<CutRequested>,
    input_focus: Res<InputFocus>,
    mut clipboard: ResMut<Clipboard>,
    mut q: Query<
        (
            &mut SelectionState,
            &mut EditHistoryState,
            &mut CursorState,
            &mut InstancedText<RopeBuffer>,
        ),
        With<TextEditor>,
    >,
) {
    if events.read().next().is_none() {
        return;
    }
    let Some(entity) = input_focus.get() else {
        return;
    };
    let Ok((mut sel, mut hist, mut cursor, mut buffer)) = q.get_mut(entity) else {
        return;
    };
    let Some((start, end)) = sel.primary_range() else {
        return;
    };
    let (start, end) = (start.0, end.0);
    let selected_text = buffer
        .slice(start.min(buffer.len_chars())..end.min(buffer.len_chars()))
        .to_string();

    if let Err(err) = clipboard.set_text(selected_text) {
        warn!("cut failed, keeping the selection: {err}");
        return;
    }

    let outcome = hist.replace_range(&mut buffer, start, end, "", EditKind::Other, true);
    cursor.position.0 = outcome.new_cursor_pos;
    sel.apply_primary_cursor(&cursor);
}

/// A paste waiting for an asynchronous clipboard read.
#[derive(Component)]
pub struct PendingPaste(ClipboardRead);

pub fn handle_paste(
    mut commands: Commands,
    mut events: MessageReader<PasteRequested>,
    input_focus: Res<InputFocus>,
    mut clipboard: ResMut<Clipboard>,
    mut q: PasteQuery,
) {
    if events.read().next().is_none() {
        return;
    }
    let Some(entity) = input_focus.get() else {
        return;
    };
    let Ok((sel, hist, cursor, buffer)) = q.get_mut(entity) else {
        return;
    };
    let mut read = clipboard.fetch_text();
    match read.poll_result() {
        Some(result) => paste_result(result, sel, hist, cursor, buffer),
        None => {
            commands.entity(entity).insert(PendingPaste(read));
        }
    }
}

/// Applies a [`PendingPaste`] once its clipboard read completes.
pub fn apply_pending_paste(
    mut commands: Commands,
    mut pending: Query<(Entity, &mut PendingPaste)>,
    mut q: PasteQuery,
) {
    for (entity, mut paste) in &mut pending {
        let Some(result) = paste.0.poll_result() else {
            if matches!(paste.0, ClipboardRead::Taken) {
                commands.entity(entity).remove::<PendingPaste>();
            }
            continue;
        };
        commands.entity(entity).remove::<PendingPaste>();
        if let Ok((sel, hist, cursor, buffer)) = q.get_mut(entity) {
            paste_result(result, sel, hist, cursor, buffer);
        }
    }
}

type PasteQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut SelectionState,
        &'static mut EditHistoryState,
        &'static mut CursorState,
        &'static mut InstancedText<RopeBuffer>,
    ),
    With<TextEditor>,
>;

fn paste_result(
    result: Result<String, bevy::clipboard::ClipboardError>,
    mut sel: Mut<SelectionState>,
    mut hist: Mut<EditHistoryState>,
    mut cursor: Mut<CursorState>,
    mut buffer: Mut<InstancedText<RopeBuffer>>,
) {
    let text = match result {
        Ok(text) => text,
        Err(err) => {
            warn!("paste failed: {err}");
            return;
        }
    };
    let (start, end) = sel
        .primary_range()
        .map(|(s, e)| (s.0, e.0))
        .unwrap_or((cursor.position.0, cursor.position.0));
    let outcome = hist.replace_range(&mut buffer, start, end, &text, EditKind::Paste, true);
    cursor.position.0 = outcome.new_cursor_pos;
    sel.apply_primary_cursor(&cursor);
}
