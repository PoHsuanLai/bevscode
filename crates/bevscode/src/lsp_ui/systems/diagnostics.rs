//! Diagnostics: drain published diagnostics into per-editor [`DiagnosticMarker`] entities.

use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;
use lsp_types::*;

use crate::text_view::InstancedText;
use crate::types::CodeEditor;
use bevy_lsp::{LspDiagnosticsUpdated, LspDocument};

/// Diagnostic marker for rendering in an owning [`CodeEditor`].
#[derive(Component, Clone, Debug)]
pub struct DiagnosticMarker {
    /// Owning editor entity.
    pub editor: Entity,
    /// URI of the file this diagnostic belongs to.
    pub uri: Url,
    /// Diagnostic severity.
    pub severity: DiagnosticSeverity,
    /// Diagnostic message.
    pub message: String,
    /// Text range in the server's negotiated encoding.
    pub range: Range,
    /// The diagnostic as the server sent it, for code action requests.
    pub diagnostic: Diagnostic,
}

/// Replace [`DiagnosticMarker`] entities for the owning editor whenever the server
/// publishes a fresh diagnostic batch.
pub fn handle_lsp_diagnostics(
    mut commands: Commands,
    mut events: MessageReader<LspDiagnosticsUpdated>,
    diagnostics_q: Query<(Entity, &DiagnosticMarker)>,
    editors: Query<
        (
            &crate::settings::RenderSettings,
            &crate::settings::Misc,
            Option<&LspDocument>,
        ),
        With<CodeEditor>,
    >,
) {
    for ev in events.read() {
        let Ok((render, misc, lsp_document)) = editors.get(ev.entity) else {
            debug!(
                "[LSP] handle_lsp_diagnostics: dropping event for entity={} (not a CodeEditor with RenderSettings+Misc); diag_count={}",
                ev.entity,
                ev.diagnostics.len(),
            );
            continue;
        };
        if let Some(doc) = lsp_document {
            if doc.uri != ev.uri {
                debug!(
                    "[LSP] handle_lsp_diagnostics: skipping entity={} (uri mismatch: ev.uri={} doc.uri={})",
                    ev.entity, ev.uri, doc.uri,
                );
                continue;
            }
            if let Some(v) = ev.version {
                if v < doc.version() {
                    debug!(
                        "[LSP] handle_lsp_diagnostics: dropping stale batch entity={} (ev.version={} < doc.version={})",
                        ev.entity,
                        v,
                        doc.version(),
                    );
                    continue;
                }
            }
        }
        let render_decorations = match render.render_validation_decorations {
            crate::settings::RenderValidationDecorations::Off => false,
            crate::settings::RenderValidationDecorations::On => true,
            crate::settings::RenderValidationDecorations::Editable => !misc.read_only,
        };
        for (entity, marker) in diagnostics_q.iter() {
            if marker.editor == ev.entity && marker.uri == ev.uri {
                commands
                    .entity(entity)
                    .queue_silenced(bevy::ecs::system::entity_command::despawn());
            }
        }
        if !render_decorations {
            continue;
        }
        for diagnostic in &ev.diagnostics {
            commands.spawn(DiagnosticMarker {
                editor: ev.entity,
                uri: ev.uri.clone(),
                severity: diagnostic.severity.unwrap_or(DiagnosticSeverity::HINT),
                message: diagnostic.message.clone(),
                range: diagnostic.range,
                diagnostic: diagnostic.clone(),
            });
        }
    }
}

type EditedDocumentsQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        Ref<'static, InstancedText<RopeBuffer>>,
        &'static LspDocument,
    ),
    With<CodeEditor>,
>;

/// Drop [`DiagnosticMarker`] entities owned by an edited editor.
pub fn clear_stale_diagnostics_on_edit(
    mut commands: Commands,
    diagnostics_q: Query<(Entity, &DiagnosticMarker)>,
    editors: EditedDocumentsQuery,
) {
    for (editor_entity, buffer, doc) in editors.iter() {
        if !buffer.is_changed() {
            continue;
        }
        for (entity, marker) in diagnostics_q.iter() {
            if marker.editor == editor_entity && marker.uri == doc.uri {
                commands
                    .entity(entity)
                    .queue_silenced(bevy::ecs::system::entity_command::despawn());
            }
        }
    }
}
