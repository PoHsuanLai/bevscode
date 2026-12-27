//! Editor-coupled LSP UI adapter.

pub mod capabilities;
pub mod commands;
pub mod completion;
pub mod event_listeners;
pub mod hover_text;
pub mod interceptors;
pub mod keyboard;
pub mod lifecycle;
pub mod pointer;
pub mod rename;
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

    pub use super::completion::LspCompletionItems;

    pub use super::lifecycle::{
        CodeActionsLifecycle, CompletionLifecycle, HoverLifecycle, PopupLifecycle,
        PopupLifecycleData, RenameLifecycle, SignatureLifecycle,
    };

    pub use super::state::{
        group_code_actions, CodeActionGroup, HoverText, LspCodeActionsPopup, LspDebounceTimers,
        LspDidChangeBatcher, LspDocumentHighlights, LspHoverPopup, LspInlayHints, LspRenamePopup,
        LspSignatureHelpPopup, PendingLspRequest, RenameField,
    };

    pub use super::event_listeners::{
        listen_text_edit_events, on_request_hover, on_request_signature_help,
    };
    pub use super::sync::{sync_document_highlights, sync_inlay_hints};
    pub use super::systems::{
        execute_code_action, handle_lsp_diagnostics, request_inlay_hints, sync_lsp_document,
        LocationType, LspDiagnostics, MultipleLocations, NavigateToFile,
    };
    pub use super::workspace_edit::{WorkspaceEditRequested, WorkspaceEdits};
}

pub use bevy_lsp::{
    CodeActionOrCommand, LspAttachedDocuments, LspClient, LspDocument, LspDocumentOf, LspOutbound,
    LspRequest, LspRequestFailed, LspRequestOrigins, LspServerCapabilities, LspServerInitFailed,
    LspSystems,
};
pub use capabilities::client_capabilities;
pub use completion::LspCompletionItems;
pub use interceptors::LspPopupsPresented;
pub use lifecycle::{
    CodeActionsLifecycle, CompletionLifecycle, HoverLifecycle, PopupLifecycle, PopupLifecycleData,
    RenameLifecycle, SignatureLifecycle,
};
pub use server_requests::LspWorkspaceSettings;
pub use session::{attach_lsp, DocumentSaved, LspReady};
pub use state::{
    group_code_actions, CodeActionGroup, HoverText, LspCodeActionsPopup, LspDebounceTimers,
    LspDidChangeBatcher, LspDocumentHighlights, LspHoverPopup, LspInlayHints, LspRenamePopup,
    LspSignatureHelpPopup, PendingLspRequest, RenameField,
};
pub use systems::{
    sync_lsp_document, LocationType, LspDiagnostics, MultipleLocations, NavigateToFile,
};
pub use workspace_edit::{
    text_edits_to_ranges, WorkspaceEditError, WorkspaceEditRequested, WorkspaceEdits,
};
