use bevy::input_focus::InputFocus;
use bevy::prelude::*;

use crate::settings::Suggest;
use crate::types::CodeEditor;

use super::super::components::{InlayHintData, InlayHintKind, LspUiElement};
use super::super::state::LspInlayHints;
use super::despawn_all;

/// Sync inlay hints to marker entities.
///
/// Each entity carries a `InlayHintData` with semantic data only
/// `(line, character, label, kind)`. Renderers compose the world
/// position from those fields + the editor's `RowMetrics`, so this
/// system doesn't need to invalidate on viewport / scroll / font
/// changes — the renderer reads live state.
pub fn sync_inlay_hints(
    mut commands: Commands,
    query: Query<(Ref<LspInlayHints>, Option<&Suggest>), With<CodeEditor>>,
    existing: Query<Entity, With<InlayHintData>>,
    input_focus: Res<InputFocus>,
) {
    let Some(focused) = input_focus.get() else {
        return;
    };
    let Ok((hint_state, suggest)) = query.get(focused) else {
        return;
    };

    if !hint_state.is_changed() {
        return;
    }

    despawn_all(&mut commands, existing.iter());

    if hint_state.hints.is_empty() {
        return;
    }

    let max_len = suggest.map(|s| s.inlay_hints.maximum_length as usize);

    for hint in &hint_state.hints {
        let mut label_text = match &hint.label {
            lsp_types::InlayHintLabel::String(s) => s.clone(),
            lsp_types::InlayHintLabel::LabelParts(parts) => parts
                .iter()
                .map(|p| p.value.as_str())
                .collect::<Vec<_>>()
                .join(""),
        };

        if let Some(max) = max_len {
            if max > 0 && label_text.chars().count() > max {
                let keep = max.saturating_sub(1);
                let truncated: String = label_text.chars().take(keep).collect();
                label_text = format!("{truncated}\u{2026}");
            }
        }

        let kind = match hint.kind {
            Some(lsp_types::InlayHintKind::TYPE) => InlayHintKind::Type,
            Some(lsp_types::InlayHintKind::PARAMETER) => InlayHintKind::Parameter,
            _ => InlayHintKind::Other,
        };

        commands.spawn((
            InlayHintData {
                label: label_text,
                kind,
                line: hint.position.line,
                character: hint.position.character,
            },
            LspUiElement,
            Name::new("InlayHint"),
        ));
    }
}
