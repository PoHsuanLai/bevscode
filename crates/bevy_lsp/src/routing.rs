//! Entity relationships and request-origin routing for shared [`crate::LspClient`] entities.

use std::collections::{HashMap, HashSet};

use bevy_ecs::prelude::*;

use crate::types::LspRequestId;

/// Relationship pointing a document/editor entity at the entity carrying its
/// [`crate::LspClient`].
///
/// Bevy automatically maintains the inverse [`LspAttachedDocuments`]
/// component on the client entity. When absent, [`crate::LspPlugin`] falls
/// back to assuming the [`crate::LspClient`] lives on the same entity.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
#[relationship(relationship_target = LspAttachedDocuments)]
pub struct LspDocumentOf(pub Entity);

/// Automatically maintained list of document/editor entities attached to a
/// [`crate::LspClient`] entity via [`LspDocumentOf`].
#[derive(Component, Debug, Default)]
#[relationship_target(relationship = LspDocumentOf)]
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
/// share one `LspClient` (linked via [`LspDocumentOf`]), [`crate::LspPlugin`]:
///
/// - Records `(request_id → origin)` when dispatching requests that carry an
///   [`LspRequest::origin`](crate::LspRequest::origin).
/// - Resolves the origin in [`LspSystems::DrainResponses`](crate::LspSystems::DrainResponses)
///   so ID-bearing response `EntityEvent`s target the originating entity.
#[derive(Component, Default, Debug)]
pub struct LspRequestOrigins {
    pending: HashMap<LspRequestId, Entity>,
    /// Cancelled IDs kept across two `DrainResponses` cycles to catch responses
    /// sent concurrently right before local future cancellation, without leaking.
    cancelled_current: HashSet<LspRequestId>,
    cancelled_previous: HashSet<LspRequestId>,
}

impl LspRequestOrigins {
    pub fn track(&mut self, request_id: LspRequestId, origin: Entity) {
        self.cancelled_current.remove(&request_id);
        self.cancelled_previous.remove(&request_id);
        self.pending.insert(request_id, origin);
    }

    pub fn resolve(&mut self, request_id: LspRequestId) -> Option<Entity> {
        self.pending.remove(&request_id)
    }

    pub fn cancel(&mut self, request_id: LspRequestId) {
        self.pending.remove(&request_id);
        self.cancelled_current.insert(request_id);
    }

    /// Returns `true` (and consumes the tombstone) if `request_id` was cancelled
    /// while its reply was already in flight.
    pub fn take_cancelled(&mut self, request_id: LspRequestId) -> bool {
        self.cancelled_current.remove(&request_id) || self.cancelled_previous.remove(&request_id)
    }

    /// Rotates cancelled tombstones after draining buffered transport responses.
    pub(crate) fn finish_drain_cycle(&mut self) {
        self.cancelled_previous = std::mem::take(&mut self.cancelled_current);
    }

    pub fn clear(&mut self) {
        self.pending.clear();
        self.cancelled_current.clear();
        self.cancelled_previous.clear();
    }
}
