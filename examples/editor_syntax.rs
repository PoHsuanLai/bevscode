//! Tree-sitter syntax highlighting example
//!
//! Demonstrates how to use tree-sitter for syntax highlighting in the code editor.
//! This example highlights Rust code using the tree-sitter-rust grammar.

use bevy::prelude::*;
use bevy_code_editor::prelude::*;

#[path = "support/editor_keymap.rs"]
mod editor_keymap;
#[cfg(feature = "lsp")]
#[path = "support/editor_lsp_keymap.rs"]
mod editor_lsp_keymap;
#[path = "support/open_link.rs"]
mod open_link;

fn main() {
    App::new()
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "Tree-sitter Syntax Highlighting Example".to_string(),
                        resolution: (1200, 800).into(),
                        ..default()
                    }),
                    ..default()
                })
                .set(bevy::asset::AssetPlugin {
                    file_path: "assets".into(),
                    ..default()
                }),
        )
        // bevy_code_editor adds no other crate's plugins: these are what it needs.
        .add_plugins(bevy_instanced_text::InstancedTextPlugins)
        .add_plugins(bevy_instanced_text_editor::InstancedTextEditPlugin)
        .add_plugins(bevy_tree_sitter::TreeSitterPlugin)
        .add_plugins(bevy::picking::cursor::CursorIconPlugin)
        .add_plugins(lsp_prerequisites)
        .add_observer(editor_keymap::editor_keymap)
        .add_observer(open_link::open_link)
        .add_plugins(CodeEditorPlugins)
        // Draws the gutter's icons and fold chevrons.
        .add_plugins(bevscode::BevscodePlugin)
        .add_systems(Startup, (setup_camera, spawn_editor))
        .add_systems(PostStartup, setup_editor_with_treesitter)
        .run();
}

fn spawn_editor(mut commands: Commands) {
    use bevy_code_editor::plugin::{
        DecorationKind, GlyphKind, GlyphMarker, GlyphMarkers, GutterDecorations, LineDecoration,
    };
    use bevy_code_editor::settings::{
        CursorLine, RenderLineHighlight, RenderSettings, RenderWhitespace, RulerOption,
    };

    bevy_code_editor::gutter::spawn_code_editor(
        &mut commands,
        Node {
            width: percent(100),
            height: percent(100),
            ..default()
        },
        (
            CodeEditor,
            Rulers(vec![
                RulerOption {
                    column: 80,
                    color: None,
                },
                RulerOption {
                    column: 120,
                    color: None,
                },
            ]),
            CursorLine {
                render_line_highlight: RenderLineHighlight::All,
                ..Default::default()
            },
            RenderSettings {
                render_whitespace: RenderWhitespace::All,
                ..Default::default()
            },
            // Soft wrap to the editor's width.
            TextLayout::default(),
            GlyphMarkers(vec![
                GlyphMarker {
                    line: 5,
                    kind: GlyphKind::Breakpoint,
                    color: Color::srgba(0.93, 0.36, 0.39, 1.0),
                },
                GlyphMarker {
                    line: 12,
                    kind: GlyphKind::DebugCurrent,
                    color: Color::srgba(0.40, 0.83, 0.40, 1.0),
                },
                GlyphMarker {
                    line: 18,
                    kind: GlyphKind::DiagnosticWarning,
                    color: Color::srgba(0.97, 0.69, 0.0, 1.0),
                },
            ]),
            GutterDecorations(vec![
                LineDecoration {
                    line: 3,
                    kind: DecorationKind::Added,
                    color: Color::srgb(0.32, 0.71, 0.45),
                },
                LineDecoration {
                    line: 4,
                    kind: DecorationKind::Modified,
                    color: Color::srgb(0.31, 0.55, 0.85),
                },
                LineDecoration {
                    line: 7,
                    kind: DecorationKind::Deleted,
                    color: Color::srgb(0.86, 0.31, 0.31),
                },
            ]),
        ),
    );
}

fn setup_camera(mut commands: Commands) {
    commands.spawn((
        Camera2d,
        Camera {
            clear_color: ClearColorConfig::Custom(bevy_code_editor::settings::DEFAULT_BACKGROUND),
            ..default()
        },
    ));
}

fn setup_editor_with_treesitter(
    mut commands: Commands,
    editor_query: Query<Entity, With<CodeEditor>>,
    asset_server: Res<AssetServer>,
    mut edit_queues: Query<&mut CodeEditQueue>,
) {
    let Ok(entity) = editor_query.single() else {
        return;
    };

    commands.entity(entity).insert((
        TextFont::from_font_size(14.0).with_font(asset_server.load("fonts/FiraMono-Regular.ttf")),
        MonoFontFaces::default().with_bold(asset_server.load("fonts/FiraMono-Medium.ttf")),
    ));

    let text = r#"// Rust syntax highlighting with tree-sitter
// See docs at https://bevyengine.org/learn/ for more.
// Long line to demonstrate soft-wrap: lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat.
use std::collections::HashMap;

/// A simple struct to demonstrate syntax highlighting
#[derive(Debug, Clone)]
pub struct Person {
    pub name: String,
    pub age: u32,
    tags: Vec<String>,
}

impl Person {
    /// Create a new person
    pub fn new(name: String, age: u32) -> Self {
        Self {
            name,
            age,
            tags: Vec::new(),
        }
    }

    /// Add a tag to the person
    pub fn add_tag(&mut self, tag: impl Into<String>) {
        self.tags.push(tag.into());
    }

    /// Check if person is an adult
    pub fn is_adult(&self) -> bool {
        self.age >= 18
    }
}

fn main() {
    let mut person = Person::new("Alice".to_string(), 25);
    person.add_tag("developer");
    person.add_tag("rust-enthusiast");

    println!("Person: {:?}", person);
    println!("Is adult: {}", person.is_adult());

    // HashMap example
    let mut scores = HashMap::new();
    scores.insert("Alice", 100);
    scores.insert("Bob", 85);

    for (name, score) in &scores {
        println!("{}: {}", name, score);
    }

    // Pattern matching
    match person.age {
        0..=17 => println!("Minor"),
        18..=65 => println!("Adult"),
        _ => println!("Senior"),
    }

    // Closure example
    let numbers = vec![1, 2, 3, 4, 5];
    let doubled: Vec<_> = numbers.iter().map(|x| x * 2).collect();
    println!("Doubled: {:?}", doubled);
}
"#;

    if let Ok(mut queue) = edit_queues.get_mut(entity) {
        queue.push(CodeEdit::SetText(text.to_string()));
    }

    commands.entity(entity).insert(TreeSitterGrammar::new(
        bevy_tree_sitter::grammars::rust::language().into(),
        bevy_tree_sitter::grammars::rust::HIGHLIGHTS_QUERY,
    ));
}

/// With the examples' `lsp` feature: the language-server adapter and its
/// keys (inert until an editor is attached to a server).
fn lsp_prerequisites(_app: &mut App) {
    #[cfg(feature = "lsp")]
    _app.add_plugins((bevy_lsp::LspPlugin, bevy_code_editor_lsp::EditorLspPlugin))
        .add_observer(editor_lsp_keymap::editor_lsp_keymap);
}
