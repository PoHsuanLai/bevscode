//! "Go to line" state, and the field the app draws for it. Escape closes
//! it (`input::queue_filter`, or the field's own observer).

use bevy_instanced_text_editor::RopeBuffer;

use crate::text_view::InstancedText;
use crate::types::{CursorState, SelectionState};
use bevy::prelude::*;

/// Per-editor "go to line" dialog state.
#[derive(Clone, Debug, Default, Component, Reflect)]
#[reflect(Component, Default, Debug)]
pub struct GotoLineState {
    pub active: bool,
    /// The line to go to, as typed. The field ([`GotoLineField`]) owns
    /// the text while it's edited; this is set from it when Enter submits
    /// it, just before [`GotoLineState::goto`].
    pub input: String,
}

impl GotoLineState {
    /// Returns the parsed line number (1-indexed), or `None` on invalid input.
    pub fn parse_line_number(&self) -> Option<usize> {
        self.input.trim().parse::<usize>().ok()
    }

    pub fn goto(
        &self,
        sel: &mut SelectionState,
        cursor: &mut CursorState,
        buffer: &InstancedText<RopeBuffer>,
    ) -> bool {
        if let Some(line_num) = self.parse_line_number() {
            let total_lines = buffer.len_lines();
            // 1-indexed input → 0-indexed, clamped
            let target_line = line_num
                .saturating_sub(1)
                .min(total_lines.saturating_sub(1));
            let char_pos = buffer.line_to_char(target_line);
            cursor.position.0 = char_pos;
            sel.apply_primary_cursor(cursor);

            return true;
        }
        false
    }

    pub fn clear(&mut self) {
        self.active = false;
        self.input.clear();
    }
}

/// The text field of an editor's go-to-line prompt. The app draws it: an
/// `EditableText` (Bevy's `TextInput`) spawned while
/// [`GotoLineState::active`], with this naming its editor. The field takes
/// focus when added and accepts only digits; Enter goes to the typed line,
/// and Enter, Escape or losing focus close the prompt, giving focus back
/// to the editor (`input::handlers::goto_line`).
#[derive(Component, Clone, Copy, Debug, Reflect)]
#[reflect(Component, Debug)]
pub struct GotoLineField {
    pub editor: Entity,
}

impl crate::input::EditorField for GotoLineField {
    fn editor(&self) -> Entity {
        self.editor
    }
}
