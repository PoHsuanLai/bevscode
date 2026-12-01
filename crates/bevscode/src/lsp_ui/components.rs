//! Semantic LSP UI data components materialized by [`super::sync`].
//!
//! Host renderers (including [`crate::lsp_ui_tempera`]) query these components
//! and render them however they prefer. This module depends only on `bevy_ecs` /
//! editor data types — not on any specific UI toolkit.

use bevy::prelude::*;

use super::completion::{CompletionKind, UnifiedCompletionItem};

/// Trait implemented by per-popup semantic data components so both sync systems
/// and renderers can resolve the owning editor entity uniformly.
pub trait PopupData: Component {
    fn editor(&self) -> Entity;
}

/// Completion popup data. Hosts query this and render however they prefer.
#[derive(Component, Clone, Debug)]
pub struct CompletionPopupData {
    /// Owning editor entity.
    pub editor: Entity,
    /// 0-indexed buffer line of the cursor (anchor row).
    pub line: u32,
    /// 0-indexed character column of the cursor (anchor column).
    pub character: u32,
    pub items: Vec<CompletionItemData>,
    pub selected_index: usize,
    /// First visible item index.
    pub scroll_offset: usize,
    pub max_visible: usize,
    pub width: f32,
    pub height: f32,
    /// Docs for the selected item (raw markdown/text per LSP spec).
    pub selected_documentation: Option<String>,
}

impl PopupData for CompletionPopupData {
    fn editor(&self) -> Entity {
        self.editor
    }
}

#[derive(Clone, Debug)]
pub struct CompletionItemData {
    pub label: String,
    pub detail: Option<String>,
    pub kind: CompletionKind,
    pub is_word: bool,
    pub insert_text: String,
}

impl CompletionItemData {
    pub const fn kind_icon(&self) -> &'static str {
        self.kind.icon()
    }
}

impl From<&UnifiedCompletionItem> for CompletionItemData {
    fn from(item: &UnifiedCompletionItem) -> Self {
        Self {
            label: item.label().to_string(),
            detail: item.detail().map(str::to_owned),
            kind: item.kind(),
            is_word: item.is_word(),
            insert_text: item.insert_text().to_string(),
        }
    }
}

/// Hover popup data.
#[derive(Component, Clone, Debug)]
pub struct HoverPopupData {
    pub editor: Entity,
    /// 0-indexed buffer line of the trigger position.
    pub line: u32,
    /// 0-indexed character column of the trigger position.
    pub character: u32,
    pub content: String,
    pub width: f32,
    pub height: f32,
}

impl PopupData for HoverPopupData {
    fn editor(&self) -> Entity {
        self.editor
    }
}

/// Signature help popup data.
#[derive(Component, Clone, Debug)]
pub struct SignatureHelpPopupData {
    pub editor: Entity,
    /// 0-indexed buffer line of the cursor.
    pub line: u32,
    /// 0-indexed character column of the cursor.
    pub character: u32,
    /// Signature label text.
    pub label: String,
    /// Active parameter index (for highlighting).
    pub active_parameter: usize,
    /// Validated UTF-8 byte ranges `(start, end)` within `label` for each parameter.
    pub parameter_ranges: Vec<(usize, usize)>,
    /// Total number of signatures (for "1/3" indicator).
    pub total_signatures: usize,
    /// Current signature index.
    pub current_index: usize,
    pub width: f32,
    pub height: f32,
}

impl PopupData for SignatureHelpPopupData {
    fn editor(&self) -> Entity {
        self.editor
    }
}

/// Semantic category for a code action item.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CodeActionCategory {
    QuickFix,
    Refactor,
    Source,
    Command,
    Other,
}

impl CodeActionCategory {
    pub const fn icon(self) -> &'static str {
        match self {
            Self::QuickFix => "🔧",
            Self::Refactor => "✨",
            Self::Source => "📁",
            Self::Command => "⚡",
            Self::Other => "💡",
        }
    }
}

/// Code actions popup data.
#[derive(Component, Clone, Debug)]
pub struct CodeActionsPopupData {
    pub editor: Entity,
    /// 0-indexed buffer line of the cursor.
    pub line: u32,
    /// 0-indexed character column of the cursor.
    pub character: u32,
    pub actions: Vec<CodeActionItemData>,
    pub selected_index: usize,
    pub width: f32,
    pub height: f32,
}

impl PopupData for CodeActionsPopupData {
    fn editor(&self) -> Entity {
        self.editor
    }
}

#[derive(Clone, Debug)]
pub struct CodeActionItemData {
    pub title: String,
    pub category: CodeActionCategory,
    pub is_preferred: bool,
}

impl CodeActionItemData {
    pub const fn icon(&self) -> &'static str {
        self.category.icon()
    }
}

/// Inline rename popup data.
#[derive(Component, Clone, Debug)]
pub struct RenamePopupData {
    pub editor: Entity,
    /// 0-indexed buffer line of the symbol start.
    pub line: u32,
    /// 0-indexed character column of the symbol start (buffer chars).
    pub character: u32,
    /// Current input text.
    pub text: String,
    /// Original symbol text.
    pub original_text: String,
    /// Cursor position in input (char offset).
    pub cursor_position: usize,
    pub width: f32,
    pub height: f32,
}

impl PopupData for RenamePopupData {
    fn editor(&self) -> Entity {
        self.editor
    }
}

/// Semantic data for a single inlay hint.
///
/// `character` stays in the LSP server's negotiated position encoding and is
/// decoded against `LspServerCapabilities::position_encoding()` during splice.
#[derive(Component, Clone, Debug)]
pub struct InlayHintData {
    pub editor: Entity,
    pub label: String,
    pub kind: InlayHintKind,
    /// 0-indexed buffer line.
    pub line: u32,
    /// 0-indexed column in the server's negotiated position encoding.
    pub character: u32,
}

/// Kind of inlay hint (for styling).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InlayHintKind {
    Type,
    Parameter,
    Other,
}

/// Semantic data for a single document highlight in UTF-8 line byte coordinates.
#[derive(Component, Clone, Debug)]
pub struct DocumentHighlightData {
    pub editor: Entity,
    /// 0-indexed buffer line.
    pub line: u32,
    /// 0-indexed start byte offset within `line`.
    pub start_byte: usize,
    /// Exclusive end byte offset within `line`, or `None` to highlight to end-of-line.
    pub end_byte: Option<usize>,
    /// `true` for write references, `false` for read references.
    pub is_write: bool,
}

/// Theme colors and scale for inline LSP decorations (inlay hints and document highlights).
#[derive(Resource, Clone, Debug)]
pub struct InlineDecorationsTheme {
    pub inlay_type: Color,
    pub inlay_parameter: Color,
    pub inlay_other: Color,
    pub inlay_font_scale: f32,
    pub highlight_read: Color,
    pub highlight_write: Color,
}

impl Default for InlineDecorationsTheme {
    fn default() -> Self {
        Self {
            inlay_type: Color::srgba(0.5, 0.7, 0.9, 0.7),
            inlay_parameter: Color::srgba(0.7, 0.6, 0.9, 0.7),
            inlay_other: Color::srgba(0.6, 0.6, 0.6, 0.7),
            inlay_font_scale: 0.85,
            highlight_read: Color::srgba(0.5, 0.6, 0.8, 0.25),
            highlight_write: Color::srgba(0.8, 0.5, 0.3, 0.3),
        }
    }
}
