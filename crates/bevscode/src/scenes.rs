//! Scene functions assembling the unstyled widgets, themed (design D12).

use bevy::prelude::*;
use bevy::scene::{bsn, Scene};
use bevy_code_editor::gutter::{
    ChangeBars, EditorPartOf, FoldGutter, GlyphMargin, GutterSeparator, LineNumbers,
};
use bevy_code_editor::prelude::CodeEditor;
use bevy_code_editor::settings::DEFAULT_BACKGROUND;
use bevy_markdown::MarkdownSource;

use crate::sync::{ThemedBackground, ThemedEditor, ThemedMarkdown};
use crate::tokens;

/// A themed code editor with the standard gutter: a row of `GlyphMargin`,
/// `LineNumbers`, `FoldGutter`, `ChangeBars` and `GutterSeparator`, then
/// the `CodeEditor` (named `editor`). Size the row like any node.
///
/// ```rust,no_run
/// # use bevy::prelude::*;
/// # fn setup(mut commands: Commands) {
/// commands.spawn_scene(bevscode::code_editor());
/// # }
/// ```
pub fn code_editor() -> impl Scene {
    bsn! {
        Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Stretch,
        }
        // The gutter parts have no background of their own.
        ThemedBackground {
            token: tokens::EDITOR_BG,
            fallback: DEFAULT_BACKGROUND,
        }
        Children [
            GlyphMargin EditorPartOf(#editor)
            --
            LineNumbers EditorPartOf(#editor)
            --
            FoldGutter EditorPartOf(#editor)
            --
            ChangeBars EditorPartOf(#editor)
            --
            GutterSeparator EditorPartOf(#editor)
            --
            #editor
            CodeEditor
            ThemedEditor
            Node {
                flex_grow: 1.0,
                min_width: px(0),
                padding: UiRect {
                    left: px(4),
                    top: px(10),
                },
            }
        ]
    }
}

/// A themed markdown view of `source`.
///
/// ```rust,no_run
/// # use bevy::prelude::*;
/// # fn setup(mut commands: Commands) {
/// commands.spawn_scene(bevscode::markdown("# Hello"));
/// # }
/// ```
pub fn markdown(source: impl Into<String>) -> impl Scene {
    let source: String = source.into();
    bsn! {
        MarkdownSource(source)
        ThemedMarkdown
    }
}
