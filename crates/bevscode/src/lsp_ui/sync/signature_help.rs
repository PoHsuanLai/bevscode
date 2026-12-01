use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy_instanced_text::MonoCellWidth;
use bevy_instanced_text_editor::RopeBuffer;

use crate::text_view::InstancedText;
use crate::types::{CodeEditor, CursorState};

use super::super::components::SignatureHelpPopupData;
use super::super::state::LspSignatureHelpPopup;
use super::{buffer_position, despawn_all, upsert_popup};

type SignatureHelpSyncQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static LspSignatureHelpPopup,
        &'static CursorState,
        &'static InstancedText<RopeBuffer>,
        &'static TextFont,
        &'static MonoCellWidth,
    ),
    With<CodeEditor>,
>;

/// Sync signature help state to marker entity
pub fn sync_signature_help_popup(
    mut commands: Commands,
    query: SignatureHelpSyncQuery,
    existing: Query<Entity, With<SignatureHelpPopupData>>,
    input_focus: Res<InputFocus>,
) {
    let Some(focused) = input_focus.get() else {
        return;
    };
    let Ok((editor, sig_state, cursor_state, buffer, font, mono)) = query.get(focused) else {
        return;
    };

    if !sig_state.visible || sig_state.signatures.is_empty() {
        despawn_all(&mut commands, existing.iter());
        return;
    }

    let Some(signature) = sig_state.current_signature() else {
        despawn_all(&mut commands, existing.iter());
        return;
    };

    let (line, character) = buffer_position(buffer, cursor_state.cursor_pos);

    let font_size = bevy_instanced_text::font_size_px(font.font_size) * 0.9;
    let padding = 8.0;

    let sig_label = &signature.label;
    let box_width =
        (sig_label.chars().count() as f32 * mono.px * 0.9 + padding * 2.0).clamp(100.0, 600.0);
    let box_height = font_size * 1.4 + padding * 2.0;

    let parameter_ranges = signature
        .parameters
        .as_ref()
        .map(|params| {
            params
                .iter()
                .filter_map(|p| match &p.label {
                    lsp_types::ParameterLabel::LabelOffsets(offsets) => {
                        Some((offsets[0] as usize, offsets[1] as usize))
                    }
                    lsp_types::ParameterLabel::Simple(s) => sig_label
                        .find(s.as_str())
                        .map(|start| (start, start + s.len())),
                })
                .collect()
        })
        .unwrap_or_default();

    let popup_data = SignatureHelpPopupData {
        editor,
        line,
        character,
        label: sig_label.clone(),
        active_parameter: sig_state.active_parameter,
        parameter_ranges,
        total_signatures: sig_state.signatures.len(),
        current_index: sig_state.active_signature,
        width: box_width,
        height: box_height,
    };

    upsert_popup(&mut commands, &existing, popup_data, "SignatureHelpPopup");
}
