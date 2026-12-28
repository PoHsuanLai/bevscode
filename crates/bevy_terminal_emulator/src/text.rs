//! Core terminal components.

use std::sync::Arc;

use bevy::picking::Pickable;
use bevy::prelude::*;
use parking_lot::Mutex;

use crate::backend;

/// A terminal view: the grid drawn as instanced text, with its caret,
/// scrolling and selection (design D18). It shows the [`TerminalScreen`] on
/// its own entity, and carries the screen's mirrored state
/// ([`TerminalGridSnapshot`], [`TerminalShellInfo`], [`TerminalInputMode`],
/// and, opted in, [`CommandBlocks`]). Its pointer is an I-beam
/// [`EntityCursor`](bevy::picking::cursor::EntityCursor), shown by the
/// host's `CursorIconPlugin`; Tab order and the accessibility node come from
/// `SelectableText`. With the `pty` feature a native PTY session opens once
/// the view has a non-zero size; configure it with [`TerminalConfig`].
#[derive(Component, Clone, Copy, Debug, Default, Reflect)]
#[reflect(Component, Default, Debug, Clone)]
#[require(
    bevy_instanced_text::InstancedText<String>,
    bevy_instanced_text::ContentMetrics,
    bevy_instanced_text::MonoCellWidth,
    bevy_instanced_text::LineStyles,
    bevy_instanced_text::HiddenLines,
    bevy_instanced_text::TextColor,
    TerminalDefaultBackground,
    bevy::text::TextLayout = bevy::text::TextLayout::no_wrap(),
    bevy_instanced_text::SelectableText,
    // Draws the selection; no block past a line's end for its line break.
    bevy_instanced_text::SelectionHighlight =
        bevy_instanced_text::SelectionHighlight::WITHOUT_NEWLINE_MARKER,
    bevy_instanced_text::TextCursorColor,
    bevy_instanced_text::TextSelectionColor,
    bevy_instanced_text::CursorSettings,
    bevy_instanced_text::CursorBlink,
    TerminalGridSnapshot,
    TerminalShellInfo,
    TerminalInputMode,
    TerminalPalette,
    TerminalInput,
    TerminalScrollback,
    TerminalScrollFollow,
    crate::cursor::TerminalCursorCell,
    crate::pipeline::RebuildCache,
    Pickable,
    bevy::picking::cursor::EntityCursor =
        bevy::picking::cursor::EntityCursor::System(bevy::window::SystemCursorIcon::Text)
)]
pub struct TerminalView;

/// Per-spawn shell configuration. Read once when the PTY opens; mutating
/// after the session exists has no effect.
#[derive(Component, Clone, Debug, Default, Reflect)]
#[reflect(Component, Default)]
pub struct TerminalConfig {
    /// The program to run. The terminal ships no default (design D9):
    /// with `None` the PTY doesn't open and the terminal gets
    /// [`TerminalSessionFailed`](crate::TerminalSessionFailed).
    pub shell: Option<String>,
    pub args: Vec<String>,
    /// Layered on top of the parent process's env.
    pub env: Vec<(String, String)>,
    /// `None` is the app's own working directory, as with
    /// `std::process::Command`.
    pub cwd: Option<String>,
}

/// The terminal's model: the VT (screen, scrollback, modes), its size in
/// cells and pixels, and its notifications (title, bell, cwd). No UI and no
/// transport: bytes are fed to it, and it writes its replies (key
/// encodings, device reports) through the writer it was made with.
#[derive(Component)]
pub struct TerminalScreen {
    pub vt: Arc<Mutex<backend::Terminal>>,
    pub size: backend::TerminalSize,
    /// The VT's notifications, drained each frame.
    pub alerts: crossbeam_channel::Receiver<backend::Alert>,
}

impl TerminalScreen {
    /// A screen of `size` whose replies go to `writer`, and that writer
    /// shared, for the session to write input through.
    pub fn new(
        size: backend::TerminalSize,
        config: Arc<dyn backend::TerminalConfiguration + Send + Sync>,
        writer: Box<dyn std::io::Write + Send>,
    ) -> (Self, backend::SharedWriter) {
        let (vt, alerts, input) = backend::make_terminal(size, config, writer);
        (
            Self {
                vt: Arc::new(Mutex::new(vt)),
                size,
                alerts,
            },
            input,
        )
    }
}

/// The terminal's transport: bytes from the process (or a WebSocket, or a
/// replay) to feed the screen, and the writer input goes out through. The
/// native PTY backend (`pty` feature) makes one; supply your own for other
/// transports.
#[derive(Component)]
pub struct TerminalSession {
    /// Where typed and pasted bytes go (shared with the screen's replies).
    pub input: backend::SharedWriter,
    /// Bytes for the screen, drained each frame.
    pub output: crossbeam_channel::Receiver<Vec<u8>>,
}

/// Grid dimensions and cursor position, updated each frame from the term lock.
#[derive(Component, Default, Reflect)]
#[reflect(Component, Default)]
pub struct TerminalGridSnapshot {
    pub version: u64,
    pub cols: u16,
    pub rows: u16,
    /// Buffer-line index (0 = top of scrollback).
    pub cursor_row: u32,
    pub cursor_col: u16,
    pub cursor_hidden: bool,
}

/// Shell title and CWD from OSC 0/1/2/7.
#[derive(Component, Default, Reflect)]
#[reflect(Component, Default)]
pub struct TerminalShellInfo {
    pub title: String,
    pub cwd: Option<String>,
}

