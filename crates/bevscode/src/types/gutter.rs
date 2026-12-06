//! Gutter hover, cursor and selection-highlight marker components.

use bevy::prelude::*;

/// Buffer line under the pointer while it is over one of the editor's
/// gutter parts, used by fold chevrons under
/// `Folding::show_controls::Mouseover`. `None` otherwise.
#[derive(Component, Default, Clone, Copy, Reflect)]
#[reflect(Component, Default)]
pub struct HoveredGutterLine(pub Option<usize>);

#[derive(Component, Reflect)]
#[reflect(Component)]
pub struct EditorCursor {
    /// 0 = primary cursor; higher indices are multi-cursor additions.
    pub cursor_index: usize,
}

#[derive(Component, Reflect)]
#[reflect(Component)]
pub struct SelectionHighlight {
    pub line_index: usize,
    /// Index of the cursor this selection belongs to (0 = primary cursor).
    pub cursor_index: usize,
}
