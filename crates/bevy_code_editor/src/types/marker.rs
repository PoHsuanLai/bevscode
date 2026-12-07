//! The `CodeEditor` marker and its required-component manifest.

use bevy::prelude::*;

/// Marker component for a code editor entity.
#[derive(Component, Clone, Copy, Debug, Default, Reflect)]
#[reflect(Component, Default, Debug, Clone)]
#[require(
    bevy_instanced_text_editor::TextEditor,
    // Soft wrap is off by default, as code editors do; set `TextLayout`'s
    // line breaking (and `TextWrap` for a column or indent) to wrap.
    bevy::text::TextLayout = bevy::text::TextLayout::no_wrap(),
    crate::types::brackets::BracketMatchState,
    crate::types::goto_line::GotoLineState,
    crate::context_menu::EditorContextMenu,
    // Appearance: Bevy's colour components, and the editor's decorations
    // derived from them (`settings::appearance`).
    bevy::ui::BackgroundColor = bevy::ui::BackgroundColor(crate::settings::DEFAULT_BACKGROUND),
    bevy::text::TextColor = bevy::text::TextColor(crate::settings::DEFAULT_FOREGROUND),
    bevy_instanced_text::TextCursorColor =
        bevy_instanced_text::TextCursorColor(crate::settings::DEFAULT_CARET),
    bevy_instanced_text::TextSelectionColor =
        bevy_instanced_text::TextSelectionColor(crate::settings::DEFAULT_SELECTION),
    crate::settings::EditorDecorationColors,
    crate::settings::Indentation,
    crate::settings::BracketConfig,
    crate::settings::CursorLine,
    crate::settings::Guides,
    crate::settings::Rulers,
    crate::settings::RenderSettings,
    crate::settings::Folding,
    crate::settings::AutoEdit,
    crate::settings::SelectionConfig,
    crate::settings::Misc,
    crate::settings::ScrollConfig,
    crate::plugin::ui_elements::ScrolledToCursor,
    bevy_instanced_text::MonoCellWidth =
        bevy_instanced_text::MonoCellWidth::from_font_size(crate::text_view::DEFAULT_CELL_FONT_PX),
    crate::types::fold::FoldState,
    crate::types::fold::FoldRanges,
    crate::input::handlers::folding::FoldTransitions,
    crate::plugin::cursor::LastCaretPosition,
    crate::display_map::plugin::StaleLineStyles,
    bevy_instanced_text::HiddenLines,
    bevy_instanced_text::LineStyles,
    crate::display_map::SyntaxLineStyles,
    crate::display_map::LineDecorations,
    crate::display_map::RowDecorations,
    crate::display_map::VisibleLines,
    crate::plugin::LinkRanges,
    crate::diagnostics::Diagnostics,
    crate::diagnostics::DiagnosticColors,
    crate::annotations::InlineAnnotations,
    crate::annotations::InlineAnnotationStyle,
    crate::highlights::RangeHighlights,
    crate::highlights::RangeHighlightColors,
    crate::plugin::HoveredLink,
    crate::plugin::GlyphMarkers,
    crate::plugin::GutterDecorations,
    crate::types::gutter::HoveredGutterLine,
    // The host's `CursorIconPlugin` (or Feathers) shows it while hovered;
    // `sync_entity_cursor` swaps it over links.
    bevy::picking::cursor::EntityCursor =
        bevy::picking::cursor::EntityCursor::System(bevy::window::SystemCursorIcon::Text)
)]
pub struct CodeEditor;

/// On an editor while a modal part of it (the LSP rename field) owns the
/// keyboard: the editor's queued commands are dropped, and commands that
/// open UI or move carets wait. The plugin of the modal part keeps it in
/// step with the part's state (`bevy_code_editor_lsp::lsp_ui::interceptors::sync_rename_modal`
/// for rename); another modal part does the same.
#[derive(Component, Default, Debug, Clone, Copy, Reflect)]
#[reflect(Component, Default, Debug)]
pub struct ModalOpen;
