//! The [`RenameSymbol`] observer: asks the server whether the symbol at the
//! caret can be renamed, which opens the rename field.

use crate::commands::RenameSymbol;
use bevy::prelude::*;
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
