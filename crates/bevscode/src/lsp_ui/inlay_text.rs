//! Inlay hints as virtual text: each editor's `InlayHintData` entities become
//! its [`DecorationLayer::InlayHints`] layer, which the editor splices into
//! its line styles (subsequent source glyphs shift right).

use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;

use crate::display_map::{set_layer_virtual_text, DecorationLayer, LineDecorations, VirtualText};
use crate::text_view::InstancedText;
use crate::types::CodeEditor;

use super::components::{InlayHintData, InlayHintKind, InlineDecorationsTheme};
use super::state::LspInlayHints;

type InlayEditors<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        Ref<'static, InstancedText<RopeBuffer>>,
        &'static bevy_lsp::LspServerCapabilities,
        Ref<'static, LspInlayHints>,
        Option<Ref<'static, InlineDecorationsTheme>>,
        &'static mut LineDecorations,
    ),
    With<CodeEditor>,
>;

/// Turn each editor's inlay hints into its inlay virtual text when the
/// hints, the text or the theme changed.
///
/// `InlayHintData.character` is in the server's negotiated position
/// encoding (UTF-16 code units by default), converted with
/// `bevy_lsp::lsp_position_to_rope_byte`.
pub fn inlay_hints_to_virtual_text(
    mut editors: InlayEditors,
    hints: Query<Ref<InlayHintData>>,
    mut theme_removed: RemovedComponents<InlineDecorationsTheme>,
    mut hints_removed: RemovedComponents<InlayHintData>,
) {
    let theme_removed: bevy::platform::collections::HashSet<Entity> =
        theme_removed.read().collect();
    // Hint entities are respawned without `LspInlayHints` changing (e.g.
    // when `Suggest::inlay_hints.maximum_length` changes the labels).
    let hints_respawned = hints_removed.read().count() > 0;
    let default_theme = InlineDecorationsTheme::default();
    for (editor, buffer, caps, hint_state, theme, mut decorations) in &mut editors {
        let theme_changed =
            theme.as_ref().is_some_and(Ref::is_changed) || theme_removed.contains(&editor);
        let hints_added = hints
            .iter()
            .any(|hint| hint.editor == editor && hint.is_added());
        if !hint_state.is_changed()
            && !buffer.is_changed()
            && !theme_changed
            && !hints_added
            && !hints_respawned
        {
            continue;
        }
        let theme = theme.as_deref().unwrap_or(&default_theme);
        let rope = buffer.rope();
        let encoding = caps.position_encoding();
        let mut text: Vec<VirtualText> = hints
            .iter()
            .filter(|hint| hint.editor == editor && (hint.line as usize) < rope.len_lines())
            .map(|hint| {
                let line_start = rope.line_to_byte(hint.line as usize);
                let position = lsp_types::Position {
                    line: hint.line,
                    character: hint.character,
                };
                let byte = bevy_lsp::lsp_position_to_rope_byte(rope, position, encoding).get();
                VirtualText {
                    line: hint.line,
                    byte: byte.saturating_sub(line_start),
                    span: inlay_span(&hint, theme),
                }
            })
            .collect();
        // Query order isn't stable; sort so an unchanged set compares equal.
        text.sort_by(|a, b| (a.line, a.byte, &a.span.text).cmp(&(b.line, b.byte, &b.span.text)));
        set_layer_virtual_text(&mut decorations, DecorationLayer::InlayHints, text);
    }
}

/// The virtual span for one inlay hint.
fn inlay_span(
    hint: &InlayHintData,
    theme: &InlineDecorationsTheme,
) -> bevy_instanced_text::FormattedSpan {
    let color = match hint.kind {
        InlayHintKind::Type => theme.inlay_type,
        InlayHintKind::Parameter => theme.inlay_parameter,
        InlayHintKind::Other => theme.inlay_other,
    };
    let mut style = bevy_instanced_text::TextStyle::fg(color);
    if theme.inlay_font_scale != 1.0 {
        style = style.with_scale(theme.inlay_font_scale);
    }
    bevy_instanced_text::FormattedSpan::virtual_inline(hint.label.clone(), style)
}
