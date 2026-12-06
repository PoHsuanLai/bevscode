//! Navigation: definition / references responses, navigate + multi-location events.

use bevy::ecs::query::QueryData;
use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;
use lsp_types::*;

use crate::text_view::InstancedText;
use crate::types::{CodeEditor, CursorState};

use bevy_lsp::{
    lsp_position_to_rope_char, LspDefinitionResponse, LspDocument, LspReferencesResponse,
    LspServerCapabilities, PositionEncoding,
};

/// Message emitted when navigation to a different file is requested.
#[derive(bevy::prelude::Message, Clone, Debug)]
pub struct NavigateToFile {
    pub uri: Url,
    pub line: usize,
    /// Column in LSP code units of [`Self::encoding`], not a char index. The target
    /// document may not be loaded yet, so convert once its text is available (for
    /// example with [`bevy_lsp::lsp_position_to_rope_char`]).
    pub character: usize,
    /// Position encoding negotiated with the server that produced this location.
    pub encoding: PositionEncoding,
}

/// Message emitted when there are multiple definition/reference locations.
#[derive(bevy::prelude::Message, Clone, Debug)]
pub struct MultipleLocations {
    pub locations: Vec<Location>,
    pub location_type: LocationType,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocationType {
    Definition,
    References,
}

#[derive(QueryData)]
#[query_data(mutable)]
pub struct DefinitionResponseRow {
    cursor_state: &'static mut CursorState,
    buffer: &'static InstancedText<RopeBuffer>,
    lsp_document: Option<&'static LspDocument>,
    capabilities: Option<&'static LspServerCapabilities>,
}

pub fn on_lsp_definition(
    trigger: On<LspDefinitionResponse>,
    mut q: Query<DefinitionResponseRow, With<CodeEditor>>,
    mut navigate_events: MessageWriter<NavigateToFile>,
    mut multi_location_events: MessageWriter<MultipleLocations>,
) {
    let ev = trigger.event();
    let Ok(row) = q.get_mut(ev.entity) else {
        return;
    };
    let DefinitionResponseRowItem {
        mut cursor_state,
        buffer,
        lsp_document,
        capabilities,
    } = row;
    if ev.locations.is_empty() {
        return;
    }

    #[cfg(debug_assertions)]
    debug!("[LSP] Definition: {} location(s)", ev.locations.len());

    if ev.locations.len() > 1 {
        multi_location_events.write(MultipleLocations {
            locations: ev.locations.clone(),
            location_type: LocationType::Definition,
        });
    }

    let location = &ev.locations[0];
    let current_uri = lsp_document.map(|d| &d.uri);
    let is_same_file = current_uri.is_some_and(|uri| uri == &location.uri);
    let encoding = capabilities
        .map(LspServerCapabilities::position_encoding)
        .unwrap_or(PositionEncoding::Utf16);

    if is_same_file {
        cursor_state.position.0 =
            lsp_position_to_rope_char(buffer.rope(), location.range.start, encoding).get();
    } else {
        navigate_events.write(NavigateToFile {
            uri: location.uri.clone(),
            line: location.range.start.line as usize,
            character: location.range.start.character as usize,
            encoding,
        });
    }
}

pub fn on_lsp_references(
    trigger: On<LspReferencesResponse>,
    editors: Query<Entity, With<CodeEditor>>,
    mut multi_location_events: MessageWriter<MultipleLocations>,
) {
    let ev = trigger.event();
    if editors.get(ev.entity).is_err() {
        return;
    }
    #[cfg(debug_assertions)]
    debug!("[LSP] References: {} location(s)", ev.locations.len());
    if !ev.locations.is_empty() {
        multi_location_events.write(MultipleLocations {
            locations: ev.locations.clone(),
            location_type: LocationType::References,
        });
    }
}
