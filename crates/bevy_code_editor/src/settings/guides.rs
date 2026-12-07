//! Indent / bracket-pair guide settings — Monaco `editor.guides.*`.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Component, Clone, Debug, Serialize, Deserialize, Reflect)]
#[reflect(Component, Default, Debug)]
pub struct Guides {
    pub indentation: bool,
}

impl Default for Guides {
    fn default() -> Self {
        Self { indentation: true }
    }
}
