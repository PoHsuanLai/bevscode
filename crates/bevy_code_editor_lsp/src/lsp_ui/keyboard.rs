//! Per-event keyboard observer noting typed characters, so completion can
//! react once the editor has inserted them. (The rename popup's field is
//! a `TextInput` with focus of its own: `lsp_ui::rename`.)
//!
//! Typing, bracket auto-close, auto-indent and the rest are the editor's
//! (`bevy_instanced_text_editor`'s apply loop and its `AutoEdits` rewrite).

use crate::settings::LspConfig;
use bevy::input::keyboard::Key;
use bevy::input::keyboard::{KeyCode, KeyboardInput};
use bevy::input_focus::FocusedInput;
use bevy::prelude::*;
use bevy_code_editor::types::*;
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

type RenamePopups<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut crate::lsp_ui::state::LspRenamePopup,
        &'static mut crate::lsp_ui::state::RenameLifecycle,
    ),
>;

/// Per-event observer for keyboard input dispatched to the focused editor.
///
/// `bevy_input_focus` already routed this event because the editor entity
/// is in `InputFocus`. We never manually compare to `input_focus.get()`.
pub fn on_focused_keyboard(
    trigger: On<FocusedInput<KeyboardInput>>,
    misc_query: Query<&bevy_code_editor::settings::Misc, With<CodeEditor>>,
    mut renames: RenamePopups,
    mut typed: ResMut<TypedChars>,
    keyboard: Option<Res<ButtonInput<KeyCode>>>,
) {
    let no_keys = ButtonInput::<KeyCode>::default();
    let keyboard = keyboard.as_deref().unwrap_or(&no_keys);
    // Keys bubbling up from a field in a popup aren't the editor's typing.
    if trigger.original_event_target() != trigger.event_target() {
        return;
    }
    let entity = trigger.event().focused_entity;

    let Ok(misc) = misc_query.get(entity) else {
        return;
    };
    if misc.read_only {
        return;
    }
    let event = &trigger.event().input;
    if !event.state.is_pressed() {
        return;
    }
    // Escape in the editor itself closes a rename popup the host drew no
    // field for (the popup keeps the editor's keys from it, and there'd be
    // no other way out).
    if event.logical_key == Key::Escape {
        if let Ok((mut popup, mut lifecycle)) = renames.get_mut(entity) {
            if popup.is_visible() {
                popup.dismiss();
                lifecycle.dismiss();
            }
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

/// Characters typed into an editor this frame, for completion to react to
/// after the editor applied them.
#[derive(Resource, Default)]
pub struct TypedChars(pub(crate) Vec<(Entity, char)>);

/// Signature help to ask for, for a trigger character typed this frame:
/// the editor and the caret. Asked for once the edits went out
/// ([`request_signature_help_after_typing`]).
#[derive(Resource, Default)]
pub struct SignatureTriggers(pub(crate) Vec<(Entity, usize)>);

/// Ask for the signature help [`complete_after_typing`] noted. Runs after
/// the editor emitted this frame's edits (`EditorSystems::Emit`), so the
/// edits are in the document's change batch and go out first: asked for
/// earlier, the request reached the server before the `(` it's about, and
/// the server had nothing to show.
pub fn request_signature_help_after_typing(
    mut triggers: ResMut<SignatureTriggers>,
    mut commands: Commands,
) {
    for (entity, char_index) in triggers.0.drain(..) {
        commands.trigger(crate::commands::RequestSignatureHelp { entity, char_index });
    }
}

type CompleteAfterTypingQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static CursorState,
        &'static bevy_code_editor::text_view::InstancedText<RopeBuffer>,
        Option<&'static bevy_lsp::LspServerCapabilities>,
        Option<&'static bevy_code_editor::completion::CompletionMenu>,
        Option<&'static bevy_tree_sitter::SyntaxTree>,
        &'static LspConfig,
        Option<&'static crate::settings::Suggest>,
    ),
    With<CodeEditor>,
>;

/// Open completion or signature help for the chars typed this frame,
/// against the text the editor produced: completion after a trigger
/// character, or once the typed word is long enough. The open menu follows
/// the typing itself (`completion::follow_completion_query`).
pub fn complete_after_typing(
    mut typed: ResMut<TypedChars>,
    mut signature_triggers: ResMut<SignatureTriggers>,
    editors: CompleteAfterTypingQuery,
    mut commands: Commands,
) {
    let mut opened = Vec::new();
    for (entity, c) in std::mem::take(&mut typed.0) {
        let Ok((cursor, buffer, capabilities, menu, syntax_tree, lsp, suggest)) =
            editors.get(entity)
        else {
            continue;
        };
        let mut utf8 = [0; 4];
        let typed_str: &str = c.encode_utf8(&mut utf8);
        if let Some(capabilities) = capabilities {
            if capabilities
                .signature_help_triggers()
                .iter()
                .any(|t| t == typed_str)
            {
                signature_triggers.0.push((entity, cursor.position.0));
            }
        }
        let Some(menu) = menu else {
            continue;
        };
        if !lsp.completion.enabled || opened.contains(&entity) {
            continue;
        }
        if opens_completion(
            c,
            cursor,
            buffer,
            capabilities,
            menu,
            syntax_tree,
            lsp,
            suggest,
        ) {
            opened.push(entity);
            commands.trigger(bevy_code_editor::input::commands::RequestCompletion { entity });
        }
    }
}

/// Whether typing `c` (already in `buffer`, before the caret) opens
/// completion.
#[allow(clippy::too_many_arguments)]
fn opens_completion(
    c: char,
    cursor: &CursorState,
    buffer: &bevy_code_editor::text_view::InstancedText<RopeBuffer>,
    capabilities: Option<&bevy_lsp::LspServerCapabilities>,
    menu: &bevy_code_editor::completion::CompletionMenu,
    syntax_tree: Option<&bevy_tree_sitter::SyntaxTree>,
    lsp: &LspConfig,
    suggest: Option<&crate::settings::Suggest>,
) -> bool {
    use crate::settings::QuickSuggestion;
    use bevy_code_editor::plugin::syntax_highlighting::{syntax_context, SyntaxContext};

    let caret = cursor.position.0.min(buffer.len_chars());
    let context = match syntax_tree.and_then(|st| st.tree()) {
        Some(tree) => syntax_context(tree, buffer.char_to_byte(caret)),
        None => SyntaxContext::Other,
    };
    let quick = suggest.map(|s| s.quick_suggestions).unwrap_or_default();
    let allowed = match context {
        SyntaxContext::Other => quick.other,
        SyntaxContext::Comment => quick.comments,
        SyntaxContext::String => quick.strings,
    } != QuickSuggestion::Off;
    if !allowed {
        return false;
    }

    let server_triggers = capabilities.map_or(&[][..], |c| c.completion_triggers());
    let triggers: &[String] = if server_triggers.is_empty() {
        &lsp.completion.trigger_characters
    } else {
        server_triggers
    };
    let is_trigger = suggest.is_none_or(|s| s.on_trigger_characters)
        && triggers.iter().any(|trigger| {
            let len = trigger.chars().count();
            caret >= len && buffer.slice(caret - len..caret) == trigger.as_str()
        });
    if is_trigger {
        return true;
    }
    if menu.is_open() || !bevy_code_editor::completion::is_word_char(c) {
        return false;
    }
    let word_start = bevy_code_editor::completion::word_start(buffer, caret);
    caret - word_start >= lsp.completion.min_word_length
}
