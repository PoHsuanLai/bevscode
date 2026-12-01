use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy_instanced_text::MonoCellWidth;

use crate::types::CodeEditor;

use super::super::components::RenameInputData;
use super::super::state::LspRenamePopup;
use super::{despawn_all, upsert_popup};

/// Sync rename state to marker entity
pub fn sync_rename_input(
    mut commands: Commands,
    query: Query<
        (
            Entity,
            &LspRenamePopup,
            &TextFont,
            &bevy::text::LineHeight,
            &MonoCellWidth,
        ),
        With<CodeEditor>,
    >,
    existing: Query<Entity, With<RenameInputData>>,
    input_focus: Res<InputFocus>,
) {
    let Some(focused) = input_focus.get() else {
        return;
    };
    let Ok((editor, rename_state, font, lh, mono)) = query.get(focused) else {
        return;
    };
    let line_height = bevy_instanced_text::resolve_line_height(*lh, font.font_size);

    if !rename_state.visible {
        despawn_all(&mut commands, existing.iter());
        return;
    }

    let Some(range) = &rename_state.range else {
        despawn_all(&mut commands, existing.iter());
        return;
    };

    let line = range.start.line;
    let character = range.start.character;

    let padding_x = 4.0;
    let padding_y = 2.0;

    let display_text = if rename_state.new_name.is_empty() {
        &rename_state.original_text
    } else {
        &rename_state.new_name
    };

    let text_width = (display_text.chars().count().max(8) as f32 * mono.px) + padding_x * 2.0 + 4.0;
    let box_width = text_width.clamp(100.0, 300.0);
    let box_height = line_height + padding_y * 2.0;

    let popup_data = RenameInputData {
        editor,
        line,
        character,
        text: display_text.to_string(),
        original_text: rename_state.original_text.clone(),
        cursor_position: display_text.chars().count(),
        width: box_width,
        height: box_height,
    };

    upsert_popup(&mut commands, &existing, popup_data, "RenameInput");
}
