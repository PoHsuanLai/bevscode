//! Scene functions assembling the unstyled widgets, themed (design D12).

use bevy::prelude::*;
use bevy::scene::{bsn, Scene};
use bevy_code_editor::settings::DEFAULT_BACKGROUND;
use bevy_markdown::MarkdownSource;

use crate::sync::{ThemedBackground, ThemedEditor, ThemedMarkdown};
use crate::tokens;

/// A themed code editor with the standard gutter:
/// [`bevy_code_editor::gutter::code_editor`]'s row of `GlyphMargin`,
/// `LineNumbers`, `FoldGutter`, `ChangeBars` and `GutterSeparator`, then
/// the `CodeEditor` (named `CodeEditor`), coloured from the theme. `editor`
/// adds to the editor: its text, grammar, settings (`()` for none). Size
/// the row by patching its `Node` after including the scene.
///
/// ```rust,no_run
/// # use bevy::prelude::*;
/// # use bevy::scene::bsn;
/// # use bevy_code_editor::prelude::{GrammarName, TextSource};
/// # fn setup(mut commands: Commands) {
/// commands.spawn_scene(bsn! {
///     @bevscode::code_editor(bsn! { TextSource("fn main() {}\n") GrammarName("rust") })
///     Node { width: percent(100), height: percent(100) }
/// });
/// # }
/// ```
pub fn code_editor(editor: impl Scene) -> impl Scene {
    bsn! {
        @bevy_code_editor::gutter::code_editor(bsn! { ThemedEditor @editor })
        // Behind the gutter parts, which have no background of their own.
        ThemedBackground {
            token: tokens::EDITOR_BG,
            fallback: DEFAULT_BACKGROUND,
        }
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
