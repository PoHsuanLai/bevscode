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
    dismiss_completion_on_cursor_move, drive_completion_resolve, on_apply_completion,
    on_dismiss_completion,
};
pub use edits::listen_text_edit_events;
pub use tabstops::{advance_tabstop_session, end_tabstop_session_on_cursor_leave};
pub use triggers::{on_request_hover, on_request_signature_help, tick_lsp_debounce_timers};
