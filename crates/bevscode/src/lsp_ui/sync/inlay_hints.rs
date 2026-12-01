use bevy::prelude::*;

use crate::settings::Suggest;
use crate::types::CodeEditor;

use super::super::components::{InlayHintData, InlayHintKind};
use super::super::state::LspInlayHints;
use super::despawn_all;

type InlayHintSyncQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        Ref<'static, LspInlayHints>,
        Option<Ref<'static, Suggest>>,
    ),
    With<CodeEditor>,
>;

/// Sync per-editor inlay hints to [`InlayHintData`] entities scoped to each editor.
pub fn sync_inlay_hints(
    mut commands: Commands,
    query: InlayHintSyncQuery,
    existing: Query<(Entity, &InlayHintData)>,
) {
    for (editor, hint_state, suggest) in &query {
        let suggest_changed = suggest.as_ref().is_some_and(|s| s.is_changed());
        if !hint_state.is_changed() && !suggest_changed {
            continue;
        }

        let stale = existing
            .iter()
            .filter(|(_, h)| h.editor == editor)
            .map(|(e, _)| e);
        despawn_all(&mut commands, stale);

        let hints = hint_state.hints();
        if hints.is_empty() {
            continue;
        }

        let max_len = suggest.map(|s| s.inlay_hints.maximum_length as usize);

        for hint in hints {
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
                    editor,
                    label: label_text,
                    kind,
                    line: hint.position.line,
                    character: hint.position.character,
                },
                Name::new("InlayHint"),
            ));
        }
    }
}
