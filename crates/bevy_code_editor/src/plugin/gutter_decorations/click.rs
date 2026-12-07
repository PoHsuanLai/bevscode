//! [`GlyphMarginClicked`]: a press on a
//! [`GlyphMargin`](crate::gutter::GlyphMargin) part, on its editor, with the
//! buffer line under it, so hosts can wire breakpoints, step markers and
//! the like.

use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;

/// Triggered on the editor when the user presses inside its glyph-margin
/// column.
#[derive(EntityEvent, Clone, Debug, Reflect)]
#[reflect(Clone, Debug)]
pub struct GlyphMarginClicked {
    /// The editor.
    pub entity: Entity,
    /// Buffer line under the pointer.
    pub line: usize,
    /// The pressed button.
    pub button: PointerButton,
}
