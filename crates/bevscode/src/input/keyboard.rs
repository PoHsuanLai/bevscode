//! (`lsp` feature) Per-event keyboard observer for what the editor itself
//! doesn't handle:
//! the LSP rename popup's text field, and noting typed characters so
//! completion can react once the editor has inserted them.
//!
//! Typing, bracket auto-close, auto-indent and the rest are the editor's
//! (`bevy_instanced_text_editor`'s apply loop and its `AutoEdits` rewrite).

use super::actions::{find_word_start, request_completion, update_completion_filter};
use crate::settings::LspConfig;
use crate::types::*;
use bevy::input::keyboard::Key;
use bevy::input::keyboard::{KeyCode, KeyboardInput};
use bevy::input_focus::FocusedInput;
use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;

/// True when any modifier key is held — used by the char observer to skip
/// shortcut keystrokes (Ctrl+C, Cmd+S, etc.), which are the editor's own
/// keys or the app's keymap, not typed characters.
fn modifier_held(keyboard: &ButtonInput<KeyCode>) -> bool {
    keyboard.pressed(KeyCode::ControlLeft)
        || keyboard.pressed(KeyCode::ControlRight)
        || keyboard.pressed(KeyCode::SuperLeft)
        || keyboard.pressed(KeyCode::SuperRight)
        || keyboard.pressed(KeyCode::AltLeft)
        || keyboard.pressed(KeyCode::AltRight)
}

type KeyboardLspQuery<'w, 's> = Query<
    'w,
    's,
    (
        Option<&'static bevy_lsp::LspDocument>,
        Option<&'static bevy_lsp::LspDocumentOf>,
        Option<&'static bevy_lsp::LspServerCapabilities>,
        Option<&'static mut crate::lsp_ui::state::LspRenamePopup>,
        Option<&'static mut crate::lsp_ui::state::RenameLifecycle>,
    ),
    With<CodeEditor>,
>;

/// Per-event observer for keyboard input dispatched to the focused editor.
///
/// `bevy_input_focus` already routed this event because the editor entity
/// is in `InputFocus`. We never manually compare to `input_focus.get()`.
pub fn on_focused_keyboard(
    trigger: On<FocusedInput<KeyboardInput>>,
    misc_query: Query<&crate::settings::Misc, With<CodeEditor>>,
    mut lsp_query: KeyboardLspQuery,
    mut lsp_requests: MessageWriter<bevy_lsp::LspRequest>,
    mut typed: ResMut<TypedChars>,
    mut rename_keys: ResMut<RenameOwnedKeys>,
    keyboard: Option<Res<ButtonInput<KeyCode>>>,
) {
    let no_keys = ButtonInput::<KeyCode>::default();
    let keyboard = keyboard.as_deref().unwrap_or(&no_keys);
    let entity = trigger.event().focused_entity;

    let Ok(misc) = misc_query.get(entity) else {
        return;
    };
    if misc.read_only {
        return;
    }
    let mut lsp_state = lsp_query.get_mut(entity).ok();

    let event = &trigger.event().input;
    if !event.state.is_pressed() {
        return;
    }

    // Rename modal eats input until dismissed.
    if let Some((
        ref lsp_document,
        ref document_of,
        ref capabilities,
        Some(ref mut rename_state),
        Some(ref mut rename_lifecycle),
    )) = lsp_state
    {
        if rename_state.is_visible() {
            // The editor queued this key too; `filter_focused_queue` drops it
            // even after the popup closes on it (Enter, Escape).
            rename_keys.0.push(entity);
            match &event.logical_key {
                Key::Character(text) => {
                    if let Some(new_name) = rename_state.new_name_mut() {
                        for c in text.chars() {
                            if !c.is_control() {
                                new_name.push(c);
                            }
                        }
                    }
                }
                Key::Space => {
                    if let Some(new_name) = rename_state.new_name_mut() {
                        new_name.push(' ');
                    }
                }
                Key::Backspace => {
                    if let Some(new_name) = rename_state.new_name_mut() {
                        new_name.pop();
                    }
                }
                Key::Enter => {
                    if rename_state.can_submit() {
                        if let (
                            crate::lsp_ui::state::LspRenamePopup::Editing {
                                position,
                                new_name,
                                ..
                            },
                            Some(doc),
                            Some(caps),
                        ) = (
                            &**rename_state,
                            lsp_document.as_deref(),
                            capabilities.as_deref(),
                        ) {
                            crate::lsp_ui::systems::execute_rename(
                                entity,
                                document_of.as_deref(),
                                caps,
                                &doc.uri,
                                *position,
                                new_name.clone(),
                                &mut lsp_requests,
                            );
                        }
                    }
                    rename_state.dismiss();
                    rename_lifecycle.dismiss();
                }
                Key::Escape => {
                    rename_state.dismiss();
                    rename_lifecycle.dismiss();
                }
                _ => {}
            }
            return;
        }
    }

    // Shortcut keystrokes (Ctrl+C, Cmd+S, …) are not typing; only plain
    // typing feeds completion.
    if modifier_held(keyboard) {
        return;
    }
    // The editor itself inserts the text (upstream's keyboard observer
    // queues it); completion reacts once it has landed, in
    // `complete_after_typing`.
    match &event.logical_key {
        Key::Character(text) => typed.0.extend(
            text.chars()
                .filter(|c| !c.is_control())
                .map(|c| (entity, c)),
        ),
        Key::Space => typed.0.push((entity, ' ')),
        _ => {}
    }
}

