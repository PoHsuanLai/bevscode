//! Glyph-margin click handling. Pointer presses inside the glyph
//! margin trigger [`GlyphMarginClicked`] with the resolved buffer line
//! so hosts can wire breakpoints / step markers / etc.

use bevy::picking::events::PointerPress;
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy::ui::ComputedNode;
use bevy_instanced_text::DisplayLayout;

use crate::settings::GutterConfig;
use crate::types::CodeEditor;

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

pub fn on_glyph_margin_press(
    trigger: On<PointerPress>,
    editors: Query<(&ComputedNode, &GutterConfig, &DisplayLayout), With<CodeEditor>>,
    mut commands: Commands,
) {
    let entity = trigger.event().entity;
    let Ok((computed, gutter, layout)) = editors.get(entity) else {
        return;
    };
    if gutter.glyph.is_empty() {
        return;
    }
    let Some(local_pos) = crate::input::mouse::hit_to_local_px(&trigger.event().hit, computed)
    else {
        return;
    };
    if local_pos.x < gutter.glyph.left || local_pos.x >= gutter.glyph.right() {
        return;
    }
    let Some(buffer_line) = super::common::buffer_line_at_y(layout, local_pos.y) else {
        return;
    };
    commands.trigger(GlyphMarginClicked {
        entity,
        line: buffer_line,
        button: trigger.event().button,
    });
}
