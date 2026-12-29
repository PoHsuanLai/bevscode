//! Editor-side LSP adapter plugin.
//!
//! Bridges editor events to LSP requests, drains responses into per-editor
//! state, and materializes semantic data components for host renderers.

use bevy::prelude::*;
use bevy_lsp::LspServerCapabilities as Caps;

use crate::lsp_ui::event_listeners::{
    advance_tabstop_session, end_tabstop_session_on_cursor_leave, listen_text_edit_events,
    on_request_hover, on_request_signature_help, tick_lsp_debounce_timers,
};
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
        crate::commands::register(app);
        add_context_menu_entries(app);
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

        // The keys the LSP parts take, and the language server's side of
        // completion (the menu itself is bevy_code_editor's).
        app.init_resource::<crate::lsp_ui::keyboard::TypedChars>()
            .init_resource::<crate::lsp_ui::keyboard::SignatureTriggers>()
            // The keys read the menu's row count from it.
            .register_required_components::<
                bevy_code_editor::completion::CompletionMenu,
                crate::settings::LspConfig,
            >();
        app.add_systems(
            PostUpdate,
            (
                crate::lsp_ui::keyboard::complete_after_typing
                    .before(bevy_code_editor::completion::follow_completion_query),
                crate::lsp_ui::event_listeners::start_snippet_tabstops
                    .after(bevy_code_editor::completion::follow_completion_query),
            )
                .in_set(bevy_code_editor::input::queue_filter::AfterEditSet),
        );
        app.add_observer(crate::lsp_ui::keyboard::on_focused_keyboard)
            .add_observer(crate::lsp_ui::rename::on_rename_symbol)
            .add_observer(crate::lsp_ui::rename::on_rename_field_added)
            .add_observer(crate::lsp_ui::rename::on_rename_field_key)
            .add_observer(crate::lsp_ui::rename::on_rename_field_blur)
            .add_observer(
                bevy_code_editor::input::keep_field_keys::<crate::lsp_ui::state::RenameField>,
            )
            .add_observer(
                bevy_code_editor::input::refocus_editor_when_field_goes::<
                    crate::lsp_ui::state::RenameField,
                >,
            )
            .add_observer(crate::lsp_ui::hover_text::on_hover_text_focus)
            .add_observer(crate::lsp_ui::hover_text::on_hover_text_blur)
            .add_observer(crate::lsp_ui::hover_text::on_hover_text_removed)
            .add_observer(crate::lsp_ui::hover_text::on_hover_text_key)
            .add_observer(
                bevy_code_editor::input::keep_field_keys::<crate::lsp_ui::state::HoverText>,
            )
            .add_observer(
                bevy_code_editor::input::refocus_editor_when_field_goes::<
                    crate::lsp_ui::state::HoverText,
                >,
            );
        // Popups take keys only while something draws them.
        let presented = resource_exists::<crate::lsp_ui::interceptors::LspPopupsPresented>;
        app.register_type::<crate::lsp_ui::interceptors::LspPopupsPresented>()
            .register_type::<crate::lsp_ui::state::RenameField>()
            .register_type::<crate::lsp_ui::state::HoverText>();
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
                .in_set(bevy_code_editor::input::queue_filter::QueueFilterSet)
                .before(bevy_code_editor::input::queue_filter::FocusedQueueFilter),
        );

        // Pointer: Ctrl+click definition, hover.
        {
            use crate::lsp_ui::pointer::*;
            app.add_observer(on_ctrl_click_goto_definition)
                .add_observer(on_pointer_move_for_hover)
                .add_observer(on_pointer_out_for_hover)
                .add_observer(dismiss_hover_on_press)
                .add_systems(
                    PostUpdate,
                    close_hover_for_context_menu
                        .before(bevy_code_editor::context_menu::ContextMenuSystems::Entries),
                );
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
        app.register_type::<crate::lsp_ui::DocumentSaved>();
        app.add_systems(
            Update,
            crate::lsp_ui::session::sync_capabilities_from_service
                .after(bevy_lsp::LspSystems::DrainResponses)
                .before(bevy_code_editor::plugin::InputSet),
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
                crate::lsp_ui::systems::tick_popup_dismiss::<
                    bevy_code_editor::completion::CompletionMenu,
                >,
                crate::lsp_ui::systems::tick_popup_dismiss::<
                    crate::lsp_ui::state::LspSignatureHelpPopup,
                >,
                crate::lsp_ui::systems::tick_popup_dismiss::<
                    crate::lsp_ui::state::LspCodeActionsPopup,
                >,
                crate::lsp_ui::systems::tick_popup_dismiss::<crate::lsp_ui::state::LspRenamePopup>,
            ),
        );

        app.add_systems(Update, (end_tabstop_session_on_cursor_leave,));

        app.add_systems(
            PostUpdate,
            (
                crate::lsp_ui::completion::log_edits_for_completion,
                crate::lsp_ui::commands::dismiss_code_actions_on_move,
            )
                .in_set(bevy_code_editor::input::queue_filter::AfterEditSet),
        );
        // Signature help asks once this frame's edits are emitted, so they
        // go out ahead of it.
        app.add_systems(
            PostUpdate,
            (
                crate::lsp_ui::keyboard::request_signature_help_after_typing,
                crate::lsp_ui::event_listeners::follow_signature_help,
            )
                .chain()
                .after(bevy_instanced_text_editor::EditorSystems::Emit),
        );
        app.add_observer(listen_text_edit_events);
        app.add_systems(
            PostUpdate,
            // After the queue filter: with the completion popup open, Tab and
            // Escape are the popup's first.
            advance_tabstop_session
                .in_set(bevy_code_editor::input::queue_filter::QueueFilterSet)
                .after(bevy_code_editor::input::queue_filter::FocusedQueueFilter)
                .after(crate::lsp_ui::interceptors::filter_popup_keys),
        );
    }

    fn finish(&self, app: &mut App) {
        bevy_code_editor::plugin::require_plugin::<bevy_lsp::LspPlugin>(
            app,
            "EditorLspPlugin",
            "`bevy_lsp::LspPlugin`",
        );
        bevy_code_editor::plugin::require_plugin::<bevy_code_editor::completion::CompletionPlugin>(
            app,
            "EditorLspPlugin",
            "`bevy_code_editor::completion::CompletionPlugin` (in `CodeEditorPlugins`)",
        );
    }
}

