//! Systems that sync per-editor LSP state Components into semantic render-data Components.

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
use bevy_lsp::CharOffset;

use crate::text_view::InstancedText;

use super::components::PopupData;

/// Resolve a buffer [`CharOffset`] into `(line, char_col)`.
pub(super) fn buffer_position(
    buffer: &InstancedText<RopeBuffer>,
    char_offset: CharOffset,
) -> (u32, u32) {
    let char_index = char_offset.get().min(buffer.len_chars());
    let line = buffer.char_to_line(char_index);
    let line_start = buffer.line_to_char(line);
    let col = char_index - line_start;
    (
        u32::try_from(line).unwrap_or(u32::MAX),
        u32::try_from(col).unwrap_or(u32::MAX),
    )
}

/// Despawn every entity in `entities`, silencing warnings if already despawned.
pub(super) fn despawn_all(commands: &mut Commands, entities: impl IntoIterator<Item = Entity>) {
    for entity in entities {
        commands
            .entity(entity)
            .queue_silenced(bevy::ecs::system::entity_command::despawn());
    }
}

/// Despawn all popup entities of type `T` not belonging to `keep_editor`
/// (or belonging to `editor` when `despawn_for_editor` is used).
pub(super) fn despawn_popups_except<T: PopupData>(
    commands: &mut Commands,
    existing: &Query<(Entity, &T)>,
    keep_editor: Option<Entity>,
) {
    for (entity, data) in existing.iter() {
        if keep_editor != Some(data.editor()) {
            commands
                .entity(entity)
                .queue_silenced(bevy::ecs::system::entity_command::despawn());
        }
    }
}

pub(super) fn despawn_popups_for_editor<T: PopupData>(
    commands: &mut Commands,
    existing: &Query<(Entity, &T)>,
    editor: Entity,
) {
    for (entity, data) in existing.iter() {
        if data.editor() == editor {
            commands
                .entity(entity)
                .queue_silenced(bevy::ecs::system::entity_command::despawn());
        }
    }
}

pub(super) fn has_popup_for_editor<T: PopupData>(
    existing: &Query<(Entity, &T)>,
    editor: Entity,
) -> bool {
    existing.iter().any(|(_, data)| data.editor() == editor)
}

/// Update the existing popup entity owned by `data.editor()` or spawn a new one,
/// despawning any duplicate entities for that editor.
pub(super) fn upsert_popup<T: PopupData>(
    commands: &mut Commands,
    existing: &Query<(Entity, &T)>,
    data: T,
    name: &'static str,
) {
    let editor = data.editor();
    let mut matching = existing
        .iter()
        .filter(|(_, d)| d.editor() == editor)
        .map(|(e, _)| e);

    if let Some(entity) = matching.next() {
        commands.entity(entity).insert(data);
        despawn_all(commands, matching);
    } else {
        commands.spawn((data, Name::new(name)));
    }
}
