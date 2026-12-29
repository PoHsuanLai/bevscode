//! Observers for the inbound terminal events: clipboard ops and direct host
//! commands. Each acts on the terminal the event targets.

use bevy::input_focus::InputFocus;
use bevy::prelude::*;

use bevy::clipboard::ClipboardRead;
use bevy::ui::ScrollPosition;
use bevy_instanced_text::InstancedText;
use bevy_instanced_text::{Clipboard, SelectionState};

use crate::messages::{
    TerminalClear, TerminalCopySelection, TerminalFocus, TerminalKeyInput, TerminalPaste,
    TerminalPasteClipboard, TerminalResize, TerminalRunCommand, TerminalScrollFollowChanged,
    TerminalScrollTo, TerminalScrollToBottom, TerminalScrollToTop, TerminalWriteBytes,
};
use crate::text::{
    TerminalGridSnapshot, TerminalInput, TerminalScreen, TerminalScrollFollow, TerminalSession,
};

pub fn on_copy_selection(
    ev: On<TerminalCopySelection>,
    mut clipboard: ResMut<Clipboard>,
    q: Query<(&SelectionState, &InstancedText<String>)>,
) {
    let Ok((sel, buffer)) = q.get(ev.entity) else {
        return;
    };
    let primary = sel.selections.primary();
    if !primary.has_selection() {
        return;
    }
    let (start, end) = (primary.start(), primary.end());
    let text: &str = buffer;
    let chars: Vec<char> = text.chars().collect();
    let s = start.0.min(chars.len());
    let e = end.0.min(chars.len());
    if s < e {
        let selected: String = chars[s..e].iter().collect();
        let selected = without_padding(&selected);
        if let Err(err) = clipboard.set_text(selected) {
            warn!("terminal copy failed: {err}");
        }
    }
}

/// `selected` without the blanks that pad the grid's rows to its width: a
/// line copied to its end stops at its text. The last line, whose end may
/// not be selected, is as selected.
fn without_padding(selected: &str) -> String {
    let mut lines: Vec<&str> = selected.split('\n').collect();
    if let Some((_, ended)) = lines.split_last_mut() {
        for line in ended {
            *line = line.trim_end_matches(' ');
        }
    }
    lines.join("\n")
}

/// A paste shortcut waiting for an asynchronous clipboard read (wasm).
#[derive(Component)]
pub struct PendingTerminalPaste(pub ClipboardRead);

pub fn on_paste_clipboard(
    ev: On<TerminalPasteClipboard>,
    screens: Query<(), (With<TerminalScreen>, With<TerminalInput>)>,
    mut clipboard: ResMut<Clipboard>,
    mut commands: Commands,
) {
    let entity = ev.entity;
    if !screens.contains(entity) {
        return;
    }
    let mut read = clipboard.fetch_text();
    match read.poll_result() {
        Some(Ok(text)) => commands.trigger(TerminalPaste { entity, text }),
        Some(Err(err)) => warn!("terminal paste failed: {err}"),
        None => {
            commands.entity(entity).insert(PendingTerminalPaste(read));
        }
    }
}

/// Turns a completed [`PendingTerminalPaste`] into a [`TerminalPaste`].
pub fn resolve_pending_paste(
    mut commands: Commands,
    mut pending: Query<(Entity, &mut PendingTerminalPaste)>,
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
            Ok(text) => commands.trigger(TerminalPaste { entity, text }),
            Err(err) => warn!("terminal paste failed: {err}"),
        }
    }
}

pub fn on_paste(ev: On<TerminalPaste>, q: Query<&TerminalScreen>) {
    let Ok(screen) = q.get(ev.entity) else {
        return;
    };
    let _ = screen.vt.lock().send_paste(&ev.text);
}

pub fn on_write_bytes(ev: On<TerminalWriteBytes>, q: Query<&TerminalSession>) {
    let Ok(session) = q.get(ev.entity) else {
        return;
    };
    let _ = session.input.write_bytes(&ev.bytes);
}

pub fn on_run_command(ev: On<TerminalRunCommand>, q: Query<&TerminalSession>) {
    let Ok(session) = q.get(ev.entity) else {
        return;
    };
    let mut bytes = Vec::with_capacity(ev.command.len() + 1);
    bytes.extend_from_slice(ev.command.as_bytes());
    bytes.push(b'\r');
    let _ = session.input.write_bytes(&bytes);
}

