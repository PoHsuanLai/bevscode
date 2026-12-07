//! Inbound message handlers: clipboard ops + direct host commands.

use bevy::input_focus::InputFocus;
use bevy::prelude::*;

use bevy::clipboard::ClipboardRead;
use bevy::ui::ScrollPosition;
use bevy_instanced_text::InstancedText;
use bevy_instanced_text::{Clipboard, SelectionState};

use crate::messages::{
    TerminalClear, TerminalCopySelection, TerminalFocus, TerminalKeyInput, TerminalPaste,
    TerminalResize, TerminalRunCommand, TerminalScrollFollowChanged, TerminalScrollTo,
    TerminalScrollToBottom, TerminalScrollToTop, TerminalWriteBytes,
};
use crate::text::{TerminalGridSnapshot, TerminalScreen, TerminalScrollFollow, TerminalSession};

pub fn handle_copy_selection(
    mut events: MessageReader<TerminalCopySelection>,
    mut clipboard: ResMut<Clipboard>,
    q: Query<(&SelectionState, &InstancedText<String>)>,
) {
    for ev in events.read() {
        let Ok((sel, buffer)) = q.get(ev.entity) else {
            continue;
        };
        let primary = sel.selections.primary();
        if !primary.has_selection() {
            continue;
        }
        let (start, end) = (primary.start(), primary.end());
        let text: &str = buffer;
        let chars: Vec<char> = text.chars().collect();
        let s = start.0.min(chars.len());
        let e = end.0.min(chars.len());
        if s < e {
            let selected: String = chars[s..e].iter().collect();
            if let Err(err) = clipboard.set_text(selected) {
                warn!("terminal copy failed: {err}");
            }
        }
    }
}

/// A paste shortcut waiting for an asynchronous clipboard read (wasm).
#[derive(Component)]
pub struct PendingTerminalPaste(pub ClipboardRead);

/// Turns a completed [`PendingTerminalPaste`] into a [`TerminalPaste`].
pub fn resolve_pending_paste(
    mut commands: Commands,
    mut pending: Query<(Entity, &mut PendingTerminalPaste)>,
    mut paste_w: MessageWriter<TerminalPaste>,
) {
    for (entity, mut read) in &mut pending {
        let Some(result) = read.0.poll_result() else {
            if matches!(read.0, ClipboardRead::Taken) {
                commands.entity(entity).remove::<PendingTerminalPaste>();
            }
            continue;
        };
        commands.entity(entity).remove::<PendingTerminalPaste>();
        match result {
            Ok(text) => {
                paste_w.write(TerminalPaste { entity, text });
            }
            Err(err) => warn!("terminal paste failed: {err}"),
        }
    }
}

pub fn handle_paste(mut events: MessageReader<TerminalPaste>, q: Query<&TerminalScreen>) {
    for ev in events.read() {
        let Ok(screen) = q.get(ev.entity) else {
            continue;
        };
        let _ = screen.vt.lock().send_paste(&ev.text);
    }
}

pub fn handle_write_bytes(
    mut events: MessageReader<TerminalWriteBytes>,
    q: Query<&TerminalSession>,
) {
    for ev in events.read() {
        let Ok(session) = q.get(ev.entity) else {
            continue;
        };
        let _ = session.input.write_bytes(&ev.bytes);
    }
}

pub fn handle_run_command(
    mut events: MessageReader<TerminalRunCommand>,
    q: Query<&TerminalSession>,
) {
    for ev in events.read() {
        let Ok(session) = q.get(ev.entity) else {
            continue;
        };
        let mut bytes = Vec::with_capacity(ev.command.len() + 1);
        bytes.extend_from_slice(ev.command.as_bytes());
        bytes.push(b'\r');
        let _ = session.input.write_bytes(&bytes);
    }
}

pub fn handle_resize(mut events: MessageReader<TerminalResize>, mut q: Query<&mut TerminalScreen>) {
    for ev in events.read() {
        let Ok(mut screen) = q.get_mut(ev.entity) else {
            continue;
        };
        if ev.cols == 0 || ev.rows == 0 {
            continue;
        }
        let cell_w = screen.size.pixel_width / screen.size.cols.max(1);
        let cell_h = screen.size.pixel_height / screen.size.rows.max(1);
        let new_size = crate::backend::TerminalSize {
            cols: ev.cols as usize,
            rows: ev.rows as usize,
            pixel_width: ev.cols as usize * cell_w,
            pixel_height: ev.rows as usize * cell_h,
            dpi: screen.size.dpi,
        };
        crate::viewport::resize_screen(&mut screen, new_size);
    }
}

