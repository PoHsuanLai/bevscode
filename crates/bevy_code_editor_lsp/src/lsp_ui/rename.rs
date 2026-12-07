//! The [`RenameSymbol`] observer: asks the server whether the symbol at the
//! caret can be renamed, which opens the rename field; and the field's
//! observers ([`RenameField`]).

use crate::commands::RenameSymbol;
use crate::lsp_ui::state::{LspRenamePopup, RenameField, RenameLifecycle};
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input_focus::{FocusCause, FocusLost, FocusedInput, InputFocus};
use bevy::prelude::*;
use bevy::text::{EditableText, TextEdit};
use bevy_code_editor::types::*;
use bevy_instanced_text_editor::RopeBuffer;
use bevy_lsp::{CharOffset, LspDocument, LspDocumentOf, LspRequest, LspServerCapabilities};

type RenameLspQuery<'w, 's> = Query<
    'w,
    's,
    (
        Option<&'static LspDocument>,
        Option<&'static LspDocumentOf>,
        &'static LspServerCapabilities,
        &'static mut crate::lsp_ui::state::LspRenamePopup,
        &'static mut crate::lsp_ui::state::RenameLifecycle,
    ),
    With<CodeEditor>,
>;

pub fn on_rename_symbol(
    trigger: On<RenameSymbol>,
    editor_query: Query<
        (
            &CursorState,
            &bevy_code_editor::text_view::InstancedText<RopeBuffer>,
            &bevy_code_editor::settings::Misc,
        ),
        With<CodeEditor>,
    >,
    mut lsp_query: RenameLspQuery,
    mut lsp_requests: MessageWriter<LspRequest>,
) {
    let entity = trigger.event().entity;
    let Ok((cursor, buffer, misc)) = editor_query.get(entity) else {
        return;
    };
    if misc.read_only {
        return;
    }
    let Ok((lsp_document, document_of, capabilities, mut rename_state, mut rename_lifecycle)) =
        lsp_query.get_mut(entity)
    else {
        return;
    };
    if !capabilities.supports_rename() {
        return;
    }
    let Some(doc) = lsp_document else {
        return;
    };
    let position = bevy_lsp::rope_char_to_lsp_position(
        buffer.rope(),
        CharOffset(cursor.position.0),
        capabilities.position_encoding(),
    );
    rename_state.start_prepare(position);
    crate::lsp_ui::systems::request_prepare_rename(
        entity,
        document_of,
        capabilities,
        &doc.uri,
        position,
        &mut rename_lifecycle,
        &mut lsp_requests,
    );
}

/// A rename field takes focus as it appears, with the name selected.
pub fn on_rename_field_added(
    added: On<Add<RenameField>>,
    mut texts: Query<&mut EditableText>,
    mut focus: ResMut<InputFocus>,
) {
    if let Ok(mut text) = texts.get_mut(added.entity) {
        text.queue_edit(TextEdit::SelectAll);
    }
    focus.set(added.entity, FocusCause::Navigated);
}

type RenameFieldEditor<'a> = (
    &'a mut LspRenamePopup,
    &'a mut RenameLifecycle,
    Option<&'a LspDocument>,
    Option<&'a LspDocumentOf>,
    Option<&'a LspServerCapabilities>,
);

/// Enter renames to the field's text (unless it's empty or unchanged);
/// Enter and Escape close the popup and give focus back to the editor.
pub fn on_rename_field_key(
    mut input: On<FocusedInput<KeyboardInput>>,
    fields: Query<(&RenameField, &EditableText)>,
    mut editors: Query<RenameFieldEditor, With<CodeEditor>>,
    mut lsp_requests: MessageWriter<LspRequest>,
    mut commands: Commands,
) {
    // Only the key aimed at the field, not one bubbling up past it.
    if input.original_event_target() != input.event_target() {
        return;
    }
    let Ok((field, text)) = fields.get(input.event().focused_entity) else {
        return;
    };
    let key = &input.event().input;
    if !key.state.is_pressed() || !matches!(key.logical_key, Key::Enter | Key::Escape) {
        return;
    }
    let enter = key.logical_key == Key::Enter;
    input.propagate(false);
    let Ok((mut popup, mut lifecycle, document, document_of, capabilities)) =
        editors.get_mut(field.editor)
    else {
        return;
    };
    if enter {
        if let Some(new_name) = popup.new_name_mut() {
            *new_name = text.value().to_string();
        }
        if let (
            true,
            LspRenamePopup::Editing {
                position, new_name, ..
            },
            Some(document),
            Some(capabilities),
        ) = (popup.can_submit(), &*popup, document, capabilities)
        {
            crate::lsp_ui::systems::execute_rename(
                field.editor,
                document_of,
                capabilities,
                &document.uri,
                *position,
                new_name.clone(),
                &mut lsp_requests,
            );
        }
    }
    popup.dismiss();
    lifecycle.dismiss();
    bevy_code_editor::input::focus_after_input(&mut commands, field.editor);
}

/// Clicking away from the field cancels the rename, as in VS Code.
pub fn on_rename_field_blur(
    lost: On<FocusLost>,
    fields: Query<&RenameField>,
    mut editors: Query<(&mut LspRenamePopup, &mut RenameLifecycle)>,
) {
    let Ok(field) = fields.get(lost.event_target()) else {
        return;
    };
    if let Ok((mut popup, mut lifecycle)) = editors.get_mut(field.editor) {
        if popup.is_visible() {
            popup.dismiss();
            lifecycle.dismiss();
        }
    }
}
