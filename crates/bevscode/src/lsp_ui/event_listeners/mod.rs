//! LSP event listener systems.
//!
//! These systems read editor events, manage request debouncing and
//! completion/tabstop lifecycles, and emit [`bevy_lsp::LspRequest`] messages
//! routed through [`bevy_lsp::LspDocumentOf`].

pub mod completion_apply;
pub mod edits;
pub mod tabstops;
pub mod triggers;

pub use completion_apply::{
    dismiss_completion_on_cursor_move, drive_completion_resolve, listen_apply_completion,
    listen_dismiss_completion,
};
pub use edits::listen_text_edit_events;
pub use tabstops::{advance_tabstop_session, end_tabstop_session_on_cursor_leave};
pub use triggers::{
    listen_completion_requests, listen_hover_requests, listen_rename_requests,
    listen_signature_help_requests, tick_lsp_debounce_timers,
};
