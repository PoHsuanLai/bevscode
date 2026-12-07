//! Systems that sync per-editor LSP state into inline-decoration entities
//! (inlay hints, document highlights).

pub mod document_highlights;
pub mod inlay_hints;

pub use document_highlights::sync_document_highlights;
pub use inlay_hints::sync_inlay_hints;

use bevy::prelude::*;

/// Despawn every entity in `entities`, silencing warnings if already despawned.
pub(super) fn despawn_all(commands: &mut Commands, entities: impl IntoIterator<Item = Entity>) {
    for entity in entities {
        commands
            .entity(entity)
            .queue_silenced(bevy::ecs::system::entity_command::despawn());
    }
}
