//! Inline LSP decorations: document highlights (engine overlay rects).

use bevy::prelude::*;
use bevy_instanced_text::{
    CornerRadii, DisplayLayout, MonoCellWidth, RowRect, RowVertical, SourceByte,
};

use crate::text_view::CellPx;

use crate::lsp_ui::components::DocumentHighlightData;
pub use crate::lsp_ui::components::InlineDecorationsTheme;
use crate::types::CodeEditor;

type HighlightEditors<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static MonoCellWidth,
        &'static DisplayLayout,
        &'static mut crate::display_map::RowDecorations,
        Option<&'static InlineDecorationsTheme>,
    ),
    With<CodeEditor>,
>;

/// Collect a [`RowRect`] for every [`DocumentHighlightData`] into its owning
/// editor's `DocumentHighlights` row layer, drawn under the text.
pub fn render_document_highlights(
    highlights: Query<&DocumentHighlightData>,
    mut editors: HighlightEditors,
) {
    let default_theme = InlineDecorationsTheme::default();
    for (editor_entity, mono, layout, mut rects, theme) in &mut editors {
        let theme = theme.unwrap_or(&default_theme);
        let mut next = Vec::new();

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
                layout.buffer_to_display(buffer_row, SourceByte(start_byte))
            else {
                continue;
            };

            let start_x = layout
                .x_at_byte(display_row, start_byte_in_row)
                .unwrap_or(start_byte as f32 * mono.px());

            let end_x = match highlight.end_byte {
                None => layout
                    .find_line(display_row)
                    .and_then(|l| layout.x_at_byte(display_row, SourceByte(l.text.len())))
                    .unwrap_or(start_x + 200.0 * mono.px()),
                Some(end_byte) => {
                    let end_byte_in_row =
                        SourceByte(end_byte.saturating_sub(start_byte) + start_byte_in_row.0);
                    layout
                        .x_after_source_range(display_row, start_byte_in_row, end_byte_in_row)
                        .unwrap_or(start_x + end_byte.saturating_sub(start_byte) as f32 * mono.px())
                }
            };

            if end_x <= start_x {
                continue;
            }

            next.push(RowRect {
                display_row,
                horizontal: (start_x..end_x).into(),
                vertical: RowVertical::GlyphBand,
                color,
                corners: CornerRadii::ZERO,
            });
        }
        crate::display_map::set_row_layer(
            &mut rects,
            crate::display_map::RowPlacement::Under,
            crate::display_map::RowLayer::DocumentHighlights,
            next,
        );
    }
}
