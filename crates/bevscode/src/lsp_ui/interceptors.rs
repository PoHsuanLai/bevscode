//! Keys an open completion menu or code actions popup takes from the
//! editor.
//!
//! The queue filter (`crate::input::queue_filter`) offers each key; when
//! the menu takes it, the filter drops the command the editor queued for
//! it. Accepting goes through [`ApplyCompletion`], the same path a click
//! takes.

use bevy::prelude::*;

use crate::completion::{CompletionKind, CompletionMenu};
use crate::input::commands::{ApplyCodeAction, ApplyCompletion, DismissCodeActions};
use crate::lsp_ui::state::LspCodeActionsPopup;
use crate::settings::{AcceptSuggestionOnEnter, LspConfig, Suggest, TabCompletion};

/// A key an open menu may take from the editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopupKey {
    Up,
    Down,
    Enter,
    Tab,
    Escape,
    /// A typed char: a commit character of the selected entry accepts it,
    /// and the char is still typed.
    Char(char),
}

/// What the menu does with keys, from the editor's settings.
pub struct CompletionPopupConfig {
    pub max_visible: usize,
    pub accept_on_enter: AcceptSuggestionOnEnter,
    pub tab_completion: TabCompletion,
    pub accept_on_commit_character: bool,
}

impl CompletionPopupConfig {
    pub fn new(lsp_settings: &LspConfig, suggest: Option<&Suggest>) -> Self {
        Self {
            max_visible: lsp_settings.completion.max_items,
            accept_on_enter: suggest.map_or(AcceptSuggestionOnEnter::On, |s| s.accept_on_enter),
            tab_completion: suggest.map_or(TabCompletion::Off, |s| s.tab_completion),
            accept_on_commit_character: suggest.is_none_or(|s| s.accept_on_commit_character),
        }
    }
}

/// Offer `key` to `editor`'s menu. Returns `true` when the menu took it.
///
/// - `Up` / `Down` move the selection, wrapping.
/// - `Enter` accepts under [`Suggest::accept_on_enter`] (`Smart`: snippets
///   and functions only).
/// - `Tab` accepts under [`Suggest::tab_completion`] (`OnlySnippets`:
///   snippets only).
/// - `Escape` closes the menu.
/// - A commit character of the selected entry accepts it, under
///   [`Suggest::accept_on_commit_character`]; the char is not taken.
pub fn completion_popup_intercept(
    editor: Entity,
    key: PopupKey,
    menu: &mut Mut<'_, CompletionMenu>,
    config: &CompletionPopupConfig,
    commands: &mut Commands,
) -> bool {
    if !menu.is_shown() {
        // An open menu with nothing to show still closes on Escape, which
        // goes on to the editor since nothing visible took it.
        if key == PopupKey::Escape {
            menu.close();
        }
        return false;
    }
    let kind = menu.active_entry().map(|e| e.kind);
    let snippet = kind == Some(CompletionKind::Snippet);
    let item_index = menu.active();
    let accept = |commands: &mut Commands| {
        commands.trigger(ApplyCompletion {
            entity: editor,
            item_index,
        });
    };
    match key {
        PopupKey::Up => menu.select_previous(config.max_visible),
        PopupKey::Down => menu.select_next(config.max_visible),
        PopupKey::Enter => {
            let take = match config.accept_on_enter {
                AcceptSuggestionOnEnter::Off => false,
                AcceptSuggestionOnEnter::Smart => snippet || kind == Some(CompletionKind::Function),
                AcceptSuggestionOnEnter::On => true,
            };
            if !take {
                return false;
            }
            accept(commands);
        }
        PopupKey::Tab => {
            let take = match config.tab_completion {
                TabCompletion::Off => false,
                TabCompletion::OnlySnippets => snippet,
                TabCompletion::On => true,
            };
            if !take {
                return false;
            }
            accept(commands);
        }
        PopupKey::Escape => menu.close(),
        PopupKey::Char(c) => {
            let commits = config.accept_on_commit_character
                && menu
                    .active_entry()
                    .is_some_and(|e| e.commit_characters.contains(&c));
            if commits {
                accept(commands);
            }
            return false;
        }
    }
    true
}

/// Offer `key` to `editor`'s code actions popup. Returns `true` when the
/// popup took it: `Up` / `Down` move the selection, wrapping; `Enter` and
/// `Tab` apply the selected action through [`ApplyCodeAction`]; `Escape`
/// closes the popup. Typed chars go on to the editor, whose caret move
/// closes it.
pub fn code_actions_popup_intercept(
    editor: Entity,
    key: PopupKey,
    popup: &mut Mut<'_, LspCodeActionsPopup>,
    commands: &mut Commands,
) -> bool {
    let len = popup.actions.len();
    if len == 0 {
        return false;
    }
    match key {
        PopupKey::Up => popup.selected_index = (popup.selected_index + len - 1) % len,
        PopupKey::Down => popup.selected_index = (popup.selected_index + 1) % len,
        PopupKey::Enter | PopupKey::Tab => commands.trigger(ApplyCodeAction {
            entity: editor,
            index: popup.selected_index,
        }),
        PopupKey::Escape => commands.trigger(DismissCodeActions { entity: editor }),
        PopupKey::Char(_) => return false,
    }
    true
}
