//! LSP event listener systems.
//!
//! These systems read editor events, manage request debouncing and
//! completion/tabstop lifecycles, and emit [`bevy_lsp::LspRequest`] messages
//! routed through [`bevy_lsp::LspDocumentOf`].

pub mod edits;
pub mod tabstops;
pub mod triggers;

pub use edits::listen_text_edit_events;
pub(crate) use tabstops::start_snippet_tabstops;
pub use tabstops::{advance_tabstop_session, end_tabstop_session_on_cursor_leave};
pub use triggers::{
    follow_signature_help, on_request_hover, on_request_signature_help, tick_lsp_debounce_timers,
};