pub(crate) fn handle_scroll_to(
    mut events: MessageReader<TerminalScrollTo>,
    mut q: Query<(
        &mut ScrollPosition,
        &mut TerminalScrollFollow,
        &mut crate::text::ScrollFollowState,
        crate::metrics::CellMetrics,
    )>,
    rem_size: Option<Res<bevy::text::RemSize>>,
) {
    let rem = crate::metrics::rem(&rem_size);
    for ev in events.read() {
        let Ok((mut scroll, mut follow, mut follow_state, cell)) = q.get_mut(ev.entity) else {
            continue;
        };
        let (_, line_height) = cell.resolve(rem);
        let target = ev.line.max(0) as f32 * line_height;
        scroll.y = target;
        follow.stick_to_bottom = false;
        follow_state.last_applied_target = target;
    }
}

pub fn handle_scroll_to_bottom(
    mut events: MessageReader<TerminalScrollToBottom>,
    mut q: Query<&mut TerminalScrollFollow>,
) {
    for ev in events.read() {
        let Ok(mut follow) = q.get_mut(ev.entity) else {
            continue;
        };
        follow.stick_to_bottom = true;
    }
}

pub(crate) fn handle_scroll_to_top(
    mut events: MessageReader<TerminalScrollToTop>,
    mut q: Query<(
        &mut ScrollPosition,
        &mut TerminalScrollFollow,
        &mut crate::text::ScrollFollowState,
    )>,
) {
    for ev in events.read() {
        let Ok((mut scroll, mut follow, mut follow_state)) = q.get_mut(ev.entity) else {
            continue;
        };
        scroll.y = 0.0;
        follow.stick_to_bottom = false;
        follow_state.last_applied_target = 0.0;
    }
}

pub fn handle_clear(
    mut events: MessageReader<TerminalClear>,
    mut q: Query<(&mut TerminalScreen, &mut TerminalGridSnapshot)>,
) {
    const CLEAR_SEQUENCE: &[u8] = b"\x1b[3J\x1b[2J\x1b[H";
    for ev in events.read() {
        let Ok((screen, mut snapshot)) = q.get_mut(ev.entity) else {
            continue;
        };
        screen.vt.lock().advance_bytes(CLEAR_SEQUENCE);
        snapshot.version = snapshot.version.wrapping_add(1);
    }
}

pub fn handle_key_input(mut events: MessageReader<TerminalKeyInput>, q: Query<&TerminalScreen>) {
    for ev in events.read() {
        let Ok(screen) = q.get(ev.entity) else {
            continue;
        };
        let _ = screen.vt.lock().key_down(ev.key, ev.mods);
    }
}

pub fn handle_focus(
    mut events: MessageReader<TerminalFocus>,
    screens: Query<(), With<TerminalScreen>>,
    mut input_focus: ResMut<InputFocus>,
) {
    for ev in events.read() {
        if screens.get(ev.entity).is_ok() {
            input_focus.set(ev.entity, bevy::input_focus::FocusCause::Pressed);
        }
    }
}

pub(crate) fn emit_scroll_follow_changed(
    mut q: Query<
        (
            Entity,
            &TerminalScrollFollow,
            &mut crate::text::ScrollFollowState,
        ),
        Changed<TerminalScrollFollow>,
    >,
    mut writer: MessageWriter<TerminalScrollFollowChanged>,
) {
    for (entity, follow, mut state) in &mut q {
        if state.reported != Some(follow.stick_to_bottom) {
            state.reported = Some(follow.stick_to_bottom);
            writer.write(TerminalScrollFollowChanged {
                entity,
                stick_to_bottom: follow.stick_to_bottom,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    /// The old `Local` cache forgot every terminal that hadn't changed that
    /// frame (it was pruned against a `Changed` query), so touching
    /// `TerminalScrollFollow` again with the same value reported it again.
    fn reported(app: &mut App) -> usize {
        app.world_mut()
            .run_system_once(emit_scroll_follow_changed)
            .unwrap();
        app.world_mut()
            .resource_mut::<Messages<TerminalScrollFollowChanged>>()
            .drain()
            .count()
    }

    #[test]
    fn an_unchanged_follow_state_is_reported_once() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<TerminalScrollFollowChanged>();
        let entity = app.world_mut().spawn(TerminalScrollFollow::default()).id();
        assert_eq!(reported(&mut app), 1, "the first state is reported");
        assert_eq!(reported(&mut app), 0, "an idle frame");
        app.world_mut()
            .get_mut::<TerminalScrollFollow>(entity)
            .unwrap()
            .set_changed();
        assert_eq!(reported(&mut app), 0, "touched with the same value");
    }
}
