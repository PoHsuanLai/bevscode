//! Go-to-line toggle.

use crate::input::commands::ToggleGotoLine;
use crate::types::*;
use bevy::prelude::*;

pub fn on_toggle_goto_line(
    trigger: On<ToggleGotoLine>,
    mut q: Query<&mut GotoLineState, With<CodeEditor>>,
    modal: super::ModalGuard,
) {
    if modal.blocks(trigger.event().entity) {
        return;
    }
    let Ok(mut goto_line_state) = q.get_mut(trigger.event().entity) else {
        return;
    };
    goto_line_state.active = !goto_line_state.active;
    if goto_line_state.active {
        goto_line_state.input.clear();
    }
}
