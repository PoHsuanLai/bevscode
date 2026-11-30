//! Request-origin tracking for shared `LspClient` entities.

use bevy_ecs::prelude::*;
use std::collections::HashMap;

/// Tracks which entity originated each outgoing LSP request.
///
/// Automatically required by [`crate::LspClient`]. When multiple entities
/// share one `LspClient` (linked via [`crate::LspServiceRef`]),
/// [`crate::LspPlugin`]:
///
/// - Records `(request_id → origin)` when dispatching requests that carry an
///   [`LspRequest::origin`](crate::LspRequest::origin).
/// - Resolves the origin in [`crate::LspSystems::DrainResponses`] so
///   ID-bearing response `EntityEvent`s target the originating entity instead
///   of the `LspClient` entity.
#[derive(Component, Default, Debug)]
pub struct LspRequestOrigins {
    pending: HashMap<u64, Entity>,
}

impl LspRequestOrigins {
    pub fn track(&mut self, request_id: u64, origin: Entity) {
        self.pending.insert(request_id, origin);
    }

    pub fn resolve(&mut self, request_id: u64) -> Option<Entity> {
        self.pending.remove(&request_id)
    }

    pub fn remove(&mut self, request_id: u64) -> Option<Entity> {
        self.pending.remove(&request_id)
    }
}
