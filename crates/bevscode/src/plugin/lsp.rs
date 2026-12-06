//! Editor-side LSP adapter plugin.
//!
//! Bridges editor events to LSP requests, drains responses into per-editor
//! state, and materializes semantic data components for host renderers.

use bevy::prelude::*;

use crate::lsp_ui::completion::LspCompletionPopup;
use crate::lsp_ui::event_listeners::{
    advance_tabstop_session, dismiss_completion_on_cursor_move, drive_completion_resolve,
    end_tabstop_session_on_cursor_leave, listen_text_edit_events, on_apply_completion,
    on_dismiss_completion, on_request_hover, on_request_signature_help, tick_lsp_debounce_timers,
};
use crate::lsp_ui::inlay_splice::splice_inlays_into_line_styles;
use crate::lsp_ui::sync::{
    sync_code_actions_popup, sync_completion_popup, sync_document_highlights, sync_hover_popup,
    sync_inlay_hints, sync_rename_input, sync_signature_help_popup,
};
use crate::lsp_ui::systems::{
    clear_stale_diagnostics_on_edit, handle_lsp_diagnostics, on_lsp_code_actions,
    on_lsp_completion, on_lsp_definition, on_lsp_document_highlights, on_lsp_format, on_lsp_hover,
    on_lsp_init_failed, on_lsp_initialized, on_lsp_inlay_hints, on_lsp_prepare_rename,
    on_lsp_references, on_lsp_rename, on_lsp_request_failed, on_lsp_resolved_completion,
    on_lsp_server_crashed, on_lsp_server_shutdown, on_lsp_signature_help,
    request_document_highlights, request_inlay_hints, sync_lsp_document,
};
use crate::settings::LspConfig;
use crate::types::CodeEditor;

#[derive(Default)]
pub struct EditorLspPlugin;

impl EditorLspPlugin {
    pub fn new() -> Self {
        Self
    }
}

impl Plugin for EditorLspPlugin {
    fn build(&self, app: &mut App) {
        app.register_type::<crate::settings::LspConfig>()
            .register_type::<crate::settings::Suggest>();

        app.add_observer(on_request_hover)
            .add_observer(on_request_signature_help)
            .add_observer(on_apply_completion)
            .add_observer(on_dismiss_completion);

        app.init_resource::<crate::lsp_ui::components::InlineDecorationsTheme>();

        app.add_observer(crate::lsp_ui::session::init_lsp_components_on_document_of)
            .add_observer(crate::lsp_ui::session::close_document_on_detach)
            .add_observer(crate::lsp_ui::session::on_document_saved)
            .add_observer(crate::lsp_ui::workspace_edit::on_lsp_apply_edit);
        {
            use crate::lsp_ui::server_requests::*;
            app.add_observer(on_lsp_configuration)
                .add_observer(on_lsp_register_capability)
                .add_observer(on_lsp_unregister_capability)
                .add_observer(on_lsp_work_done_progress_create)
                .add_observer(on_lsp_workspace_folders)
                .add_observer(on_lsp_inlay_hint_refresh);
        }
        app.register_type::<crate::lsp_ui::DocumentSaved>();
        app.add_systems(
            Update,
            crate::lsp_ui::session::sync_capabilities_from_service
                .after(bevy_lsp::LspSystems::DrainResponses)
                .before(crate::plugin::InputSet),
        );
        app.add_observer(on_lsp_initialized)
            .add_observer(on_lsp_init_failed)
            .add_observer(on_lsp_request_failed)
            .add_observer(on_lsp_completion)
            .add_observer(on_lsp_resolved_completion)
            .add_observer(on_lsp_hover)
            .add_observer(on_lsp_definition)
            .add_observer(on_lsp_references)
            .add_observer(on_lsp_format)
            .add_observer(on_lsp_signature_help)
            .add_observer(on_lsp_code_actions)
            .add_observer(on_lsp_inlay_hints)
            .add_observer(on_lsp_document_highlights)
            .add_observer(on_lsp_prepare_rename)
            .add_observer(on_lsp_rename)
            .add_observer(on_lsp_server_shutdown)
            .add_observer(on_lsp_server_crashed);

        app.add_systems(
            Update,
            (clear_stale_diagnostics_on_edit, handle_lsp_diagnostics)
                .chain()
                .after(bevy_lsp::LspSystems::DrainResponses),
        );
        app.add_systems(
            Update,
            (
                sync_lsp_document,
                request_inlay_hints,
                request_document_highlights,
                tick_lsp_debounce_timers,
            )
                .before(bevy_lsp::LspSystems::FlushDocumentChanges),
        );
        app.add_systems(
            Update,
            crate::lsp_ui::session::send_pending_did_save
                .after(bevy_lsp::LspSystems::FlushDocumentChanges)
                .before(bevy_lsp::LspSystems::DispatchRequests),
        );

        app.add_systems(
            Update,
            (
                sync_completion_popup,
                sync_hover_popup,
                sync_signature_help_popup,
                sync_code_actions_popup,
                sync_rename_input,
                sync_inlay_hints,
                sync_document_highlights,
            ),
        );

        app.add_systems(
            Update,
            splice_inlays_into_line_styles
                .after(crate::display_map::plugin::produce_line_styles)
                .in_set(crate::display_map::plugin::LayoutSyncSet),
        );

        app.add_systems(
            Update,
            (
                dismiss_completion_on_cursor_move,
                drive_completion_resolve,
                sync_completion_settings,
                end_tabstop_session_on_cursor_leave,
            ),
        );

        app.add_observer(listen_text_edit_events);
        app.add_systems(
            PostUpdate,
            // After the queue filter: with the completion popup open, Tab and
            // Escape are the popup's first.
            advance_tabstop_session
                .in_set(crate::input::queue_filter::QueueFilterSet)
                .after(crate::input::queue_filter::filter_focused_queue),
        );
    }

    fn finish(&self, app: &mut App) {
        crate::plugin::require_plugin::<bevy_lsp::LspPlugin>(
            app,
            "EditorLspPlugin",
            "`bevy_lsp::LspPlugin`",
        );
    }
}

fn sync_completion_settings(
    mut query: Query<(&LspConfig, &mut LspCompletionPopup), With<CodeEditor>>,
) {
    for (settings, mut popup) in &mut query {
        let target = settings.completion.words_mode;
        if popup.words_mode != target {
            popup.words_mode = target;
        }
    }
}
