//! The adapter's half of inlay hints and document highlights: the server's
//! answers, kept in [`super::state`], fill the editor's provider-agnostic
//! [`bevy_code_editor::annotations::InlineAnnotations`] and
//! [`bevy_code_editor::highlights::RangeHighlights`].

pub mod document_highlights;
pub mod inlay_hints;

pub use document_highlights::sync_document_highlights;
pub use inlay_hints::sync_inlay_hints;

/// A server position as a char offset in `rope` (clamped to the text).
pub(crate) fn position_to_char(
    rope: &ropey::Rope,
    caps: &bevy_lsp::LspServerCapabilities,
    position: lsp_types::Position,
) -> usize {
    if position.line as usize >= rope.len_lines() {
        return rope.len_chars();
    }
    let byte = bevy_lsp::lsp_position_to_rope_byte(rope, position, caps.position_encoding()).get();
    rope.byte_to_char(byte.min(rope.len_bytes()))
}
