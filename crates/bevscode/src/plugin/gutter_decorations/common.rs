//! Shared helpers for the gutter-decoration sync systems.
//!
//! Each per-line decoration system (icons, bars, chevrons) needs the
//! same pool/diff/hide cycle over a `Vec<Entity>` of child UI Nodes
//! plus the same "buffer line → top-px" math. Centralising both keeps
//! each sync system focused on the parts that actually differ — which
//! lines to draw and which Components to spawn — instead of repeating
//! the per-frame pooling bookkeeping in three places.

use std::collections::HashMap;

use bevy::prelude::*;

use crate::display_map::VisibleLines;

/// Resolved per-row vertical placement in the gutter container's
/// logical px space.
pub(crate) struct RowGeometry {
    pub top_px: f32,
    pub line_height_px: f32,
}

impl RowGeometry {
    /// Where `buffer_line`'s first row is, from the editor's
    /// [`VisibleLines`] at its current scroll `scroll_y`, in px from the
    /// editor's (and the gutter container's) top edge. `None` when the line
    /// isn't laid out (off screen or folded away).
    pub(crate) fn compute(
        buffer_line: usize,
        visible: &VisibleLines,
        scroll_y: f32,
    ) -> Option<Self> {
        let row = visible.first_row_of(buffer_line as u32, scroll_y)?;
        Some(Self {
            top_px: row.y.round(),
            line_height_px: row.height,
        })
    }
}

/// Group existing child entities by their owning editor so each
/// per-editor sync pass can index into its own slice. Returns a map
/// keyed by the editor Entity; the per-editor `Vec<Entity>` is the
/// pool the caller reuses (re-position + tint) or appends to (spawn).
///
/// `marker_editor` projects the marker Component back to its owning
/// editor (e.g. `|gi: &GutterIcon| gi.editor`).
pub(crate) fn group_pools_by_editor<'a, M, I, F>(
    items: I,
    marker_editor: F,
) -> HashMap<Entity, Vec<Entity>>
where
    I: Iterator<Item = (Entity, &'a M)>,
    M: 'a,
    F: Fn(&M) -> Entity,
{
    let mut by_editor: HashMap<Entity, Vec<Entity>> = HashMap::new();
    for (id, marker) in items {
        by_editor.entry(marker_editor(marker)).or_default().push(id);
    }
    by_editor
}

/// The buffer line painted at editor-local `local_y` (what
/// `mouse::hit_to_local_px` returns), or `None` outside every laid-out row.
/// Fold-, wrap- and row-height-aware: see [`crate::text_view::row_at_y`].
pub fn buffer_line_at_y(
    layout: &bevy_instanced_text::DisplayLayout,
    local_y: f32,
) -> Option<usize> {
    crate::text_view::row_at_y(layout, local_y).map(|row| row.buffer_row.as_usize())
}

/// Diff-write a position-and-size update onto a Node, only touching
/// fields that actually changed. Pooled gutter children are stable
/// across frames; most updates only move on scroll, so this keeps
/// change-detection traffic low.
pub(crate) fn diff_place(node: &mut Node, left: f32, top: f32, width: f32, height: f32) {
    let target_left = Val::Px(left);
    let target_top = Val::Px(top);
    let target_w = Val::Px(width);
    let target_h = Val::Px(height);
    if node.left != target_left {
        node.left = target_left;
    }
    if node.top != target_top {
        node.top = target_top;
    }
    if node.width != target_w {
        node.width = target_w;
    }
    if node.height != target_h {
        node.height = target_h;
    }
}
