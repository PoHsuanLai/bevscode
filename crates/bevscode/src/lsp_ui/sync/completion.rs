use crate::text_view::CellPx;
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy_instanced_text::MonoCellWidth;
use bevy_instanced_text_editor::RopeBuffer;
use bevy_lsp::CharOffset;

use crate::settings::LspConfig;
use crate::text_view::InstancedText;
use crate::types::{CodeEditor, CursorState};

use super::super::completion::LspCompletionPopup;
use super::super::components::{CompletionItemData, CompletionPopupData};
use super::{
    buffer_position, despawn_popups_except, despawn_popups_for_editor, has_popup_for_editor,
    upsert_popup,
};

type CompletionSyncQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        Ref<'static, LspCompletionPopup>,
        Ref<'static, CursorState>,
        Ref<'static, InstancedText<RopeBuffer>>,
        Ref<'static, TextFont>,
        &'static bevy::text::LineHeight,
        Ref<'static, MonoCellWidth>,
        Ref<'static, LspConfig>,
    ),
    With<CodeEditor>,
>;

/// Sync completion state to semantic popup data for the focused editor.
pub fn sync_completion_popup(
    mut commands: Commands,
    query: CompletionSyncQuery,
    existing: Query<(Entity, &CompletionPopupData)>,
    input_focus: Res<InputFocus>,
) {
    let focused = input_focus.get();
    despawn_popups_except(&mut commands, &existing, focused);

    let Some(focused) = focused else {
        return;
    };
    let Ok((editor, completion_state, cursor_state, buffer, font, lh, mono, lsp)) =
        query.get(focused)
    else {
        return;
    };

    if !completion_state.visible {
        despawn_popups_for_editor(&mut commands, &existing, editor);
        return;
    }

    let already_exists = has_popup_for_editor(&existing, editor);
    if already_exists
        && !completion_state.is_changed()
        && !cursor_state.is_changed()
        && !buffer.is_changed()
        && !font.is_changed()
        && !mono.is_changed()
        && !lsp.is_changed()
    {
        return;
    }

    let filtered_items = completion_state.filtered_items();
    if filtered_items.is_empty() {
        despawn_popups_for_editor(&mut commands, &existing, editor);
        return;
    }

    let line_height = crate::text_view::line_height_px(*lh, font.font_size);
    let (line, character) = buffer_position(&buffer, CharOffset(cursor_state.position.0));

    let max_char_count = filtered_items
        .iter()
        .take(10)
        .map(|item| {
            let label_len = item.label().chars().count();
            let detail_len = item.detail().map(|d| d.chars().count()).unwrap_or(0);
            label_len + detail_len + 7
        })
        .max()
        .unwrap_or(20);

    let calculated_width = (max_char_count as f32 * mono.px()) + 20.0;
    let box_width = calculated_width.clamp(200.0, 600.0);

    let max_visible = lsp.completion.max_items;
    let total_items = filtered_items.len();
    let visible_count = total_items.min(max_visible);
    let box_height = (visible_count as f32 * line_height) + 10.0;

    let items: Vec<CompletionItemData> = filtered_items
        .iter()
        .map(CompletionItemData::from)
        .collect();

    let selected_documentation = filtered_items
        .get(completion_state.selected_index)
        .and_then(|item| {
            let label = item.label();
            completion_state.resolved.get(label).and_then(|resolved| {
                resolved
                    .documentation
                    .as_ref()
                    .map(|doc| match doc {
                        lsp_types::Documentation::String(s) => s.clone(),
                        lsp_types::Documentation::MarkupContent(m) => m.value.clone(),
                    })
                    .filter(|s| !s.is_empty())
            })
        });

    let popup_data = CompletionPopupData {
        editor,
        line,
        character,
        items,
        selected_index: completion_state.selected_index,
        scroll_offset: completion_state.scroll_offset,
        max_visible,
        width: box_width,
        height: box_height,
        selected_documentation,
    };

    upsert_popup(&mut commands, &existing, popup_data, "CompletionPopup");
}
