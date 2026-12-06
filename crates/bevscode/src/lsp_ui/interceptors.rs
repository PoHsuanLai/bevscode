//! Popup key interceptors.
//!
//! Hosted by the LSP UI feature so the queue filter
//! (`crate::input::queue_filter`) doesn't need to know about popup state
//! details: each interceptor returns `true` when it consumed the key, and the
//! filter drops the command the editor queued for it.

use crate::input::actions;
use crate::lsp_ui::completion::{LspCompletionPopup, UnifiedCompletionItem};
use crate::lsp_ui::state::CompletionLifecycle;
use crate::settings::{AcceptSuggestionOnEnter, LspConfig, Suggest, TabCompletion};
use bevy::ecs::world::Mut;
use bevy_instanced_text_editor::CodeEditQueue;
use lsp_types::CompletionItemKind;

/// LSP completion popup interceptor.
///
/// When the popup is visible on `focused` and has filtered items, certain
/// keys are reinterpreted as popup navigation:
/// - `Up` / `Down`: cycle the selected item.
/// - `Enter`: accept under `Suggest::accept_on_enter`
///   (`On` always, `Smart` for snippet / function / method / constructor,
///   `Off` falls through to a literal newline).
/// - `Tab`: accept under `Suggest::tab_completion`
///   (`On` always, `OnlySnippets` for snippet items, `Off` falls through
///   to a literal tab).
/// - `Escape`: dismiss the popup.
///
/// A key a visible popup may take from the editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopupKey {
    Up,
    Down,
    Enter,
    Tab,
    Escape,
}

pub struct CompletionPopupConfig {
    pub max_visible: usize,
    pub accept_on_enter: AcceptSuggestionOnEnter,
    pub tab_completion: TabCompletion,
}

impl CompletionPopupConfig {
    pub fn new(lsp_settings: &LspConfig, suggest: Option<&Suggest>) -> Self {
        Self {
            max_visible: lsp_settings.completion.max_items,
            accept_on_enter: suggest
                .map(|s| s.accept_on_enter)
                .unwrap_or(AcceptSuggestionOnEnter::On),
            tab_completion: suggest
                .map(|s| s.tab_completion)
                .unwrap_or(TabCompletion::Off),
        }
    }
}

pub fn completion_popup_intercept(
    key: PopupKey,
    completion_state: &mut Mut<'_, LspCompletionPopup>,
    completion_lifecycle: &mut Mut<'_, CompletionLifecycle>,
    config: &CompletionPopupConfig,
    queue: &mut CodeEditQueue,
) -> bool {
    let filtered = completion_state.filtered_items();
    let filtered_count = filtered.len();
    let max_visible = config.max_visible;
    if !completion_state.visible || filtered_count == 0 {
        return false;
    }
    match key {
        PopupKey::Up => {
            if completion_state.selected_index > 0 {
                completion_state.selected_index -= 1;
            } else {
                completion_state.selected_index = filtered_count.saturating_sub(1);
            }
            completion_state.ensure_selected_visible_with_max(max_visible);
            true
        }
        PopupKey::Down => {
            if completion_state.selected_index + 1 < filtered_count {
                completion_state.selected_index += 1;
            } else {
                completion_state.selected_index = 0;
            }
            completion_state.ensure_selected_visible_with_max(max_visible);
            true
        }
        PopupKey::Enter => {
            let accept = match config.accept_on_enter {
                AcceptSuggestionOnEnter::Off => false,
                AcceptSuggestionOnEnter::Smart => filtered
                    .get(completion_state.selected_index)
                    .is_some_and(is_snippet_or_callable),
                AcceptSuggestionOnEnter::On => true,
            };
            if !accept {
                return false;
            }
            apply_selected(completion_state, completion_lifecycle, &filtered, queue);

            true
        }
        PopupKey::Tab => {
            let accept = match config.tab_completion {
                TabCompletion::Off => false,
                TabCompletion::OnlySnippets => filtered
                    .get(completion_state.selected_index)
                    .is_some_and(is_snippet),
                TabCompletion::On => true,
            };
            if !accept {
                return false;
            }
            apply_selected(completion_state, completion_lifecycle, &filtered, queue);

            true
        }
        PopupKey::Escape => {
            completion_state.dismiss();
            completion_lifecycle.dismiss();
            true
        }
    }
}

fn apply_selected(
    completion_state: &mut Mut<'_, LspCompletionPopup>,
    completion_lifecycle: &mut Mut<'_, CompletionLifecycle>,
    filtered: &[UnifiedCompletionItem],
    queue: &mut CodeEditQueue,
) {
    if let Some(item) = filtered.get(completion_state.selected_index) {
        let label = item.label().to_string();
        let filter = completion_state.filter.clone();
        completion_state.remember_acceptance(&label, &filter);
    }
    actions::apply_completion(completion_state, completion_lifecycle, queue);
}

fn is_snippet(item: &UnifiedCompletionItem) -> bool {
    matches!(
        item,
        UnifiedCompletionItem::Lsp(lsp) if lsp.kind == Some(CompletionItemKind::SNIPPET)
    )
}

fn is_snippet_or_callable(item: &UnifiedCompletionItem) -> bool {
    match item {
        UnifiedCompletionItem::Lsp(lsp) => matches!(
            lsp.kind,
            Some(
                CompletionItemKind::SNIPPET
                    | CompletionItemKind::FUNCTION
                    | CompletionItemKind::METHOD
                    | CompletionItemKind::CONSTRUCTOR
            )
        ),
        UnifiedCompletionItem::Word(_) => false,
    }
}
