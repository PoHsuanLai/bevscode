use crate::text_view::CellPx;
use bevy::prelude::*;
use bevy_instanced_text::MonoCellWidth;
use bevy_instanced_text_editor::RopeBuffer;
use bevy_lsp::{lsp_position_to_rope_char, LspServerCapabilities};

use crate::text_view::InstancedText;
use crate::types::CodeEditor;

use super::super::components::RenamePopupData;
use super::super::state::LspRenamePopup;
use super::{
    buffer_position, despawn_orphan_popups, despawn_popups_for_editor, has_popup_for_editor,
    upsert_popup,
};

type RenameSyncQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        Ref<'static, LspRenamePopup>,
        Ref<'static, InstancedText<RopeBuffer>>,
        Ref<'static, LspServerCapabilities>,
        Ref<'static, TextFont>,
        &'static bevy::text::LineHeight,
        Ref<'static, MonoCellWidth>,
    ),
    With<CodeEditor>,
>;

/// Sync rename state to semantic popup data.
pub fn sync_rename_input(
    mut commands: Commands,
    query: RenameSyncQuery,
    existing: Query<(Entity, &RenamePopupData)>,
) {
    despawn_orphan_popups(&mut commands, &existing, |editor| query.contains(editor));
    for (editor, rename_state, buffer, caps, font, lh, mono) in &query {
        let LspRenamePopup::Editing {
            range,
            original_text,
            new_name,
            ..
        } = &*rename_state
        else {
            despawn_popups_for_editor(&mut commands, &existing, editor);
            continue;
        };

        let already_exists = has_popup_for_editor(&existing, editor);
        if already_exists
            && !rename_state.is_changed()
            && !buffer.is_changed()
            && !caps.is_changed()
            && !font.is_changed()
            && !mono.is_changed()
        {
            continue;
        }

        let line_height = crate::text_view::line_height_px(*lh, font.font_size);
        let anchor_char =
            lsp_position_to_rope_char(buffer.rope(), range.start, caps.position_encoding());
        let (line, character) = buffer_position(&buffer, anchor_char);

        let padding_x = 4.0;
        let padding_y = 2.0;

        let display_text = if new_name.is_empty() {
            original_text
        } else {
            new_name
        };

        let text_width =
            (display_text.chars().count().max(8) as f32 * mono.px()) + padding_x * 2.0 + 4.0;
        let box_width = text_width.clamp(100.0, 300.0);
        let box_height = line_height + padding_y * 2.0;

        let popup_data = RenamePopupData {
            editor,
            line,
            character,
            text: display_text.clone(),
            original_text: original_text.clone(),
            cursor_position: display_text.chars().count(),
            width: box_width,
            height: box_height,
        };

        upsert_popup(&mut commands, &existing, popup_data, "RenamePopup");
    }
}
