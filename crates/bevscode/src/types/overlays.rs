//! Per-editor overlay rect batches, one component per visual layer. Each holds
//! the `RowRect`s a producer system emits; `merge_overlay_components` folds
//! them into the engine's draw lists.

use bevy::prelude::*;
use bevy_instanced_text::RowRect;

#[derive(Component, Default, Clone, Reflect)]
#[reflect(Component, Default)]
pub struct SelectionRects(pub Vec<RowRect>);

#[derive(Component, Default, Clone, Reflect)]
#[reflect(Component, Default)]
pub struct IndentGuideRects(pub Vec<RowRect>);

#[derive(Component, Default, Clone, Reflect)]
#[reflect(Component, Default)]
pub struct RulerRects(pub Vec<RowRect>);

#[derive(Component, Default, Clone, Reflect)]
#[reflect(Component, Default)]
pub struct FoldHighlightRects(pub Vec<RowRect>);

#[derive(Component, Default, Clone, Reflect)]
#[reflect(Component, Default)]
pub struct CaretRects(pub Vec<RowRect>);

#[derive(Component, Default, Clone, Reflect)]
#[reflect(Component, Default)]
pub struct CursorLineRects(pub Vec<RowRect>);

#[derive(Component, Default, Clone, Reflect)]
#[reflect(Component, Default)]
pub struct BracketMatchRects(pub Vec<RowRect>);

#[derive(Component, Default, Clone, Reflect)]
#[reflect(Component, Default)]
pub struct WhitespaceRects(pub Vec<RowRect>);

/// Wavy underlines for diagnostics, drawn over the text. Written by a
/// diagnostics provider (with the `lsp` feature, from the language
/// server's diagnostics).
#[derive(Component, Default, Clone, Reflect)]
#[reflect(Component, Default)]
pub struct DiagnosticUnderlineRects(pub Vec<RowRect>);

/// Bands under the occurrences of the symbol at the caret (read/write
/// highlights). Written by a highlight provider (with the `lsp` feature,
/// the language server's document highlights).
#[derive(Component, Default, Clone, PartialEq, Reflect)]
#[reflect(Component, Default)]
pub struct DocumentHighlightRects(pub Vec<RowRect>);