/// Editors whose rename popup took a key this frame: the key must not
/// also edit the text.
#[derive(Resource, Default)]
pub struct RenameOwnedKeys(pub(crate) Vec<Entity>);

/// Characters typed into an editor this frame, for completion to react to
/// after the editor applied them.
#[derive(Resource, Default)]
pub struct TypedChars(pub(crate) Vec<(Entity, char)>);

type CompleteAfterTypingQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static CursorState,
        &'static crate::text_view::InstancedText<RopeBuffer>,
        Option<&'static mut bevy_lsp::LspDocument>,
        Option<&'static bevy_lsp::LspDocumentOf>,
        Option<&'static bevy_lsp::LspServerCapabilities>,
        Option<&'static mut crate::lsp_ui::completion::LspCompletionPopup>,
        Option<&'static mut crate::lsp_ui::state::CompletionLifecycle>,
        Option<&'static bevy_tree_sitter::SyntaxTree>,
        &'static LspConfig,
        Option<&'static crate::settings::Suggest>,
    ),
    With<CodeEditor>,
>;

/// Request, refilter or dismiss completion for each typed char, against the
/// text the editor produced. Runs after the editor applied this frame's
/// commands.
pub fn complete_after_typing(
    mut typed: ResMut<TypedChars>,
    mut editors: CompleteAfterTypingQuery,
    mut lsp_requests: MessageWriter<bevy_lsp::LspRequest>,
    mut commands: Commands,
) {
    for (entity, c) in std::mem::take(&mut typed.0) {
        let Ok((
            cursor,
            buffer,
            mut lsp_document,
            document_of,
            capabilities,
            completion_state,
            completion_lifecycle,
            syntax_tree,
            lsp,
            suggest,
        )) = editors.get_mut(entity)
        else {
            continue;
        };
        let (Some(capabilities), Some(mut completion_state), Some(mut completion_lifecycle)) =
            (capabilities, completion_state, completion_lifecycle)
        else {
            continue;
        };
        let mut utf8 = [0; 4];
        let typed_str: &str = c.encode_utf8(&mut utf8);
        if capabilities
            .signature_help_triggers()
            .iter()
            .any(|t| t == typed_str)
        {
            commands.trigger(crate::input::commands::RequestSignatureHelp {
                entity,
                char_index: cursor.position.0,
            });
        }
        if c == ' ' {
            completion_state.dismiss();
            completion_lifecycle.dismiss();
            continue;
        }
        typed_char_completion(
            c,
            entity,
            cursor,
            buffer,
            &mut InsertCharLspCtx {
                lsp,
                document_of,
                capabilities,
                completion_state: &mut completion_state,
                completion_lifecycle: &mut completion_lifecycle,
                lsp_document: lsp_document.as_deref_mut(),
                syntax_tree,
                lsp_requests: &mut lsp_requests,
                suggest,
            },
        );
    }
}

