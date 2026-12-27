//! bevy_code_editor's say over the commands queued on the focused editor before the
//! editor applies them.
//!
//! The editor's keys (typing, motion, copy/paste, undo/redo, Tab, paging,
//! Escape) are queued straight onto its `TextEditQueue` / `CodeEditQueue` by
//! `bevy_instanced_text`'s and `bevy_instanced_text_editor`'s keyboard
//! observers. The go-to-line state and modal parts take back the keys they
//! own here; popups (`bevy_code_editor_lsp::lsp_ui::interceptors`) take
//! theirs in this set just before.

use bevy::input_focus::{FocusLost, InputFocus};
use bevy::prelude::*;
use bevy::text::TextEdit;
use bevy_instanced_text_editor::{CodeEditQueue, TextEditQueue};

use crate::types::{CodeEditor, GotoLineState, ModalOpen};

/// A queued `Copy` on an editor, so bevy_code_editor can put the syntax-highlighted
/// copy on the clipboard after the editor's plain one. A message rather than
/// an `EntityEvent` because the reader must run after the editor applies its
/// queue, not when the copy is queued.
#[derive(Message, Clone, Copy, Debug)]
pub(crate) struct CopyRequested {
    pub(crate) entity: Entity,
}

/// Editors that got an Escape press this frame. The editor queues
/// `CollapseSelection` for it, but other code may queue that edit too, so the
/// Escape side effects (closing popups and go-to-line, leaving tab focus
/// mode) key on the press, not the edit.
#[derive(Resource, Default)]
pub struct EscapePressed {
    pub(crate) pressed: Vec<Entity>,
    /// Editors whose Escape a popup already took (and whose
    /// `CollapseSelection` it dropped), so go-to-line keeps it open.
    pub(crate) taken: Vec<Entity>,
}

impl EscapePressed {
    /// Whether `editor` got an Escape press this frame.
    pub fn pressed(&self, editor: Entity) -> bool {
        self.pressed.contains(&editor)
    }

    /// Mark `editor`'s Escape as taken by a popup: nothing else closes on it.
    pub fn take(&mut self, editor: Entity) {
        self.taken.push(editor);
    }
}

/// Note Escape presses on editors for [`filter_focused_queue`].
pub fn note_escape(
    trigger: On<bevy::input_focus::FocusedInput<bevy::input::keyboard::KeyboardInput>>,
    editors: Query<(), With<CodeEditor>>,
    mut escapes: ResMut<EscapePressed>,
) {
    let event = trigger.event();
    // An Escape bubbling up from a field in the editor's popup (Bevy
    // retargets it to each ancestor) is the field's.
    if trigger.original_event_target() != trigger.event_target() {
        return;
    }
    if event.input.state.is_pressed()
        && event.input.logical_key == bevy::input::keyboard::Key::Escape
        && editors.contains(event.focused_entity)
    {
        escapes.pressed.push(event.focused_entity);
    }
}

/// Editors that lost focus since [`keep_unfocused_selections`] last ran.
#[derive(Resource, Default)]
pub(crate) struct LostFocus(Vec<Entity>);

/// Note editors losing focus for [`keep_unfocused_selections`].
pub(crate) fn note_focus_lost(
    lost: On<FocusLost>,
    editors: Query<(), With<CodeEditor>>,
    mut noted: ResMut<LostFocus>,
) {
    if editors.contains(lost.entity) {
        noted.0.push(lost.entity);
    }
}

/// An editor keeps its selection when focus leaves it, for its context menu
/// or a find field to act on. `bevy_instanced_text` queues a
/// `CollapseSelection` then, as text fields do: take that one off, and leave
/// any other (Escape's). Runs between the two: the focus events, and
/// `bevy_instanced_text` applying what is queued.
pub(crate) fn keep_unfocused_selections(
    mut lost: ResMut<LostFocus>,
    mut queues: Query<&mut TextEditQueue, With<CodeEditor>>,
) {
    if lost.0.is_empty() {
        return;
    }
    for editor in std::mem::take(&mut lost.0) {
        let Ok(mut queue) = queues.get_mut(editor) else {
            continue;
        };
        let mut edits = queue.pending().to_vec();
        let Some(collapse) = edits
            .iter()
            .rposition(|edit| matches!(edit, TextEdit::CollapseSelection))
        else {
            continue;
        };
        edits.remove(collapse);
        queue.clear();
        for edit in edits {
            queue.queue_edit(edit);
        }
    }
}