/// Terminal mode flags mirrored into ECS to avoid taking the term lock.
#[derive(Component, Default, Clone, Copy, PartialEq, Eq, Reflect)]
#[reflect(Component, Default, PartialEq)]
pub struct TerminalInputMode {
    pub cursor_key_application: bool,
    pub keypad_application: bool,
    pub bracketed_paste: bool,
    pub alt_screen: bool,
    pub mouse_reporting: bool,
    pub kitty_keyboard: bool,
}

/// OSC 133 command blocks, on the screen's entity. Opt-in (design D18):
/// insert it to have the blocks extracted each frame, to get
/// [`TerminalBlockFinished`](crate::TerminalBlockFinished), and to select a
/// block by clicking it ([`TerminalBlockSelected`](crate::TerminalBlockSelected)).
/// Empty without shell integration.
#[derive(Component, Default, Reflect)]
#[reflect(Component, Default)]
pub struct CommandBlocks {
    pub blocks: Vec<TerminalBlock>,
    pub current_block: Option<usize>,
}

/// One OSC 133 block (prompt + command + output).
#[derive(Clone, Debug, Default, Reflect)]
pub struct TerminalBlock {
    pub id: u64,
    pub status: BlockStatus,
    pub exit_code: Option<i32>,
    pub prompt_row: i64,
    pub output_row: i64,
    pub end_row: i64,
    pub command_text: String,
}

#[derive(Clone, Copy, Debug, Default, Reflect, PartialEq, Eq)]
pub enum BlockStatus {
    #[default]
    Pending,
    Running,
    Completed,
}

/// The color the terminal's *default* background resolves to: cells with an
/// explicit default background, and the foreground of reverse-video cells
/// with a default background.
///
/// Not painted. The terminal node's own `BackgroundColor` shows behind the
/// text, as before; Bevy's `TextBackgroundColor` would paint behind every
/// run, covering the selection highlight.
#[derive(Component, Clone, Copy, Debug, PartialEq, Deref, Reflect)]
#[reflect(Component, Default, Debug, PartialEq)]
pub struct TerminalDefaultBackground(pub Color);

impl Default for TerminalDefaultBackground {
    fn default() -> Self {
        Self(Color::BLACK)
    }
}

/// The view takes keyboard input: typed keys go to the screen, and the
/// platform copy/paste shortcuts act on it (design D18). Required by
/// [`TerminalView`], so a terminal is interactive; remove it for a
/// read-only view (a replay, a log). The `Terminal*` events still act on a
/// view without it.
#[derive(Component, Clone, Copy, Debug, Default, Reflect)]
#[reflect(Component, Default, Debug)]
pub struct TerminalInput;

/// The 16 ANSI colours, xterm's by default; the styled layer sets them from
/// its theme. Change it to recolour the terminal at run time.
#[derive(Component, Clone, Debug, Reflect)]
#[reflect(Component, Default, Debug)]
pub struct TerminalPalette {
    pub ansi: [Color; 16],
}

impl Default for TerminalPalette {
    fn default() -> Self {
        let ansi = [
            Color::srgb(0.000, 0.000, 0.000), // 0 black
            Color::srgb(0.804, 0.000, 0.000), // 1 red
            Color::srgb(0.000, 0.804, 0.000), // 2 green
            Color::srgb(0.804, 0.804, 0.000), // 3 yellow
            Color::srgb(0.000, 0.000, 0.804), // 4 blue
            Color::srgb(0.804, 0.000, 0.804), // 5 magenta
            Color::srgb(0.000, 0.804, 0.804), // 6 cyan
            Color::srgb(0.898, 0.898, 0.898), // 7 white
            Color::srgb(0.494, 0.494, 0.494), // 8 bright black
            Color::srgb(1.000, 0.000, 0.000), // 9 bright red
            Color::srgb(0.000, 1.000, 0.000), // 10 bright green
            Color::srgb(1.000, 1.000, 0.000), // 11 bright yellow
            Color::srgb(0.357, 0.502, 1.000), // 12 bright blue
            Color::srgb(1.000, 0.000, 1.000), // 13 bright magenta
            Color::srgb(0.000, 1.000, 1.000), // 14 bright cyan
            Color::srgb(1.000, 1.000, 1.000), // 15 bright white
        ];
        Self { ansi }
    }
}

#[derive(Component, Clone, Debug, Reflect)]
#[reflect(Component, Default, Debug)]
pub struct TerminalScrollback {
    pub max_lines: usize,
}

impl Default for TerminalScrollback {
    fn default() -> Self {
        Self { max_lines: 10_000 }
    }
}

/// When `stick_to_bottom` is true, new output auto-scrolls into view.
#[derive(Component, Clone, Copy, Debug, Reflect)]
#[require(ScrollFollowState)]
#[reflect(Component, Default, Debug)]
pub struct TerminalScrollFollow {
    pub stick_to_bottom: bool,
}

impl Default for TerminalScrollFollow {
    fn default() -> Self {
        Self {
            stick_to_bottom: true,
        }
    }
}

/// Tracks the last scroll offset written by the follower, so the apply system
/// can distinguish host-driven scrolls from its own writes.
#[derive(Component, Clone, Copy, Debug, Default, Reflect)]
#[reflect(Component, Default, Debug)]
pub(crate) struct ScrollFollowState {
    pub(crate) last_applied_target: f32,
    /// The `stick_to_bottom` last reported in
    /// [`TerminalScrollFollowChanged`](crate::messages::TerminalScrollFollowChanged).
    /// Not reflected, so a cloned or loaded terminal reports its own.
    #[reflect(ignore)]
    pub(crate) reported: Option<bool>,
}
