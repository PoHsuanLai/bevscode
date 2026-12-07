//! Observers for the editor commands in [`super::commands`] (multi-cursor,
//! folding, goto-line). The LSP commands' observers are in `bevy_code_editor_lsp`.

pub mod folding;
pub mod goto_line;
pub mod multi_cursor;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

/// Whether a modal part of the editor ([`ModalOpen`](crate::types::ModalOpen))
/// owns the keyboard, so commands that open UI or move carets wait.
#[derive(SystemParam)]
pub struct ModalGuard<'w, 's> {
    modal: Query<'w, 's, (), With<crate::types::ModalOpen>>,
}

impl ModalGuard<'_, '_> {
    pub fn blocks(&self, editor: Entity) -> bool {
        self.modal.contains(editor)
    }
}
