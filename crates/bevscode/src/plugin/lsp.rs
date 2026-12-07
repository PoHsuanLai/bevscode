//! Editor-side LSP adapter plugin.
//!
//! Bridges editor events to LSP requests, drains responses into per-editor
//! state, and materializes semantic data components for host renderers.

use bevy::prelude::*;

use crate::lsp_ui::event_listeners::{
    advance_tabstop_session, end_tabstop_session_on_cursor_leave, listen_text_edit_events,
    on_request_hover, on_request_signature_help, tick_lsp_debounce_timers,
};
use crate::lsp_ui::inlay_text::inlay_hints_to_virtual_text;
use crate::lsp_ui::sync::{sync_document_highlights, sync_inlay_hints};
use crate::lsp_ui::systems::{
    clear_stale_diagnostics_on_edit, handle_lsp_diagnostics, on_lsp_code_actions,
    on_lsp_definition, on_lsp_document_highlights, on_lsp_format, on_lsp_hover, on_lsp_init_failed,
    on_lsp_initialized, on_lsp_inlay_hints, on_lsp_prepare_rename, on_lsp_references,
    on_lsp_rename, on_lsp_request_failed, on_lsp_server_crashed, on_lsp_server_shutdown,
    on_lsp_signature_help, request_document_highlights, request_inlay_hints, sync_lsp_document,
};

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

        {
            use crate::lsp_ui::commands::*;
            app.add_observer(on_request_hover)
                .add_observer(on_request_signature_help)
                .add_observer(on_goto_definition)
                .add_observer(on_find_references)
                .add_observer(on_format_document)
                .add_observer(on_request_code_actions)
                .add_observer(on_apply_code_action)
                .add_observer(on_lsp_code_action_resolved)
                .add_observer(on_dismiss_code_actions)
                .add_observer(on_code_action_resolve_failed);
            app.add_systems(Update, close_lsp_popups_on_blur);
        }

        // Completion (any provider) and the keys the LSP parts take.
        app.init_resource::<crate::lsp_ui::keyboard::TypedChars>()
            .init_resource::<crate::lsp_ui::keyboard::RenameOwnedKeys>();
        app.add_systems(
            PostUpdate,
            (
                crate::lsp_ui::keyboard::complete_after_typing,
                crate::completion::follow_completion_query,
                crate::completion::start_snippet_tabstops,
            )
                .chain()
                .in_set(crate::input::queue_filter::AfterEditSet),
        );
        app.add_systems(Update, crate::completion::close_completion_on_blur);
        app.add_observer(crate::completion::on_request_completion)
            .add_observer(crate::completion::on_apply_completion)
            .add_observer(crate::completion::on_dismiss_completion)
            .add_observer(crate::lsp_ui::keyboard::on_focused_keyboard)
            .add_observer(crate::lsp_ui::rename::on_rename_symbol);
        app.register_type::<crate::completion::CompletionAccepted>()
            .register_type::<crate::completion::WordCompletion>()
            .register_type::<crate::completion::CompletionMenu>();
        // Popups take keys only while something draws them.
        let presented = resource_exists::<crate::lsp_ui::interceptors::LspPopupsPresented>;
        app.register_type::<crate::lsp_ui::interceptors::LspPopupsPresented>();
        app.add_systems(
            PreUpdate,
            crate::lsp_ui::interceptors::sync_rename_modal.run_if(presented),
        );
        app.add_systems(
            PostUpdate,
            (
                crate::lsp_ui::interceptors::sync_rename_modal,
                crate::lsp_ui::interceptors::filter_popup_keys,
            )
                .chain()
                .run_if(presented)
                .in_set(crate::input::queue_filter::QueueFilterSet)
                .before(crate::input::queue_filter::filter_focused_queue),
        );

        // Diagnostics drawn: glyph-margin markers and wavy underlines.
        app.add_systems(
            Update,
            crate::plugin::gutter_decorations::sync_lsp_glyph_markers
                .in_set(crate::plugin::ApplyStateSet),
        );
        app.add_systems(
            PostUpdate,
            crate::plugin::diagnostic_underlines::update_diagnostic_underlines
                .in_set(crate::display_map::DecorationSystems),
        );

        // Pointer: Ctrl+click definition, hover.
        {
            use crate::lsp_ui::pointer::*;
            app.add_observer(on_ctrl_click_goto_definition)
                .add_observer(on_pointer_move_for_hover)
                .add_observer(on_pointer_out_for_hover)
                .add_observer(dismiss_hover_on_press);
        }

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
        app.register_type::<crate::lsp_ui::DocumentSaved>()
            .register_type::<crate::lsp_ui::InlineDecorationsTheme>();
        app.add_systems(
            Update,
            crate::lsp_ui::session::sync_capabilities_from_service
                .after(bevy_lsp::LspSystems::DrainResponses)
                .before(crate::plugin::InputSet),
        );
        app.add_observer(on_lsp_initialized)
            .add_observer(on_lsp_init_failed)
            .add_observer(on_lsp_request_failed)
            .add_observer(crate::lsp_ui::completion::on_lsp_completion)
            .add_observer(crate::lsp_ui::completion::on_lsp_resolved_completion)
            .add_observer(crate::lsp_ui::completion::on_completion_accepted)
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
                crate::lsp_ui::completion::flush_changes_before_completion,
            )
                .before(bevy_lsp::LspSystems::FlushDocumentChanges),
        );
        // Requests that must follow the document's queued changes.
        app.add_systems(
            Update,
            (
                crate::lsp_ui::session::send_pending_did_save,
                crate::lsp_ui::completion::send_completion_requests,
                crate::lsp_ui::completion::resolve_selected_completion,
            )
                .after(bevy_lsp::LspSystems::FlushDocumentChanges)
                .before(bevy_lsp::LspSystems::DispatchRequests),
        );

        app.add_systems(
            Update,
            (
                sync_inlay_hints,
                sync_document_highlights,
                crate::lsp_ui::systems::tick_popup_dismiss::<crate::lsp_ui::state::LspHoverPopup>,
                crate::lsp_ui::systems::tick_popup_dismiss::<crate::completion::CompletionMenu>,
                crate::lsp_ui::systems::tick_popup_dismiss::<
                    crate::lsp_ui::state::LspSignatureHelpPopup,
                >,
                crate::lsp_ui::systems::tick_popup_dismiss::<
                    crate::lsp_ui::state::LspCodeActionsPopup,
                >,
                crate::lsp_ui::systems::tick_popup_dismiss::<crate::lsp_ui::state::LspRenamePopup>,
            ),
        );
        app.add_systems(
            PostUpdate,
            crate::lsp_ui::document_highlights_view::render_document_highlights
                .in_set(crate::plugin::RenderingSet),
        );

        app.add_systems(
            PostUpdate,
            inlay_hints_to_virtual_text.in_set(crate::display_map::DecorationSystems),
        );

        app.add_systems(Update, (end_tabstop_session_on_cursor_leave,));

        app.add_systems(
            PostUpdate,
            (
                crate::lsp_ui::completion::log_edits_for_completion,
                crate::lsp_ui::commands::dismiss_code_actions_on_move,
                crate::lsp_ui::event_listeners::follow_signature_help,
            )
                .in_set(crate::input::queue_filter::AfterEditSet),
        );
        app.add_observer(listen_text_edit_events);
        app.add_systems(
            PostUpdate,
            // After the queue filter: with the completion popup open, Tab and
            // Escape are the popup's first.
            advance_tabstop_session
                .in_set(crate::input::queue_filter::QueueFilterSet)
                .after(crate::input::queue_filter::filter_focused_queue)
                .after(crate::lsp_ui::interceptors::filter_popup_keys),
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
