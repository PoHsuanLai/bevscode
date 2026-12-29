//! Terminal events, each targeting one terminal (`entity`). Outbound ones
//! are triggered on the terminal: observe them with
//! `app.add_observer(|ev: On<TerminalBell>| …)` or on the entity. Inbound
//! ones are commands: `commands.trigger(TerminalClear { entity })`.

use bevy::prelude::*;

use crate::backend::{KeyCode as TerminalKeyCode, KeyModifiers as TerminalKeyModifiers};

/// The shell (the PTY's child process) exited.
#[derive(EntityEvent, Clone, Debug, Reflect)]
pub struct TerminalExited {
    pub entity: Entity,
    /// Its exit code, or `None` when the OS didn't deliver one.
    pub exit_code: Option<u32>,
}

/// OSC 0/1/2 title change.
#[derive(EntityEvent, Clone, Debug, Reflect)]
pub struct TerminalTitleChanged {
    pub entity: Entity,
    pub title: String,
}

/// BEL (`\a`).
#[derive(EntityEvent, Clone, Debug, Reflect)]
pub struct TerminalBell {
    pub entity: Entity,
}

/// PTY is up and the initial dimensions are known.
#[derive(EntityEvent, Clone, Debug, Reflect)]
pub struct TerminalReady {
    pub entity: Entity,
    pub cols: u16,
    pub rows: u16,
}

/// PTY allocation or shell spawn failed. The entity is kept and marked
/// `TerminalSessionFailed`, so the spawn isn't retried every frame; remove
/// the marker to try again, or despawn the terminal.
#[derive(EntityEvent, Clone, Debug, Reflect)]
pub struct TerminalSpawnFailed {
    pub entity: Entity,
    pub error: String,
}

/// OSC 7 working directory change.
#[derive(EntityEvent, Clone, Debug, Reflect)]
pub struct TerminalCwdChanged {
    pub entity: Entity,
    pub cwd: String,
}

/// OSC 133 D -- a command block completed.
#[derive(EntityEvent, Clone, Debug, Reflect)]
pub struct TerminalBlockFinished {
    pub entity: Entity,
    pub block_id: u64,
    pub exit_code: Option<i32>,
}

#[derive(EntityEvent, Clone, Debug, Reflect)]
pub struct TerminalBlockSelected {
    pub entity: Entity,
    pub block_id: u64,
}

#[derive(EntityEvent, Clone, Debug, Reflect)]
pub struct TerminalScrollFollowChanged {
    pub entity: Entity,
    pub stick_to_bottom: bool,
}

/// Write raw bytes to the terminal's [`TerminalSession`](crate::TerminalSession)
/// input — no interpretation, no newline appended. Needs a session; keys
/// and pastes go through the screen and don't.
#[derive(EntityEvent, Clone, Debug, Reflect)]
pub struct TerminalWriteBytes {
    pub entity: Entity,
    pub bytes: Vec<u8>,
}

/// Write a string + Enter to the terminal's
/// [`TerminalSession`](crate::TerminalSession) input. Needs a session.
#[derive(EntityEvent, Clone, Debug, Reflect)]
pub struct TerminalRunCommand {
    pub entity: Entity,
    pub command: String,
}

#[derive(EntityEvent, Clone, Debug, Reflect)]
pub struct TerminalCopySelection {
    pub entity: Entity,
}

/// Paste text into the PTY (bracketed if the mode is active).
#[derive(EntityEvent, Clone, Debug, Reflect)]
pub struct TerminalPaste {
    pub entity: Entity,
    pub text: String,
}

/// Paste the clipboard's text, as the paste keys do: into a terminal that
/// takes input ([`TerminalInput`](crate::TerminalInput)).
#[derive(EntityEvent, Clone, Debug, Reflect)]
pub struct TerminalPasteClipboard {
    pub entity: Entity,
}

/// Force a (cols, rows) resize without owning the viewport.
#[derive(EntityEvent, Clone, Debug, Reflect)]
pub struct TerminalResize {
    pub entity: Entity,
    pub cols: u16,
    pub rows: u16,
}

/// Scroll to a buffer row (0 = top of scrollback). Disengages bottom-follow.
#[derive(EntityEvent, Clone, Debug, Reflect)]
pub struct TerminalScrollTo {
    pub entity: Entity,
    pub line: i64,
}

#[derive(EntityEvent, Clone, Debug, Reflect)]
pub struct TerminalScrollToBottom {
    pub entity: Entity,
}

/// Jump to the top of scrollback. Disengages bottom-follow.
#[derive(EntityEvent, Clone, Debug, Reflect)]
pub struct TerminalScrollToTop {
    pub entity: Entity,
}

/// Clear screen and scrollback.
#[derive(EntityEvent, Clone, Debug, Reflect)]
pub struct TerminalClear {
    pub entity: Entity,
}

/// Synthesize a keypress, encoded according to the terminal's current input mode.
#[derive(EntityEvent, Clone, Debug)]
pub struct TerminalKeyInput {
    pub entity: Entity,
    pub key: TerminalKeyCode,
    pub mods: TerminalKeyModifiers,
}

/// Forward a POSIX signal to the PTY child. Ignored on Windows.
#[derive(EntityEvent, Clone, Debug, Reflect)]
pub struct TerminalSendSignal {
    pub entity: Entity,
    pub signal: i32,
}

#[derive(EntityEvent, Clone, Debug, Reflect)]
pub struct TerminalFocus {
    pub entity: Entity,
}
