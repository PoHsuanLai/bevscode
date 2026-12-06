//! Editor-coupled LSP UI adapter.

pub mod completion;
pub mod components;
pub mod event_listeners;
pub mod inlay_splice;
pub mod interceptors;
pub mod lifecycle;
pub mod server_requests;
pub mod session;
pub mod snippet;
pub mod state;
pub mod sync;
pub mod systems;
pub mod workspace_edit;

pub mod prelude {
    pub use bevy_lsp::{
        CodeActionOrCommand, LspAttachedDocuments, LspClient, LspDocument, LspDocumentOf,
        LspOutbound, LspRequestFailed, LspServerCapabilities, LspServerInitFailed, LspSystems,
    };

    pub use super::completion::{
        CompletionKind, LspCompletionPopup, UnifiedCompletionItem, WordCompletionItem,
        COMPLETION_MAX_VISIBLE_DEFAULT,
    };

    pub use super::lifecycle::{
        CodeActionsLifecycle, CompletionLifecycle, HoverLifecycle, PopupLifecycle,
        PopupLifecycleData, RenameLifecycle, SignatureLifecycle,
    };

    pub use super::state::{
        LspCodeActionsPopup, LspDebounceTimers, LspDidChangeBatcher, LspDocumentHighlights,
        LspHoverPopup, LspInlayHints, LspRenamePopup, LspSignatureHelpPopup, PendingLspRequest,
    };

    pub use super::components::{
        CodeActionCategory, CodeActionItemData, CodeActionsPopupData, CompletionItemData,
        CompletionPopupData, DocumentHighlightData, HoverPopupData, InlayHintData, InlayHintKind,
        InlineDecorationsTheme, PopupData, RenamePopupData, SignatureHelpPopupData,
    };
    pub use super::event_listeners::{
        listen_text_edit_events, on_apply_completion, on_dismiss_completion, on_request_hover,
        on_request_signature_help,
    };
    pub use super::sync::{
        sync_code_actions_popup, sync_completion_popup, sync_document_highlights, sync_hover_popup,
        sync_inlay_hints, sync_rename_input, sync_signature_help_popup,
    };
    pub use super::systems::{
        execute_code_action, handle_lsp_diagnostics, request_code_actions, request_inlay_hints,
        request_signature_help, sync_lsp_document, DiagnosticMarker, LocationType,
        MultipleLocations, NavigateToFile,
    };
    pub use super::workspace_edit::{WorkspaceEditRequested, WorkspaceEdits};
}

pub use bevy_lsp::{
    CodeActionOrCommand, LspAttachedDocuments, LspClient, LspDocument, LspDocumentOf, LspOutbound,
    LspRequest, LspRequestFailed, LspRequestOrigins, LspServerCapabilities, LspServerInitFailed,
    LspSystems,
};
pub use completion::{
    CompletionKind, LspCompletionPopup, UnifiedCompletionItem, WordCompletionItem,
    COMPLETION_MAX_VISIBLE_DEFAULT,
};
pub use components::InlineDecorationsTheme;
pub use lifecycle::{
    CodeActionsLifecycle, CompletionLifecycle, HoverLifecycle, PopupLifecycle, PopupLifecycleData,
    RenameLifecycle, SignatureLifecycle,
};
pub use server_requests::LspWorkspaceSettings;
#[cfg(not(target_arch = "wasm32"))]
pub use session::spawn_language_service;
pub use session::{attach_lsp, DocumentSaved, LspReady};
pub use state::{
    LspCodeActionsPopup, LspDebounceTimers, LspDidChangeBatcher, LspDocumentHighlights,
    LspHoverPopup, LspInlayHints, LspRenamePopup, LspSignatureHelpPopup, PendingLspRequest,
};
pub use systems::{
    sync_lsp_document, DiagnosticMarker, LocationType, MultipleLocations, NavigateToFile,
};
pub use workspace_edit::{
    text_edits_to_ranges, WorkspaceEditError, WorkspaceEditRequested, WorkspaceEdits,
};
