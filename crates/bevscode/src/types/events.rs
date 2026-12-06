//! Events the editor triggers on itself for the app.

use bevy::prelude::*;

/// A fold region's `is_folded` flipped, or a `FoldAll` / `UnfoldAll` was
/// applied (one event per region). Triggered on the editor, so hosts can
/// update gutter affordances, minimap markers or layout caches without
/// polling `Changed<FoldState>` (which fires on any field write, including
/// re-parses that leave the folds alone).
#[derive(EntityEvent, Clone, Debug, Reflect)]
#[reflect(Clone, Debug)]
pub struct FoldStateChanged {
    /// The editor.
    pub entity: Entity,
    /// The region's start line.
    pub start_line: usize,
    /// The region's new state.
    pub is_folded: bool,
}