/// The editor context menu's language-server entries, VS Code's: Go to
/// Definition and Find References; Rename Symbol, Format Document and
/// Quick Fix.
fn add_context_menu_entries(app: &mut App) {
    use crate::commands::*;
    use bevy_code_editor::context_menu::{groups, ContextMenuAppExt};
    app.add_context_menu_entry(
        "lsp.goto_definition",
        "Go to Definition",
        groups::NAVIGATE,
        trigger(|entity| GotoDefinition {
            entity,
            char_index: None,
        }),
    )
    .add_context_menu_entry(
        "lsp.find_references",
        "Find All References",
        groups::NAVIGATE,
        trigger(|entity| FindReferences {
            entity,
            char_index: None,
        }),
    )
    .add_context_menu_entry(
        "lsp.rename",
        "Rename Symbol",
        groups::MODIFY,
        trigger(|entity| RenameSymbol { entity }),
    )
    .add_context_menu_entry(
        "lsp.format_document",
        "Format Document",
        groups::MODIFY,
        trigger(|entity| FormatDocument { entity }),
    )
    .add_context_menu_entry(
        "lsp.quick_fix",
        "Quick Fix...",
        groups::MODIFY,
        trigger(|entity| RequestCodeActions { entity }),
    )
    // The conditions the commands themselves check.
    .show_context_menu_entry_when("lsp.goto_definition", supports(Caps::supports_definition))
    .show_context_menu_entry_when("lsp.find_references", supports(Caps::supports_references))
    .show_context_menu_entry_when("lsp.rename", supports_edit(Caps::supports_rename))
    .show_context_menu_entry_when(
        "lsp.format_document",
        supports_edit(Caps::supports_formatting),
    )
    .show_context_menu_entry_when("lsp.quick_fix", supports_edit(Caps::supports_code_actions));
}

/// A context menu condition: the editor has a document open on a language
/// server with `feature` (false once the server stopped).
fn supports(
    feature: fn(&Caps) -> bool,
) -> impl Fn(In<Entity>, Query<&Caps, With<bevy_lsp::LspDocument>>) -> bool {
    move |In(editor), servers| servers.get(editor).is_ok_and(feature)
}

type EditableDocuments<'w, 's> = Query<
    'w,
    's,
    (&'static Caps, &'static bevy_code_editor::settings::Misc),
    With<bevy_lsp::LspDocument>,
>;

/// [`supports`], for a feature that changes the text: not in a read-only
/// editor.
fn supports_edit(feature: fn(&Caps) -> bool) -> impl Fn(In<Entity>, EditableDocuments) -> bool {
    move |In(editor), servers| {
        servers
            .get(editor)
            .is_ok_and(|(caps, misc)| !misc.read_only && feature(caps))
    }
}

/// A context menu action triggering the event `make` builds for the editor.
fn trigger<E>(make: fn(Entity) -> E) -> impl Fn(In<Entity>, Commands)
where
    E: for<'a> Event<Trigger<'a>: Default>,
{
    move |In(editor), mut commands| commands.trigger(make(editor))
}
