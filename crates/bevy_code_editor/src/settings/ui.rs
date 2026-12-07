//! Indentation and bracket-match settings.
//!
//! Monaco parity:
//! - `Indentation` → `tabSize`, `insertSpaces`, `detectIndentation`,
//!   `indentSize`, `useTabStops`, `stickyTabStops`, `trimWhitespaceOnDelete`.
//! - `BracketConfig` → `matchBrackets`.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Component, Clone, Debug, Serialize, Deserialize, Reflect)]
#[reflect(Component, Default, Debug)]
pub struct Indentation {
    pub tab_size: u32,
    pub insert_spaces: bool,
    pub detect_indentation: bool,
    pub indent_size: IndentSize,
    pub use_tab_stops: bool,
    pub sticky_tab_stops: bool,
    pub trim_whitespace_on_delete: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Reflect)]
#[reflect(Debug, PartialEq)]
pub enum IndentSize {
    #[default]
    TabSize,
    Cells(u32),
}

impl IndentSize {
    /// Resolve to a concrete column count, falling back to `tab_size`
    /// for [`IndentSize::TabSize`].
    pub fn resolve(self, tab_size: u32) -> usize {
        match self {
            Self::TabSize => tab_size as usize,
            Self::Cells(n) => n as usize,
        }
    }
}

impl Default for Indentation {
    fn default() -> Self {
        Self {
            tab_size: 4,
            insert_spaces: true,
            detect_indentation: true,
            indent_size: IndentSize::TabSize,
            use_tab_stops: true,
            sticky_tab_stops: false,
            trim_whitespace_on_delete: false,
        }
    }
}

#[derive(Component, Clone, Debug, Serialize, Deserialize, Reflect)]
#[reflect(Component, Default, Debug)]
pub struct BracketConfig {
    pub match_brackets: MatchBrackets,
    pub style: BracketHighlightStyle,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Reflect)]
#[reflect(Debug, PartialEq)]
pub enum MatchBrackets {
    Never,
    Near,
    #[default]
    Always,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Reflect)]
#[reflect(Debug, PartialEq)]
pub enum BracketHighlightStyle {
    /// An underline under each bracket.
    Underline,
    /// A box around each bracket, like VS Code. (`Background`, its old
    /// name, still reads as this.)
    #[default]
    #[serde(alias = "Background")]
    Box,
    /// Both.
    Both,
}

impl Default for BracketConfig {
    fn default() -> Self {
        Self {
            match_brackets: MatchBrackets::Always,
            style: BracketHighlightStyle::Box,
        }
    }
}
