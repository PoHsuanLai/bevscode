//! Embeddable terminal widget for Bevy.
//!
//! ## Native usage (PTY-backed shell)
//!
//! ```rust,no_run
//! use bevy::prelude::*;
//! use bevy_terminal_emulator::prelude::*;
//!
//! App::new()
//!     .add_plugins(DefaultPlugins)
//!     // What the terminal needs; it adds no other crate's plugins.
//!     .add_plugins(bevy_instanced_text::InstancedTextPlugins)
//!     .add_plugins(bevy_instanced_text::widgets::InstancedTextWidgetsPlugin::<String>::default())
//!     .add_plugins(TerminalPlugins)   // renderer + PTY backend
//!     .add_systems(Startup, |mut commands: Commands| {
//!         // The shell is the app's to choose; there is no default.
//!         commands.spawn((
//!             TerminalView,
//!             TerminalConfig { shell: Some("/bin/bash".into()), ..default() },
//!         ));
//!     })
//!     .run();
//! ```
//!
//! ## WASM / custom IO
//!
//! A terminal is three parts (design D18): the [`TerminalScreen`] (the VT
//! model: grid, scrollback, modes, size), the [`TerminalSession`] (the byte
//! transport: output to feed the screen, an input writer), and the
//! [`TerminalView`] that draws the screen on its entity. The PTY backend
//! supplies the screen and session; for other transports add only
//! [`TerminalPlugin`] and insert them yourself:
//!
//! ```rust,no_run
//! # use bevy::prelude::*;
//! # use bevy_terminal_emulator::prelude::*;
//! # use bevy_terminal_emulator::{TerminalScreen, TerminalSession};
//! # fn setup(mut commands: Commands) {
//! let (tx, output) = crossbeam_channel::unbounded::<Vec<u8>>();
//! let writer = /* Box<dyn std::io::Write + Send> backed by WebSocket */
//! # Box::new(std::io::sink());
//! let size = bevy_terminal_emulator::backend::TerminalSize { rows: 24, cols: 80, ..Default::default() };
//! let config = std::sync::Arc::new(bevy_terminal_emulator::backend::DefaultConfig::default());
//! let (screen, input) = TerminalScreen::new(size, config, writer);
//! commands.spawn((TerminalView, screen, TerminalSession { input, output }));
//! // Send received bytes with `tx.send(bytes)`.
//! # drop(tx);
//! # }
//! ```
//!
//! ## State the host can read
//!
//! - **[`TerminalGridSnapshot`]** — grid dimensions and cursor position.
//! - **[`TerminalShellInfo`]** — title and CWD from OSC 0/1/2/7.
//! - **[`CommandBlocks`]** — semantic command blocks from OSC 133; insert
//!   it to opt in.
//! - **[`TerminalScrollFollow`]** — whether the view is pinned to the bottom.
//! - **[`TerminalPalette`]** — the 16 ANSI colors; mutate to retheme.
//!
//! A view takes keyboard input while it has [`TerminalInput`] (required by
//! [`TerminalView`]); remove it for a read-only view. [`encode_key`] is the
//! pure Bevy-key-to-VT-key mapping it uses.

pub mod backend;
pub mod blocks;
pub mod clipboard;
pub mod cursor;
pub mod drain;
pub mod input;
pub mod messages;
pub mod metrics;
pub mod picking_backend;
pub mod pipeline;
pub mod plugin;
#[cfg(feature = "pty")]
pub mod session;
pub mod shell_integration;
#[cfg(test)]
mod test_support;
pub mod text;
pub mod viewport;

pub use crate::input::encode_key;
pub use crate::messages::*;
pub use crate::plugin::{TerminalPlugin, TerminalPlugins};
#[cfg(feature = "pty")]
pub use crate::session::{TerminalPtyPlugin, TerminalSessionFailed};
pub use crate::text::{
    BlockStatus, CommandBlocks, TerminalBlock, TerminalConfig, TerminalDefaultBackground,
    TerminalGridSnapshot, TerminalInput, TerminalInputMode, TerminalPalette, TerminalScreen,
    TerminalScrollFollow, TerminalScrollback, TerminalSession, TerminalShellInfo, TerminalView,
};

pub mod prelude {
    pub use crate::backend::{DefaultConfig, TerminalSize};
    pub use crate::messages::*;
    pub use crate::plugin::{
        TerminalApplyStateSet, TerminalPlugin, TerminalPlugins, TerminalPtyDrainSet,
        TerminalSnapshotSet,
    };
    pub use crate::text::{
        BlockStatus, CommandBlocks, TerminalBlock, TerminalConfig, TerminalDefaultBackground,
        TerminalGridSnapshot, TerminalInput, TerminalInputMode, TerminalPalette, TerminalScreen,
        TerminalScrollFollow, TerminalScrollback, TerminalSession, TerminalShellInfo, TerminalView,
    };
    pub use bevy::text::TextFont;
    pub use bevy_instanced_text::{MonoCellWidth, MonoFontFaces};
}
