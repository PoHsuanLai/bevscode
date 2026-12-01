//! Inline LSP decorations: document highlights (engine overlay rects).

use bevy::prelude::*;
use bevy_instanced_text::{
    CornerRadii, DisplayLayout, MonoCellWidth, RectOverlay, RowVertical, TextOverlays,
};

pub use crate::lsp_ui::components::InlineDecorationsTheme;
use crate::lsp_ui::components::DocumentHighlightData;
use crate::types::CodeEditor;

/// Push a [`RectOverlay`] for every [`DocumentHighlightData`] into its owning
/// editor's [`TextOverlays`] (engine overlay slot `z = -2`).
pub fn render_document_highlights(
    highlights: Query<&DocumentHighlightData>,
    mut editors: Query<
        (Entity, &MonoCellWidth, &DisplayLayout, &mut TextOverlays),
        With<CodeEditor>,
    >,
    theme: Res<InlineDecorationsTheme>,
) {
    for (editor_entity, mono, layout, mut overlays) in &mut editors {
        overlays.0.retain(|r| r.z != -2);

        for highlight in highlights.iter() {
            if highlight.editor != editor_entity {
                continue;
            }
            let color = if highlight.is_write {
                theme.highlight_write
            } else {
                theme.highlight_read
            };

            let buffer_row = highlight.line;
            let start_byte = highlight.start_byte;
            let Some((display_row, start_byte_in_row)) =
                layout.buffer_to_display(buffer_row, start_byte)
            else {
                continue;
            };

            let start_x = layout
                .x_at_byte(display_row, start_byte_in_row)
                .unwrap_or(start_byte as f32 * mono.px);

            let end_x = match highlight.end_byte {
                None => layout
                    .lines
                    .iter()
                    .find(|l| l.display_row == display_row)
                    .and_then(|l| layout.x_at_byte(display_row, l.text.len()))
                    .unwrap_or(start_x + 200.0 * mono.px),
                Some(end_byte) => {
                    let end_byte_in_row = end_byte.saturating_sub(start_byte) + start_byte_in_row;
                    layout
                        .x_after_source_range(display_row, start_byte_in_row, end_byte_in_row)
                        .unwrap_or(start_x + end_byte.saturating_sub(start_byte) as f32 * mono.px)
                }
            };

            if end_x <= start_x {
                continue;
            }

            overlays.0.push(RectOverlay {
                display_row,
                x_range: start_x..end_x,
                vertical: RowVertical::Full,
                color,
                z: -2,
                corners: CornerRadii::ZERO,
            });
        }
    }
}
