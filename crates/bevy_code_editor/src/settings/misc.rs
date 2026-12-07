//! Catch-all editor toggles — Monaco `readOnly`, `links` and `tabFocusMode`.
//! The pointer cursor policy beyond text/gutter/link is the host's
//! (`EntityCursor`), and the host lays the editor's `Node` out.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Component, Clone, Debug, Serialize, Deserialize, Reflect)]
#[reflect(Component, Default, Debug)]
pub struct Misc {
    pub read_only: bool,
    pub links: bool,
    pub tab_focus_mode: bool,
}

impl Default for Misc {
    fn default() -> Self {
        Self {
            read_only: false,
            links: true,
            tab_focus_mode: false,
        }
    }
}
