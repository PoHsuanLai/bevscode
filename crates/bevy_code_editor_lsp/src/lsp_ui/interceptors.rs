//! Keys an open completion menu or code actions popup takes from the
//! editor.
//!
//! [`filter_popup_keys`] offers each queued key, before the editor's own
//! queue filter; when a popup takes it, the command the editor queued for
//! it is dropped. Accepting goes through [`ApplyCompletion`], the same path a click
//! takes.

use bevy::prelude::*;
use bevy::text::TextEdit;
use bevy_instanced_text_editor::{CodeEdit, CodeEditQueue, TextEditQueue};

use bevy_code_editor::input::queue_filter::EscapePressed;

use crate::commands::{ApplyCodeAction, DismissCodeActions};
use crate::lsp_ui::state::LspCodeActionsPopup;
use crate::settings::{AcceptSuggestionOnEnter, LspConfig, Suggest, TabCompletion};
use bevy_code_editor::completion::{CompletionKind, CompletionMenu};
use bevy_code_editor::input::commands::ApplyCompletion;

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

/// Present while something draws the LSP popups from their state on the
/// editor (bevscode's styled layer, or the host's own views). Only then do
/// the popups take keys: a shown completion menu or code actions list takes
/// Up, Down, Enter, Tab and Escape, signature help takes Escape, and the
/// rename field takes typing. Without it the state still fills, but keys
/// reach the editor as if no popup were open (a popup nobody can see
/// mustn't swallow Enter).
#[derive(Resource, Default, Debug, Clone, Copy, Reflect)]
#[reflect(Resource, Default, Debug)]
pub struct LspPopupsPresented;

/// Keep [`ModalOpen`](bevy_code_editor::types::ModalOpen) on editors whose rename
/// field is shown, so the editor drops its keys while it is. Runs in
/// `PreUpdate`, for the commands of the frame, and again just before the
/// queue filters, for a field opened or closed during the frame.
pub fn sync_rename_modal(
    editors: Query<
        (
            Entity,
            &crate::lsp_ui::state::LspRenamePopup,
            Has<bevy_code_editor::types::ModalOpen>,
        ),
        Changed<crate::lsp_ui::state::LspRenamePopup>,
    >,
    mut commands: Commands,
) {
    for (entity, rename, modal) in &editors {
        match (rename.is_visible(), modal) {
            (true, false) => {
                commands
                    .entity(entity)
                    .insert(bevy_code_editor::types::ModalOpen);
            }
            (false, true) => {
                commands
                    .entity(entity)
                    .remove::<bevy_code_editor::types::ModalOpen>();
            }
            _ => {}
        }
    }
}

type PopupKeysQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut TextEditQueue,
        &'static mut CodeEditQueue,
        Option<&'static mut CompletionMenu>,
        &'static LspConfig,
        Option<&'static Suggest>,
        Option<&'static mut LspCodeActionsPopup>,
        Option<(
            &'static mut crate::lsp_ui::state::LspSignatureHelpPopup,
            &'static mut crate::lsp_ui::state::SignatureLifecycle,
        )>,
        Has<bevy_code_editor::types::ModalOpen>,
    ),
    With<bevy_code_editor::types::CodeEditor>,
>;

/// Let the focused editor's popups take their keys from its queue before
/// the editor's own filter (`input::queue_filter`) runs:
/// - the keys the rename field typed into are dropped;
/// - a shown code actions popup takes Up, Down, Enter, Tab and Escape;
/// - a shown completion menu takes Up, Down, Enter, Tab and Escape, and a
///   typed commit character accepts its selected entry;
/// - shown signature help closes on Escape (which also cancels one still
///   waiting for its first answer).
///
/// A taken Escape is marked on [`EscapePressed`], so go-to-line stays open.
#[allow(clippy::too_many_arguments)]
pub fn filter_popup_keys(
    input_focus: Res<bevy::input_focus::InputFocus>,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    mut editors: PopupKeysQuery,
    mut rename_keys: ResMut<crate::lsp_ui::keyboard::RenameOwnedKeys>,
    mut escapes: ResMut<EscapePressed>,
    mut commands: Commands,
) {
    for entity in rename_keys.0.drain(..) {
        if let Ok((mut text, mut code, ..)) = editors.get_mut(entity) {
            text.clear();
            code.retain(|_| false);
        }
    }
    let Some(focused) = input_focus.get() else {
        return;
    };
    let Ok((
        mut queue,
        mut code_queue,
        mut menu,
        lsp_settings,
        suggest,
        mut actions,
        mut signature,
        modal,
    )) = editors.get_mut(focused)
    else {
        return;
    };
    if modal {
        return;
    }

    // Offers `key` to the shown popups, the code actions list first, then
    // the completion menu, then (Escape only) signature help.
    let mut popup_takes = |key: PopupKey| {
        if let Some(actions) = actions.as_mut() {
            if code_actions_popup_intercept(focused, key, actions, &mut commands) {
                return true;
            }
        }
        if let Some(menu) = menu.as_mut() {
            let config = CompletionPopupConfig::new(lsp_settings, suggest);
            if completion_popup_intercept(focused, key, menu, &config, &mut commands) {
                return true;
            }
        }
        match signature.as_mut() {
            // Escape also cancels signature help still waiting for its
            // first answer, but only a shown popup takes the key.
            Some((popup, lifecycle))
                if key == PopupKey::Escape && (popup.is_visible() || popup.anchor.is_some()) =>
            {
                let shown = popup.is_visible();
                popup.dismiss();
                lifecycle.dismiss();
                shown
            }
            _ => false,
        }
    };

    let mut drop_collapse = escapes.pressed(focused) && popup_takes(PopupKey::Escape);
    if drop_collapse {
        escapes.take(focused);
    }

    // Ctrl+Alt+Up/Down (Cmd+Alt on macOS) add cursors; the caret motion the
    // editor also queues for them is not the popup's.
    let held = |codes: [KeyCode; 2]| keys.as_ref().is_some_and(|k| k.any_pressed(codes));
    let adding_cursors = held([KeyCode::AltLeft, KeyCode::AltRight])
        && held(if cfg!(target_os = "macos") {
            [KeyCode::SuperLeft, KeyCode::SuperRight]
        } else {
            [KeyCode::ControlLeft, KeyCode::ControlRight]
        });

    if !queue.is_empty() {
        let queued = queue.pending().to_vec();
        let mut kept = Vec::with_capacity(queued.len());
        for edit in queued {
            if drop_collapse && matches!(edit, TextEdit::CollapseSelection) {
                drop_collapse = false;
                continue;
            }
            let key = match &edit {
                TextEdit::Up(false) if !adding_cursors => Some(PopupKey::Up),
                TextEdit::Down(false) if !adding_cursors => Some(PopupKey::Down),
                TextEdit::Insert(text) if text.as_str() == "\n" => Some(PopupKey::Enter),
                TextEdit::Insert(text) => {
                    let mut chars = text.chars();
                    match (chars.next(), chars.next()) {
                        (Some(c), None) => Some(PopupKey::Char(c)),
                        _ => None,
                    }
                }
                _ => None,
            };
            if key.is_some_and(&mut popup_takes) {
                continue;
            }
            kept.push(edit);
        }
        queue.clear();
        for edit in kept {
            queue.queue_edit(edit);
        }
    }

    if code_queue.pending().contains(&CodeEdit::Tab) {
        let queued = code_queue.pending().to_vec();
        code_queue.retain(|_| false);
        for edit in queued {
            if edit == CodeEdit::Tab && popup_takes(PopupKey::Tab) {
                continue;
            }
            code_queue.push(edit);
        }
    }
}
