//! Scroll settings: Monaco's `revealHorizontalRightPadding`.
//!
//! Wheel scrolling is `bevy_instanced_text`'s (Bevy's
//! `MouseScrollPixelsPerLine`), and scrollbars are Bevy's `Scrollbar`.

use bevy::prelude::*;

/// Per-editor scrolling behaviour.
#[derive(Component, Clone, Debug, Reflect)]
#[reflect(Component, Default, Debug)]
pub struct ScrollConfig {
    /// Room kept right of the caret when scrolling it into view, in pixels.
    pub reveal_horizontal_right_padding: f32,
}

impl Default for ScrollConfig {
    fn default() -> Self {
        Self {
            reveal_horizontal_right_padding: 30.0,
        }
    }
}
