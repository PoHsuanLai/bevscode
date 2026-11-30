//! Systems that sync per-editor LSP state Components into render-data Components.
//!
//! Each system queries the editor entity for one popup-state Component
//! (e.g. [`LspCompletionPopup`](super::completion::LspCompletionPopup)) and
//! produces / updates an entity with the matching `*PopupData` Component
//! (e.g. [`CompletionPopupData`](super::components::CompletionPopupData)).
//!
//! All popup data is **semantic** — it carries `(line, character)`
//! anchors and content/sizing, not pre-baked screen positions. Hosts
//! query the `*Data` Components and render however they want, composing
//! the world position from `(line, character)` + the editor's
//! `RowMetrics` at render time. That way a scroll, viewport resize, or
//! font change doesn't need to invalidate the popup data — the renderer
//! reads live engine state.

pub mod code_actions;
pub mod completion;
pub mod document_highlights;
pub mod hover;
pub mod inlay_hints;
pub mod rename;
pub mod signature_help;

pub use code_actions::sync_code_actions_popup;
pub use completion::sync_completion_popup;
pub use document_highlights::sync_document_highlights;
pub use hover::sync_hover_popup;
pub use inlay_hints::sync_inlay_hints;
pub use rename::sync_rename_input;
pub use signature_help::sync_signature_help_popup;

use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;

use crate::text_view::InstancedText;

use super::components::LspUiElement;

/// Resolve a char index into `(line, character)`.
pub(super) fn buffer_position(buffer: &InstancedText<RopeBuffer>, char_index: usize) -> (u32, u32) {
    let char_index = char_index.min(buffer.len_chars());
    let line = buffer.char_to_line(char_index);
    let line_start = buffer.line_to_char(line);
    let col = char_index - line_start;
    (line as u32, col as u32)
}

/// Despawn every entity in `entities`, silencing warnings if already despawned.
pub(super) fn despawn_all(commands: &mut Commands, entities: impl IntoIterator<Item = Entity>) {
    for entity in entities {
        commands
            .entity(entity)
            .queue_silenced(bevy::ecs::system::entity_command::despawn());
    }
}

/// Update the first existing UI entity in place or spawn a new singleton,
/// despawning any extra duplicates.
pub(super) fn upsert_popup<T: Component>(
    commands: &mut Commands,
    existing: &Query<Entity, With<T>>,
    data: T,
    name: &'static str,
) {
    if let Some(entity) = existing.iter().next() {
        commands.entity(entity).insert(data);
    } else {
        commands.spawn((data, LspUiElement, Name::new(name)));
    }
    despawn_all(commands, existing.iter().skip(1));
}