/// Runs in `PostUpdate`, before the editor applies its queue
/// ([`EditorSystems::Apply`](bevy_instanced_text_editor::EditorSystems)).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct QueueFilterSet;

/// The focused editor's queue filter, inside [`QueueFilterSet`]: a part
/// that claims keys first (a popup) runs before it, one that acts on what
/// it lets through runs after it. It holds only the filter itself; the
/// editor's editing-policy sync (read-only, modal parts) runs earlier in
/// [`QueueFilterSet`], so a part ordered before this set is not ordered
/// against that sync.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct FocusedQueueFilter;

/// Runs in `PostUpdate`, after the editor applied its queue: the text and
/// selections are this frame's.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct AfterEditSet;

type FilterQueues<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut TextEditQueue,
        &'static mut CodeEditQueue,
        &'static mut GotoLineState,
        &'static mut crate::settings::Misc,
        Has<ModalOpen>,
    ),
    With<CodeEditor>,
>;

/// Filter the focused editor's queued commands:
/// - a [`ModalOpen`] part (the rename field) owns the keyboard: drop
///   everything;
/// - an open go-to-line closes on Escape (unless a popup took it), which
///   then does nothing else;
/// - Escape leaves tab focus mode;
/// - Ctrl+Alt+Up/Down (Cmd+Alt on macOS) add cursors in the conventional
///   keymap, so the plain caret motion upstream also queues for them is
///   dropped;
/// - a queued `Copy` also requests the syntax-highlighted copy.
pub(crate) fn filter_focused_queue(
    input_focus: Res<InputFocus>,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    mut queues: FilterQueues,
    mut copy: MessageWriter<CopyRequested>,
    mut escapes: ResMut<EscapePressed>,
) {
    let EscapePressed { pressed, taken } = std::mem::take(&mut *escapes);
    let Some(focused) = input_focus.get() else {
        return;
    };
    let escaped = pressed.contains(&focused);
    let Ok((mut queue, mut code_queue, mut goto_line, mut misc, modal)) = queues.get_mut(focused)
    else {
        return;
    };
    if modal {
        queue.clear();
        code_queue.retain(|_| false);
        return;
    }
    if queue.is_empty() && !escaped {
        return;
    }

    // Escape goes to the first thing open: a popup (which took it already),
    // then go-to-line. Either way the editor's `CollapseSelection` is dropped.
    let mut drop_collapse = false;
    if escaped {
        if misc.tab_focus_mode {
            misc.tab_focus_mode = false;
        }
        if !taken.contains(&focused) && goto_line.active {
            goto_line.clear();
            drop_collapse = true;
        }
    }

    let held = |codes: [KeyCode; 2]| keys.as_ref().is_some_and(|k| k.any_pressed(codes));
    let command = held(if cfg!(target_os = "macos") {
        [KeyCode::SuperLeft, KeyCode::SuperRight]
    } else {
        [KeyCode::ControlLeft, KeyCode::ControlRight]
    });
    let alt = held([KeyCode::AltLeft, KeyCode::AltRight]);
    let queued = queue.pending().to_vec();
    let mut kept = Vec::with_capacity(queued.len());
    for edit in queued {
        if command && alt && matches!(edit, TextEdit::Up(_) | TextEdit::Down(_)) {
            continue;
        }
        if drop_collapse && matches!(edit, TextEdit::CollapseSelection) {
            drop_collapse = false;
            continue;
        }
        if matches!(edit, TextEdit::Copy) {
            copy.write(CopyRequested { entity: focused });
        }
        kept.push(edit);
    }
    queue.clear();
    for edit in kept {
        queue.queue_edit(edit);
    }
}