struct InsertCharLspCtx<'a, 'w> {
    lsp: &'a LspConfig,
    document_of: Option<&'a bevy_lsp::LspDocumentOf>,
    capabilities: &'a bevy_lsp::LspServerCapabilities,
    completion_state: &'a mut crate::lsp_ui::completion::LspCompletionPopup,
    completion_lifecycle: &'a mut crate::lsp_ui::state::CompletionLifecycle,
    lsp_document: Option<&'a mut bevy_lsp::LspDocument>,
    syntax_tree: Option<&'a bevy_tree_sitter::SyntaxTree>,
    lsp_requests: &'a mut MessageWriter<'w, bevy_lsp::LspRequest>,
    suggest: Option<&'a crate::settings::Suggest>,
}

fn typed_char_completion(
    c: char,
    entity: Entity,
    cursor: &CursorState,
    buffer: &crate::text_view::InstancedText<RopeBuffer>,
    ctx: &mut InsertCharLspCtx<'_, '_>,
) {
    let InsertCharLspCtx {
        lsp,
        document_of,
        capabilities,
        completion_state,
        completion_lifecycle,
        lsp_document,
        syntax_tree,
        lsp_requests,
        suggest,
    } = ctx;
    {
        if lsp.completion.enabled {
            let cursor_pos = cursor.position.0;

            let context = match syntax_tree.and_then(|st| st.tree.as_ref()) {
                Some(tree) => {
                    let byte = buffer.char_to_byte(cursor_pos);
                    crate::plugin::syntax_highlighting::syntax_context(tree, byte)
                }
                _ => crate::plugin::syntax_highlighting::SyntaxContext::Other,
            };
            let quick = suggest.map(|s| s.quick_suggestions).unwrap_or_default();
            let context_allows = match context {
                crate::plugin::syntax_highlighting::SyntaxContext::Other => {
                    !matches!(quick.other, crate::settings::QuickSuggestion::Off)
                }
                crate::plugin::syntax_highlighting::SyntaxContext::Comment => {
                    !matches!(quick.comments, crate::settings::QuickSuggestion::Off)
                }
                crate::plugin::syntax_highlighting::SyntaxContext::String => {
                    !matches!(quick.strings, crate::settings::QuickSuggestion::Off)
                }
            };
            let in_completion_context = context_allows;
            let on_triggers_allowed = suggest.is_none_or(|s| s.on_trigger_characters);

            let server_triggers = capabilities.completion_triggers();
            let triggers: &[String] = if !server_triggers.is_empty() {
                server_triggers
            } else {
                &lsp.completion.trigger_characters
            };

            let mut is_trigger = false;
            if on_triggers_allowed {
                for trigger in triggers {
                    if trigger.len() == 1 {
                        if c.to_string() == *trigger {
                            is_trigger = true;
                            break;
                        }
                    } else if cursor_pos >= trigger.len() {
                        let start = cursor_pos - trigger.len();
                        let recent_text: String = buffer.slice(start..cursor_pos).chars().collect();
                        if recent_text == *trigger {
                            is_trigger = true;
                            break;
                        }
                    }
                }
            }

            if is_trigger && in_completion_context {
                completion_state.dismiss();
                completion_lifecycle.dismiss();
                request_completion(
                    entity,
                    *document_of,
                    Some(*capabilities),
                    cursor,
                    buffer.rope(),
                    completion_state,
                    completion_lifecycle,
                    lsp_document.as_deref(),
                    lsp_requests,
                );
            } else if (c.is_alphanumeric() || c == '_') && in_completion_context {
                if completion_state.visible {
                    update_completion_filter(cursor, buffer.rope(), completion_state);
                } else {
                    let word_start = find_word_start(buffer.rope(), cursor.position.0);
                    let word_len = cursor.position.0 - word_start;
                    if word_len >= lsp.completion.min_word_length {
                        completion_state.start_char_index = word_start;
                        request_completion(
                            entity,
                            *document_of,
                            Some(*capabilities),
                            cursor,
                            buffer.rope(),
                            completion_state,
                            completion_lifecycle,
                            lsp_document.as_deref(),
                            lsp_requests,
                        );
                    }
                }
            } else if completion_state.visible {
                completion_state.dismiss();
                completion_lifecycle.dismiss();
            }
        }
    }
}
