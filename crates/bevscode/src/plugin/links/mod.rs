//! URL detection and ctrl-click for `Misc::links` (the app opens the link,
//! see [`OpenLinkRequested`]).
//!
//! - [`detection`]: the scan state machine ([`find_urls`]), a port of
//!   Monaco's `linkComputer.ts` (no regex dep).
//! - [`overlay`]: [`scan_visible_urls`], the built-in provider of
//!   [`LinkRanges`] (the visible window's URLs, while `Misc::links`), and
//!   [`underline_hovered_link`], the hovered link's underline.
//! - [`input`]: the hover and ctrl/cmd-click observers.
//!
//! The data components ([`LinkRange`], [`LinkRanges`], [`HoveredLink`]) live here so all three submodules can share them.

mod detection;
mod input;
mod overlay;

pub use input::{on_ctrl_click_open_url, on_pointer_move_for_link_hover, OpenLinkRequested};
pub(crate) use overlay::{scan_visible_urls, underline_hovered_link, ScannedUrls};

use bevy::prelude::*;

/// One detected URL inside the buffer.
#[derive(Clone, Debug, Reflect)]
#[reflect(Debug)]
pub struct LinkRange {
    /// Buffer line (not display row) the URL starts on.
    pub buffer_line: usize,
    /// Inclusive char offset within the line.
    pub start_char: usize,
    /// Exclusive char offset within the line.
    pub end_char: usize,
    /// The URL itself.
    pub url: String,
}

/// An editor's links (design D15): where they are and where they go. The
/// built-in URL scanner fills them while `Misc::links` is on; turn it off
/// to fill them from another provider (a language server's
/// `documentLink`, a host). The hover and ctrl-click observers and the
/// underline read them.
#[derive(Component, Default, Clone, Reflect)]
#[reflect(Component, Default)]
pub struct LinkRanges(pub Vec<LinkRange>);

/// Index of the link in [`LinkRanges`] currently under the pointer, or
/// `None` when no link is hovered. Drives the underline (hover-only → dim,
/// hover + ctrl → full colour) and the
/// `Pointer` cursor icon over an active link.
#[derive(Component, Default, Clone, Copy, Reflect)]
#[reflect(Component, Default)]
pub struct HoveredLink(pub Option<usize>);