pub fn on_resize(ev: On<TerminalResize>, mut q: Query<&mut TerminalScreen>) {
    let Ok(mut screen) = q.get_mut(ev.entity) else {
        return;
    };
    if ev.cols == 0 || ev.rows == 0 {
        return;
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

pub(crate) fn on_scroll_to(
    ev: On<TerminalScrollTo>,
    mut q: Query<(
        &mut ScrollPosition,
        &mut TerminalScrollFollow,
        &mut crate::text::ScrollFollowState,
        crate::metrics::CellMetrics,
    )>,
    rem_size: Option<Res<bevy::text::RemSize>>,
) {
    let rem = crate::metrics::rem(&rem_size);
    let Ok((mut scroll, mut follow, mut follow_state, cell)) = q.get_mut(ev.entity) else {
        return;
    };
    let (_, line_height) = cell.resolve(rem);
    let target = ev.line.max(0) as f32 * line_height;
    scroll.y = target;
    follow.stick_to_bottom = false;
    follow_state.last_applied_target = target;
}

pub fn on_scroll_to_bottom(
    ev: On<TerminalScrollToBottom>,
    mut q: Query<&mut TerminalScrollFollow>,
) {
    if let Ok(mut follow) = q.get_mut(ev.entity) {
        follow.stick_to_bottom = true;
    }
}

pub(crate) fn on_scroll_to_top(
    ev: On<TerminalScrollToTop>,
    mut q: Query<(
        &mut ScrollPosition,
        &mut TerminalScrollFollow,
        &mut crate::text::ScrollFollowState,
    )>,
) {
    let Ok((mut scroll, mut follow, mut follow_state)) = q.get_mut(ev.entity) else {
        return;
    };
    scroll.y = 0.0;
    follow.stick_to_bottom = false;
    follow_state.last_applied_target = 0.0;
}

pub fn on_clear(ev: On<TerminalClear>, mut q: Query<(&TerminalScreen, &mut TerminalGridSnapshot)>) {
    const CLEAR_SEQUENCE: &[u8] = b"\x1b[3J\x1b[2J\x1b[H";
    let Ok((screen, mut snapshot)) = q.get_mut(ev.entity) else {
        return;
    };
    screen.vt.lock().advance_bytes(CLEAR_SEQUENCE);
    snapshot.version = snapshot.version.wrapping_add(1);
}

pub fn on_key_input(ev: On<TerminalKeyInput>, q: Query<&TerminalScreen>) {
    let Ok(screen) = q.get(ev.entity) else {
        return;
    };
    let _ = screen.vt.lock().key_down(ev.key, ev.mods);
}

pub fn on_focus(
    ev: On<TerminalFocus>,
    screens: Query<(), With<TerminalScreen>>,
    mut input_focus: ResMut<InputFocus>,
) {
    if screens.get(ev.entity).is_ok() {
        input_focus.set(ev.entity, bevy::input_focus::FocusCause::Pressed);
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
    mut commands: Commands,
) {
    for (entity, follow, mut state) in &mut q {
        if state.reported != Some(follow.stick_to_bottom) {
            state.reported = Some(follow.stick_to_bottom);
            commands.trigger(TerminalScrollFollowChanged {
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
    use crate::test_support::Seen;

    #[test]
    fn copied_lines_have_no_padding() {
        assert_eq!(
            without_padding("$ ls   \n  src  \n\nab "),
            "$ ls\n  src\n\nab "
        );
        assert_eq!(without_padding("a b "), "a b ");
    }

    fn reported(app: &mut App) -> usize {
        app.world_mut()
            .run_system_once(emit_scroll_follow_changed)
            .unwrap();
        app.world_mut().flush();
        Seen::<TerminalScrollFollowChanged>::take(app).len()
    }

    /// The old `Local` cache forgot every terminal that hadn't changed that
    /// frame (it was pruned against a `Changed` query), so touching
    /// `TerminalScrollFollow` again with the same value reported it again.
    #[test]
    fn an_unchanged_follow_state_is_reported_once() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        Seen::<TerminalScrollFollowChanged>::watch(&mut app);
        let entity = app.world_mut().spawn(TerminalScrollFollow::default()).id();
        assert_eq!(reported(&mut app), 1, "the first state is reported");
        assert_eq!(reported(&mut app), 0, "an idle frame");
        app.world_mut()
            .get_mut::<TerminalScrollFollow>(entity)
            .unwrap()
            .set_changed();
        assert_eq!(reported(&mut app), 0, "touched with the same value");
    }

    /// An inbound event acts on the terminal it names, not on every
    /// terminal.
    #[test]
    fn scroll_to_bottom_acts_on_the_targeted_terminal_only() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_observer(on_scroll_to_bottom);
        let unstuck = TerminalScrollFollow {
            stick_to_bottom: false,
        };
        let a = app.world_mut().spawn(unstuck).id();
        let b = app.world_mut().spawn(unstuck).id();
        app.world_mut()
            .trigger(TerminalScrollToBottom { entity: a });
        assert!(
            app.world()
                .get::<TerminalScrollFollow>(a)
                .unwrap()
                .stick_to_bottom
        );
        assert!(
            !app.world()
                .get::<TerminalScrollFollow>(b)
                .unwrap()
                .stick_to_bottom
        );
    }
}
