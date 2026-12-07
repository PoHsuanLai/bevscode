//! LSP (Language Server Protocol) settings

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

/// Per-editor LSP settings: debounce timers, completion/hover UI behavior.
#[derive(Component, Clone, Debug, Serialize, Deserialize, Reflect)]
#[reflect(Component, Default, Debug)]
pub struct LspConfig {
    /// Auto-completion settings
    pub completion: CompletionConfig,

    /// Hover information settings
    pub hover: HoverConfig,

    /// Debounce before requesting `textDocument/documentHighlight` after
    /// the cursor stops moving. Wired into `request_document_highlights`.
    pub highlight_delay_ms: u64,

    /// Debounce before flushing `textDocument/didChange` after the buffer
    /// is edited. Lower values mean faster diagnostics; higher values mean
    /// fewer wasted server-side reparses.
    pub did_change_delay_ms: u64,

    /// Force full-document `textDocument/didChange` payloads instead of
    /// incremental ones. Useful as a recovery flag if a position-encoding
    /// bug ever surfaces in incremental sync. Default `false` (incremental).
    pub full_document_sync: bool,
}

impl Default for LspConfig {
    fn default() -> Self {
        Self {
            completion: CompletionConfig::default(),
            hover: HoverConfig::default(),
            highlight_delay_ms: 100,
            did_change_delay_ms: 150,
            full_document_sync: false,
        }
    }
}

/// Auto-completion settings
#[derive(Clone, Debug, Serialize, Deserialize, Reflect)]
#[reflect(Default, Debug)]
pub struct CompletionConfig {
    /// Enable auto-completion
    pub enabled: bool,

    /// Trigger characters that auto-open completion
    pub trigger_characters: Vec<String>,

    /// Minimum word length before auto-triggering completion
    pub min_word_length: usize,

    /// Maximum number of completion items to show
    pub max_items: usize,
}

/// Hover information settings
#[derive(Clone, Debug, Serialize, Deserialize, Reflect)]
#[reflect(Default, Debug)]
pub struct HoverConfig {
    /// Enable hover information
    pub enabled: bool,

    /// Delay before showing hover (milliseconds)
    pub delay_ms: u64,

    /// Dismiss-grace window after the pointer leaves the editor or the
    /// hover hot zone. The popup stays visible for this long so the
    /// user can move the cursor onto the popup chrome (e.g. to scroll
    /// long docs) without the popup vanishing under them.
    pub hiding_delay_ms: u32,
}

impl Default for CompletionConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            trigger_characters: vec![".".to_string(), "::".to_string()],
            min_word_length: 3,
            max_items: 10,
        }
    }
}

impl Default for HoverConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            delay_ms: 300,
            hiding_delay_ms: 300,
        }
    }
}

/// Per-entity LSP diagnostic colors.
#[derive(Component, Clone, Debug, Serialize, Deserialize, Reflect)]
#[reflect(Component, Default, Debug)]
pub struct DiagnosticColors {
    pub error: Color,
    pub warning: Color,
    pub info: Color,
    pub hint: Color,
}

impl Default for DiagnosticColors {
    fn default() -> Self {
        Self {
            error: Color::srgb_u8(245, 90, 90),
            warning: Color::srgb(0.918, 0.706, 0.282),
            info: Color::srgb(0.349, 0.706, 0.929),
            hint: Color::srgb(0.631, 0.631, 0.671),
        }
    }
}
