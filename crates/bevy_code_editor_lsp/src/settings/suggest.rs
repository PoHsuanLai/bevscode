//! IntelliSense / suggestions / hover / inlay hints — Monaco
//! `quickSuggestions*`, `suggestOnTriggerCharacters`, `acceptSuggestionOn*`,
//! `tabCompletion`, `parameterHints`, `hover`, `inlayHints`.
//!
//! Cfg-gated on the `lsp` feature.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Component, Clone, Debug, Serialize, Deserialize, Reflect)]
#[reflect(Component, Default, Debug)]
pub struct Suggest {
    pub quick_suggestions: QuickSuggestions,
    pub on_trigger_characters: bool,
    pub accept_on_enter: AcceptSuggestionOnEnter,
    pub accept_on_commit_character: bool,
    pub tab_completion: TabCompletion,
    pub parameter_hints: ParameterHints,
    pub hover: Hover,
    pub inlay_hints: InlayHints,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Reflect)]
#[reflect(Debug)]
pub struct QuickSuggestions {
    pub other: QuickSuggestion,
    pub comments: QuickSuggestion,
    pub strings: QuickSuggestion,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Reflect)]
#[reflect(Debug, PartialEq)]
pub enum QuickSuggestion {
    #[default]
    On,
    Off,
    Inline,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Reflect)]
#[reflect(Debug, PartialEq)]
pub enum AcceptSuggestionOnEnter {
    #[default]
    On,
    Smart,
    Off,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Reflect)]
#[reflect(Debug, PartialEq)]
pub enum TabCompletion {
    On,
    #[default]
    Off,
    OnlySnippets,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Reflect)]
#[reflect(Debug)]
pub struct ParameterHints {
    pub enabled: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Reflect)]
#[reflect(Debug)]
pub struct Hover {
    pub enabled: bool,
    pub delay_ms: u32,
    pub hiding_delay_ms: u32,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Reflect)]
#[reflect(Debug)]
pub struct InlayHints {
    pub enabled: InlayHintsEnabled,
    pub font_size: u32,
    pub padding: bool,
    pub maximum_length: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Reflect)]
#[reflect(Debug, PartialEq)]
pub enum InlayHintsEnabled {
    #[default]
    On,
    OnUnlessPressed,
    OffUnlessPressed,
    Off,
}

impl Default for QuickSuggestions {
    fn default() -> Self {
        Self {
            other: QuickSuggestion::On,
            comments: QuickSuggestion::Off,
            strings: QuickSuggestion::Off,
        }
    }
}

impl Default for ParameterHints {
    fn default() -> Self {
        Self { enabled: true }
    }
}

impl Default for Hover {
    fn default() -> Self {
        Self {
            enabled: true,
            delay_ms: 300,
            hiding_delay_ms: 300,
        }
    }
}

impl Default for InlayHints {
    fn default() -> Self {
        Self {
            enabled: InlayHintsEnabled::On,
            font_size: 0,
            padding: false,
            maximum_length: 43,
        }
    }
}

impl Default for Suggest {
    fn default() -> Self {
        Self {
            quick_suggestions: QuickSuggestions::default(),
            on_trigger_characters: true,
            accept_on_enter: AcceptSuggestionOnEnter::On,
            accept_on_commit_character: true,
            tab_completion: TabCompletion::Off,
            parameter_hints: ParameterHints::default(),
            hover: Hover::default(),
            inlay_hints: InlayHints::default(),
        }
    }
}
