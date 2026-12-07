//! Hover: handle hover responses into popup state.

use bevy::prelude::*;
use lsp_types::MarkupKind;

use bevy_code_editor::types::CodeEditor;

use super::super::state::{HoverContentView, HoverLifecycle, LspHoverPopup};
use bevy_lsp::LspHoverResponse;

pub fn on_lsp_hover(
    trigger: On<LspHoverResponse>,
    mut query: Query<(&mut LspHoverPopup, &mut HoverLifecycle), With<CodeEditor>>,
) {
    let ev = trigger.event();
    let Ok((mut hover_state, mut hover_lifecycle)) = query.get_mut(ev.entity) else {
        return;
    };
    if !hover_lifecycle.accept_response(ev.id) {
        return;
    }
    match &ev.hover {
        Some(hover) => {
            hover_state.show(hover.clone().into());
            hover_lifecycle.hot_zone = hover.range;
        }
        None => {
            // Keep visible state armed with empty content so covering diagnostics
            // still render in `sync_hover_popup`.
            hover_state.show(HoverContentView {
                content: String::new(),
                kind: MarkupKind::PlainText,
                range: None,
            });
            hover_lifecycle.hot_zone = None;
        }
    }
}
