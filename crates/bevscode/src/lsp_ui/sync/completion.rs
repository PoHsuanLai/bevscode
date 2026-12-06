use crate::text_view::CellPx;
use bevy::prelude::*;
use bevy_instanced_text::MonoCellWidth;
use bevy_instanced_text_editor::RopeBuffer;
use bevy_lsp::CharOffset;

use crate::completion::CompletionMenu;
use crate::settings::LspConfig;
use crate::text_view::InstancedText;
use crate::types::{CodeEditor, CursorState};

use super::super::components::{CompletionItemData, CompletionPopupData};
use super::{buffer_position, despawn_popups_for_editor, has_popup_for_editor, upsert_popup};

type CompletionSyncQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        Ref<'static, CompletionMenu>,
        Ref<'static, CursorState>,
        Ref<'static, InstancedText<RopeBuffer>>,
        Ref<'static, TextFont>,
        &'static bevy::text::LineHeight,
        Ref<'static, MonoCellWidth>,
        Ref<'static, LspConfig>,
    ),
    With<CodeEditor>,
>;

/// Sync each editor's shown [`CompletionMenu`] to its [`CompletionPopupData`].
pub fn sync_completion_popup(
    mut commands: Commands,
    query: CompletionSyncQuery,
    existing: Query<(Entity, &CompletionPopupData)>,
) {
    // Popups whose editor is gone.
    for (entity, data) in &existing {
        if query.get(data.editor).is_err() {
            commands
                .entity(entity)
                .queue_silenced(bevy::ecs::system::entity_command::despawn());
        }
    }
    for (editor, menu, cursor_state, buffer, font, lh, mono, lsp) in &query {
        if !menu.is_shown() {
            despawn_popups_for_editor(&mut commands, &existing, editor);
            continue;
        }
        if has_popup_for_editor(&existing, editor)
            && !menu.is_changed()
            && !cursor_state.is_changed()
            && !buffer.is_changed()
            && !font.is_changed()
            && !mono.is_changed()
            && !lsp.is_changed()
        {
            continue;
        }

        let entries: Vec<_> = menu.visible().iter().map(|&i| &menu.entries()[i]).collect();
        let line_height = crate::text_view::line_height_px(*lh, font.font_size);
        let (line, character) = buffer_position(&buffer, CharOffset(cursor_state.position.0));

        let max_visible = lsp.completion.max_items;
        let max_char_count = entries
            .iter()
            .skip(menu.scroll())
            .take(max_visible)
            .map(|entry| {
                let label_len = entry.label.chars().count();
                let detail_len = entry.detail.as_ref().map_or(0, |d| d.chars().count());
                label_len + detail_len + 7
            })
            .max()
            .unwrap_or(20);
        let box_width = ((max_char_count as f32 * mono.px()) + 20.0).clamp(200.0, 600.0);
        let visible_count = entries.len().min(max_visible);
        let box_height = (visible_count as f32 * line_height) + 10.0;

        let popup_data = CompletionPopupData {
            editor,
            line,
            character,
            items: entries
                .iter()
                .map(|e| CompletionItemData::from(*e))
                .collect(),
            selected_index: menu.active(),
            scroll_offset: menu.scroll(),
            max_visible,
            width: box_width,
            height: box_height,
            selected_documentation: menu.active_entry().and_then(|e| e.documentation.clone()),
        };
        upsert_popup(&mut commands, &existing, popup_data, "CompletionPopup");
    }
}
