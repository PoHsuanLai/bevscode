//! Keyboard and mouse input handling.
//!
//! The editor's own keys are queued by the keyboard observers of
//! `bevy_instanced_text` (typing, motion, copy/paste, Escape) and
//! `bevy_instanced_text_editor` (undo/redo, Tab/Shift+Tab, paging) straight
//! onto the focused editor; [`queue_filter`] lets popups take theirs back
//! before the editor applies them in `PostUpdate`. Every other command is an
//! [`commands`] event the app triggers on an editor from its own keymap.

pub mod actions;
mod command_tests;
pub mod commands;
mod edit_core_tests;
pub mod handlers;
#[cfg(feature = "lsp")]
pub mod keyboard;
pub mod mouse;
pub mod queue_filter;
pub mod rope_search;

#[cfg(feature = "lsp")]
pub use keyboard::on_focused_keyboard;
pub use mouse::{
    on_alt_click, on_click_past_eol_unfold, on_fold_gutter_press, on_pointer_leave_reset_hover,
    on_pointer_move_for_gutter_hover,
};
#[cfg(feature = "lsp")]
pub use mouse::{
    on_ctrl_click_goto_definition, on_pointer_move_for_hover, on_pointer_out_for_hover,
    tick_lsp_hover_timer,
};
pub(crate) use queue_filter::CopyRequested;
