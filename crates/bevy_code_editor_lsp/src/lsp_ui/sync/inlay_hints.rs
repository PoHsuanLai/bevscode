use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;
use bevy_lsp::LspServerCapabilities;

use crate::settings::Suggest;
use bevy_code_editor::annotations::{AnnotationKind, InlineAnnotation, InlineAnnotations};
use bevy_code_editor::text_view::InstancedText;
use bevy_code_editor::types::CodeEditor;

use super::super::state::LspInlayHints;
use super::position_to_char;

type InlayHintSyncQuery<'w, 's> = Query<
    'w,
    's,
    (
        Ref<'static, LspInlayHints>,
        Ref<'static, InstancedText<RopeBuffer>>,
        Option<Ref<'static, LspServerCapabilities>>,
        Option<Ref<'static, Suggest>>,
        &'static mut InlineAnnotations,
    ),
    With<CodeEditor>,
>;

/// Fill each editor's [`InlineAnnotations`] from its server's inlay hints
/// (labels cut to `Suggest::inlay_hints.maximum_length`) when the server
/// sends new ones; between answers, edits move them
/// ([`bevy_code_editor::char_offsets`]). Cleared while the editor has no server.
pub fn sync_inlay_hints(mut editors: InlayHintSyncQuery) {
    for (hint_state, buffer, caps, suggest, mut annotations) in &mut editors {
        let Some(caps) = caps else {
            if !annotations.is_empty() {
                annotations.clear();
            }
            continue;
        };
        let suggest_changed = suggest.as_ref().is_some_and(|s| s.is_changed());
        if !hint_state.is_changed() && !caps.is_changed() && !suggest_changed {
            continue;
        }
        let max_len = suggest.map_or(0, |s| s.inlay_hints.maximum_length as usize);
        let rope = buffer.rope();
        let next: Vec<InlineAnnotation> = hint_state
            .hints()
            .iter()
            .filter(|hint| (hint.position.line as usize) < rope.len_lines())
            .map(|hint| InlineAnnotation {
                offset: position_to_char(rope, &caps, hint.position),
                label: padded(hint, truncate(label(&hint.label), max_len)),
                kind: match hint.kind {
                    Some(lsp_types::InlayHintKind::TYPE) => AnnotationKind::Type,
                    Some(lsp_types::InlayHintKind::PARAMETER) => AnnotationKind::Parameter,
                    _ => AnnotationKind::Other,
                },
            })
            .collect();
        if annotations.0 != next {
            annotations.0 = next;
        }
    }
}

fn label(label: &lsp_types::InlayHintLabel) -> String {
    match label {
        lsp_types::InlayHintLabel::String(s) => s.clone(),
        lsp_types::InlayHintLabel::LabelParts(parts) => {
            parts.iter().map(|p| p.value.as_str()).collect()
        }
    }
}

/// `label` with the spaces the server asked for on either side
/// (rust-analyzer pads parameter hints on the right: `k: "p"`).
fn padded(hint: &lsp_types::InlayHint, label: String) -> String {
    let left = if hint.padding_left == Some(true) {
        " "
    } else {
        ""
    };
    let right = if hint.padding_right == Some(true) {
        " "
    } else {
        ""
    };
    format!("{left}{label}{right}")
}

/// `text` cut to `max` chars with an ellipsis (`0` = no limit).
fn truncate(text: String, max: usize) -> String {
    if max == 0 || text.chars().count() <= max {
        return text;
    }
    let kept: String = text.chars().take(max - 1).collect();
    format!("{kept}\u{2026}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_labels_are_cut_with_an_ellipsis() {
        assert_eq!(truncate("abcdef".into(), 4), "abc\u{2026}");
        assert_eq!(truncate("abc".into(), 4), "abc");
        assert_eq!(truncate("abcdef".into(), 0), "abcdef");
    }

    /// The server's padding shows; it used to be dropped, so a parameter
    /// hint ran into its argument (`k:"p"`).
    #[test]
    fn hints_keep_the_padding_the_server_asks_for() {
        let hint = |left, right| lsp_types::InlayHint {
            position: lsp_types::Position::new(0, 0),
            label: lsp_types::InlayHintLabel::String("k:".into()),
            kind: None,
            text_edits: None,
            tooltip: None,
            padding_left: left,
            padding_right: right,
            data: None,
        };
        let label = |h: &lsp_types::InlayHint| padded(h, "k:".into());
        assert_eq!(label(&hint(None, Some(true))), "k: ");
        assert_eq!(label(&hint(Some(true), Some(false))), " k:");
        assert_eq!(label(&hint(None, None)), "k:");
    }
}
