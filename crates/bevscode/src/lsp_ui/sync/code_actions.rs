use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy_instanced_text::MonoCellWidth;
use bevy_instanced_text_editor::RopeBuffer;
use bevy_lsp::CodeActionOrCommand;

use crate::text_view::InstancedText;
use crate::types::{CodeEditor, CursorState};

use super::super::components::{CodeActionItemData, CodeActionsPopupData};
use super::super::state::LspCodeActionsPopup;
use super::{buffer_position, despawn_all, upsert_popup};

type CodeActionsSyncQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static LspCodeActionsPopup,
        &'static CursorState,
        &'static InstancedText<RopeBuffer>,
        &'static TextFont,
        &'static bevy::text::LineHeight,
        &'static MonoCellWidth,
    ),
    With<CodeEditor>,
>;

/// Sync code action state to marker entity
pub fn sync_code_actions_popup(
    mut commands: Commands,
    query: CodeActionsSyncQuery,
    existing: Query<Entity, With<CodeActionsPopupData>>,
    input_focus: Res<InputFocus>,
) {
    let Some(focused) = input_focus.get() else {
        return;
    };
    let Ok((editor, action_state, cursor_state, buffer, font, lh, mono)) = query.get(focused)
    else {
        return;
    };
    let line_height = bevy_instanced_text::resolve_line_height(*lh, font.font_size);

    if !action_state.visible || action_state.actions.is_empty() {
        despawn_all(&mut commands, existing.iter());
        return;
    }

    let (line, character) = buffer_position(buffer, cursor_state.cursor_pos);

    let max_label_len = action_state
        .actions
        .iter()
        .map(|a| match a {
            CodeActionOrCommand::Action(action) => action.title.chars().count(),
            CodeActionOrCommand::Command(cmd) => cmd.title.chars().count(),
        })
        .max()
        .unwrap_or(20);

    let box_width = (max_label_len as f32 * mono.px + 20.0).clamp(200.0, 400.0);
    let visible_count = action_state.actions.len().min(10);
    let box_height = (visible_count as f32 * line_height) + 10.0;

    let actions: Vec<CodeActionItemData> = action_state
        .actions
        .iter()
        .take(10)
        .map(|a| {
            let (icon, title, is_preferred) = match a {
                CodeActionOrCommand::Action(action) => {
                    let icon = match &action.kind {
                        Some(kind) if kind.as_str().starts_with("quickfix") => "🔧",
                        Some(kind) if kind.as_str().starts_with("refactor") => "✨",
                        Some(kind) if kind.as_str().starts_with("source") => "📁",
                        _ => "💡",
                    };
                    (
                        icon,
                        action.title.as_str(),
                        action.is_preferred.unwrap_or(false),
                    )
                }
                CodeActionOrCommand::Command(c) => ("⚡", c.title.as_str(), false),
            };
            CodeActionItemData {
                title: title.to_string(),
                icon: icon.to_string(),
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
