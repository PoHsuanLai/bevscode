//! Observers for the editor commands in [`super::commands`] (multi-cursor,
//! folding, goto-line, LSP requests).

pub mod folding;
pub mod goto_line;
#[cfg(feature = "lsp")]
pub mod lsp;
pub mod multi_cursor;

#[cfg(feature = "lsp")]
pub mod lsp_followup;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

/// Whether a modal part of the editor (the LSP rename field) owns the
/// keyboard, so commands that open UI or move carets wait.
#[derive(SystemParam)]
pub struct ModalGuard<'w, 's> {
    #[cfg(feature = "lsp")]
    rename: Query<'w, 's, &'static crate::lsp_ui::state::LspRenamePopup>,
    #[cfg(not(feature = "lsp"))]
    _marker: std::marker::PhantomData<(&'w (), &'s ())>,
}

impl ModalGuard<'_, '_> {
    pub fn blocks(&self, _editor: Entity) -> bool {
        #[cfg(feature = "lsp")]
        return self
            .rename
            .get(_editor)
            .is_ok_and(|rename| rename.is_visible());
        #[cfg(not(feature = "lsp"))]
        false
    }
}
