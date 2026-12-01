//! Entity relationships and request-origin routing for shared `LspClient` entities.

use std::collections::{HashMap, HashSet};

use bevy_ecs::prelude::*;

/// Relationship pointing a document/editor entity at the entity carrying its
/// [`crate::LspClient`].
///
/// Bevy automatically maintains the inverse [`LspAttachedDocuments`]
/// component on the service entity. When absent, [`crate::LspPlugin`] falls
/// back to assuming the [`crate::LspClient`] lives on the same entity.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
#[relationship(relationship_target = LspAttachedDocuments)]
pub struct LspServiceRef(pub Entity);

/// Automatically maintained list of document/editor entities pointing to a
/// [`crate::LspClient`] service entity via [`LspServiceRef`].
#[derive(Component, Debug, Default)]
#[relationship_target(relationship = LspServiceRef)]
pub struct LspAttachedDocuments(Vec<Entity>);

impl LspAttachedDocuments {
    pub fn iter(&self) -> impl Iterator<Item = Entity> + '_ {
        self.0.iter().copied()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }
}

/// Tracks which entity originated each outgoing LSP request and suppresses
/// late responses for cancelled request IDs.
///
/// Automatically required by [`crate::LspClient`]. When multiple entities
/// share one `LspClient` (linked via [`LspServiceRef`]), [`crate::LspPlugin`]:
///
/// - Records `(request_id → origin)` when dispatching requests that carry an
///   [`LspRequest::origin`](crate::LspRequest::origin).
/// - Resolves the origin in [`LspSystems::DrainResponses`](crate::LspSystems::DrainResponses)
///   so ID-bearing response `EntityEvent`s target the originating entity.
const MAX_CANCEL_TOMBSTONES: usize = 1024;

#[derive(Component, Default, Debug)]
pub struct LspRequestOrigins {
    pending: HashMap<u64, Entity>,
    cancelled: HashSet<u64>,
}

impl LspRequestOrigins {
    pub fn track(&mut self, request_id: u64, origin: Entity) {
        self.cancelled.remove(&request_id);
        self.pending.insert(request_id, origin);
    }

    pub fn resolve(&mut self, request_id: u64) -> Option<Entity> {
        self.pending.remove(&request_id)
    }

    pub fn cancel(&mut self, request_id: u64) {
        self.pending.remove(&request_id);
        // Aborted requests never reply, so their tombstones are never consumed;
        // cap the set so cancel-per-keystroke can't grow it without bound.
        if self.cancelled.len() >= MAX_CANCEL_TOMBSTONES {
            self.cancelled.clear();
        }
        self.cancelled.insert(request_id);
    }

    /// Returns `true` (and consumes the tombstone) if `request_id` was cancelled
    /// while its reply was already in flight.
    pub fn take_cancelled(&mut self, request_id: u64) -> bool {
        self.cancelled.remove(&request_id)
    }

    pub fn clear(&mut self) {
        self.pending.clear();
        self.cancelled.clear();
    }
}
