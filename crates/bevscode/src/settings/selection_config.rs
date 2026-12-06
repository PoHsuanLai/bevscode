//! Selection + multi-cursor + occurrences-highlight settings — Monaco
//! `multiCursorPaste`, `multiCursorLimit`, `occurrencesHighlight`,
//! `wordSeparators`, `copyWithSyntaxHighlighting`, `roundedSelection`.
//!
//! Named `SelectionConfig` because `bevscode::types::Selection` is already a
//! re-exported span type from the interaction crate.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Component, Clone, Debug, Serialize, Deserialize, Reflect)]
#[reflect(Component, Default, Debug)]
pub struct SelectionConfig {
    pub paste: MultiCursorPaste,
    pub limit: u32,
    pub occurrences_highlight: OccurrencesHighlight,
    pub word_separators: String,
    pub copy_with_syntax_highlighting: bool,
    pub rounded_selection: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Reflect)]
#[reflect(Debug, PartialEq)]
pub enum MultiCursorPaste {
    #[default]
    Spread,
    Full,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Reflect)]
#[reflect(Debug, PartialEq)]
pub enum OccurrencesHighlight {
    Off,
    #[default]
    SingleFile,
    MultiFile,
}

impl Default for SelectionConfig {
    fn default() -> Self {
        Self {
            paste: MultiCursorPaste::Spread,
            limit: 10_000,
            occurrences_highlight: OccurrencesHighlight::SingleFile,
            word_separators: String::from("`~!@#$%^&*()-=+[{]}\\|;:'\",.<>/?"),
            copy_with_syntax_highlighting: true,
            rounded_selection: true,
        }
    }
}
