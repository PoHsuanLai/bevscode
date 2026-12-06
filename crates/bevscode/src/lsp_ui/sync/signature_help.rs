use crate::text_view::CellPx;
use bevy::prelude::*;
use bevy_instanced_text::MonoCellWidth;
use bevy_instanced_text_editor::RopeBuffer;
use bevy_lsp::CharOffset;

use crate::text_view::InstancedText;
use crate::types::{CodeEditor, CursorState};

use super::super::components::SignatureHelpPopupData;
use super::super::state::LspSignatureHelpPopup;
use super::{
    buffer_position, despawn_orphan_popups, despawn_popups_for_editor, has_popup_for_editor,
    upsert_popup,
};

type SignatureHelpSyncQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        Ref<'static, LspSignatureHelpPopup>,
        Ref<'static, CursorState>,
        Ref<'static, InstancedText<RopeBuffer>>,
        Ref<'static, TextFont>,
        Ref<'static, MonoCellWidth>,
    ),
    With<CodeEditor>,
>;

/// Convert UTF-16 code-unit offsets `[start_u16, end_u16]` into valid UTF-8
/// byte indices within `label`, returning `None` if reversed or out of bounds.
fn utf16_range_to_utf8_bytes(label: &str, start_u16: u32, end_u16: u32) -> Option<(usize, usize)> {
    if start_u16 >= end_u16 {
        return None;
    }
    let mut u16_pos = 0u32;
    let mut start_byte = None;
    let mut end_byte = None;

    for (byte_idx, ch) in label.char_indices() {
        if u16_pos == start_u16 && start_byte.is_none() {
            start_byte = Some(byte_idx);
        }
        if u16_pos == end_u16 && end_byte.is_none() {
            end_byte = Some(byte_idx);
            break;
        }
        u16_pos = u16_pos.saturating_add(ch.len_utf16() as u32);
    }
    if end_byte.is_none() && u16_pos == end_u16 {
        end_byte = Some(label.len());
    }

    match (start_byte, end_byte) {
        (Some(s), Some(e)) if s < e => Some((s, e)),
        _ => None,
    }
}

/// Sync signature help state to semantic popup data.
pub fn sync_signature_help_popup(
    mut commands: Commands,
    query: SignatureHelpSyncQuery,
    existing: Query<(Entity, &SignatureHelpPopupData)>,
) {
    despawn_orphan_popups(&mut commands, &existing, |editor| query.contains(editor));
    for (editor, sig_state, cursor_state, buffer, font, mono) in &query {
        let Some(signature) = sig_state.current_signature() else {
            despawn_popups_for_editor(&mut commands, &existing, editor);
            continue;
        };

        let already_exists = has_popup_for_editor(&existing, editor);
        if already_exists
            && !sig_state.is_changed()
            && !cursor_state.is_changed()
            && !buffer.is_changed()
            && !font.is_changed()
            && !mono.is_changed()
        {
            continue;
        }

        let (line, character) = buffer_position(&buffer, CharOffset(cursor_state.position.0));

        let font_size = crate::text_view::font_size_px(font.font_size) * 0.9;
        let padding = 8.0;

        let sig_label = &signature.label;
        let box_width = (sig_label.chars().count() as f32 * mono.px() * 0.9 + padding * 2.0)
            .clamp(100.0, 600.0);
        let box_height = font_size * 1.4 + padding * 2.0;

        let parameter_ranges = signature
            .parameters
            .as_ref()
            .map(|params| {
                params
                    .iter()
                    .filter_map(|p| match &p.label {
                        lsp_types::ParameterLabel::LabelOffsets(offsets) => {
                            utf16_range_to_utf8_bytes(sig_label, offsets[0], offsets[1])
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
}

#[cfg(test)]
mod tests {
    use super::utf16_range_to_utf8_bytes;

    #[test]
    fn utf16_label_offsets_convert_to_utf8_byte_slices() {
        // '😀' is 2 UTF-16 code units and 4 UTF-8 bytes.
        let label = "fn f(a: 😀, b: u32)";
        // Parameter 2 ("b: u32") starts after "fn f(a: 😀, " -> UTF-16 offset 12, len 6.
        let (s, e) = utf16_range_to_utf8_bytes(label, 12, 18).expect("valid utf16 range");
        assert_eq!(&label[s..e], "b: u32");
    }

    #[test]
    fn utf16_label_offsets_reject_reversed_or_oob() {
        let label = "fn f(x: i32)";
        assert!(utf16_range_to_utf8_bytes(label, 5, 5).is_none());
        assert!(utf16_range_to_utf8_bytes(label, 8, 3).is_none());
        assert!(utf16_range_to_utf8_bytes(label, 0, 99).is_none());
    }
}
