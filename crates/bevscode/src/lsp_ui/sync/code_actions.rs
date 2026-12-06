use crate::text_view::CellPx;
use bevy::prelude::*;
use bevy_instanced_text::MonoCellWidth;
use bevy_instanced_text_editor::RopeBuffer;
use bevy_lsp::{CharOffset, CodeActionOrCommand};

use crate::text_view::InstancedText;
use crate::types::{CodeEditor, CursorState};

use super::super::components::{CodeActionCategory, CodeActionItemData, CodeActionsPopupData};
use super::super::state::{LspCodeActionsPopup, CODE_ACTIONS_MAX};
use super::{
    buffer_position, despawn_orphan_popups, despawn_popups_for_editor, has_popup_for_editor,
    upsert_popup,
};

type CodeActionsSyncQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        Ref<'static, LspCodeActionsPopup>,
        Ref<'static, CursorState>,
        Ref<'static, InstancedText<RopeBuffer>>,
        Ref<'static, TextFont>,
        &'static bevy::text::LineHeight,
        Ref<'static, MonoCellWidth>,
    ),
    With<CodeEditor>,
>;

/// Sync code action state to semantic popup data.
pub fn sync_code_actions_popup(
    mut commands: Commands,
    query: CodeActionsSyncQuery,
    existing: Query<(Entity, &CodeActionsPopupData)>,
) {
    despawn_orphan_popups(&mut commands, &existing, |editor| query.contains(editor));
    for (editor, action_state, cursor_state, buffer, font, lh, mono) in &query {
        if !action_state.is_visible() {
            despawn_popups_for_editor(&mut commands, &existing, editor);
            continue;
        }

        let already_exists = has_popup_for_editor(&existing, editor);
        if already_exists
            && !action_state.is_changed()
            && !cursor_state.is_changed()
            && !buffer.is_changed()
            && !font.is_changed()
            && !mono.is_changed()
        {
            continue;
        }

        let line_height = crate::text_view::line_height_px(*lh, font.font_size);
        let (line, character) = buffer_position(&buffer, CharOffset(cursor_state.position.0));

        let max_label_len = action_state
            .actions
            .iter()
            .map(|a| match a {
                CodeActionOrCommand::Action(action) => action.title.chars().count(),
                CodeActionOrCommand::Command(cmd) => cmd.title.chars().count(),
            })
            .max()
            .unwrap_or(20);

        let box_width = (max_label_len as f32 * mono.px() + 20.0).clamp(200.0, 400.0);
        let visible_count = action_state.actions.len().min(CODE_ACTIONS_MAX);
        let box_height = (visible_count as f32 * line_height) + 10.0;

        let actions: Vec<CodeActionItemData> = action_state
            .actions
            .iter()
            .take(CODE_ACTIONS_MAX)
            .map(|a| {
                let (category, title, is_preferred) = match a {
                    CodeActionOrCommand::Action(action) => {
                        let category = match &action.kind {
                            Some(kind) if kind.as_str().starts_with("quickfix") => {
                                CodeActionCategory::QuickFix
                            }
                            Some(kind) if kind.as_str().starts_with("refactor") => {
                                CodeActionCategory::Refactor
                            }
                            Some(kind) if kind.as_str().starts_with("source") => {
                                CodeActionCategory::Source
                            }
                            _ => CodeActionCategory::Other,
                        };
                        (
                            category,
                            action.title.as_str(),
                            action.is_preferred.unwrap_or(false),
                        )
                    }
                    CodeActionOrCommand::Command(c) => {
                        (CodeActionCategory::Command, c.title.as_str(), false)
                    }
                };
                CodeActionItemData {
                    title: title.to_string(),
                    category,
                    is_preferred,
                }
            })
            .collect();

        let popup_data = CodeActionsPopupData {
            editor,
            line,
            character,
            actions,
            selected_index: action_state.selected_index,
            width: box_width,
            height: box_height,
        };

        upsert_popup(&mut commands, &existing, popup_data, "CodeActionsPopup");
    }
}
