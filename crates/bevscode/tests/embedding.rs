//! The styled layer: theme tokens reach the widgets, missing tokens fall
//! back to the widgets' own colours, the scenes assemble the parts, and
//! only this crate depends on Feathers.

use std::path::Path;
use std::process::Command;

use bevscode::tokens;
use bevscode::{BevscodePlugin, ThemedEditor, ThemedMarkdown};
use bevy::feathers::dark_theme::create_dark_theme;
use bevy::feathers::palette;
use bevy::feathers::theme::{SurfaceLevel, ThemeContext, ThemeProps, UiTheme};
use bevy::feathers::tokens::semantic;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy_code_editor::diagnostics::DiagnosticColors;
use bevy_code_editor::gutter::{EditorPartOf, LineNumbers};
use bevy_code_editor::prelude::CodeEditor;
use bevy_code_editor::settings::{
    EditorDecorationColors, SyntaxColors, DEFAULT_BACKGROUND, DEFAULT_FOREGROUND,
};
use bevy_instanced_text::TextSelectionColor;
use bevy_markdown::{CodeColors, Markdown, MarkdownColors, MarkdownSource};

fn app(theme: ThemeProps) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        bevy::asset::AssetPlugin::default(),
        bevy::scene::ScenePlugin,
    ))
    .insert_resource(UiTheme(theme))
    .add_plugins(BevscodePlugin);
    app.finish();
    app
}

fn pane_body() -> Color {
    create_dark_theme().semantic_base[&semantic::SURFACE_PANE_BODY]
}

fn text_default() -> Color {
    create_dark_theme().semantic_base[&semantic::TEXT_DEFAULT]
}

#[test]
fn the_dark_theme_styles_a_marked_editor() {
    let mut app = app(bevscode::dark_theme());
    let editor = app.world_mut().spawn((CodeEditor, ThemedEditor)).id();
    app.update();
    let world = app.world();
    assert_eq!(world.get::<BackgroundColor>(editor).unwrap().0, pane_body());
    assert_eq!(world.get::<TextColor>(editor).unwrap().0, text_default());
    assert_eq!(
        world.get::<TextSelectionColor>(editor).unwrap().0,
        palette::ACCENT.with_alpha(0.35)
    );
    // Decorations stay derived: the extension sets none of them.
    assert_eq!(
        world.get::<EditorDecorationColors>(editor).unwrap(),
        &EditorDecorationColors::default()
    );
    let syntax = world.get::<SyntaxColors>(editor).unwrap();
    assert_eq!(
        syntax.color_for("keyword"),
        SyntaxColors::dark().color_for("keyword")
    );
    assert_eq!(
        syntax.color_for("conditional"),
        SyntaxColors::dark().color_for("keyword")
    );
}

#[test]
fn an_unmarked_editor_is_left_alone() {
    let mut app = app(bevscode::dark_theme());
    let editor = app.world_mut().spawn(CodeEditor).id();
    app.update();
    let world = app.world();
    assert_eq!(
        world.get::<BackgroundColor>(editor).unwrap().0,
        DEFAULT_BACKGROUND
    );
    assert!(world.get::<SyntaxColors>(editor).is_none());
}

/// A theme written without bevscode's tokens (Feathers' own dark theme)
/// leaves the widget's colours, not fuchsia.
#[test]
fn missing_tokens_fall_back_to_the_widget() {
    let mut app = app(create_dark_theme());
    let editor = app.world_mut().spawn((CodeEditor, ThemedEditor)).id();
    let view = app.world_mut().spawn((Markdown, ThemedMarkdown)).id();
    app.update();
    let world = app.world();
    assert_eq!(
        world.get::<BackgroundColor>(editor).unwrap().0,
        DEFAULT_BACKGROUND
    );
    assert_eq!(
        world.get::<TextColor>(editor).unwrap().0,
        DEFAULT_FOREGROUND
    );
    assert_eq!(
        world.get::<DiagnosticColors>(editor).unwrap(),
        &DiagnosticColors::default()
    );
    assert!(world.get::<SyntaxColors>(editor).is_none());
    assert_eq!(world.get::<TextColor>(view).unwrap(), &TextColor::default());
    assert!(world.get::<CodeColors>(view).is_none());
}

#[test]
fn a_theme_change_restyles_and_undoes() {
    let mut app = app(bevscode::dark_theme());
    let editor = app.world_mut().spawn((CodeEditor, ThemedEditor)).id();
    app.update();
    assert!(app.world().get::<SyntaxColors>(editor).is_some());

    // A theme with a decoration token and no syntax tokens.
    let red = Color::srgb(1.0, 0.0, 0.0);
    let theme = ThemeProps::new_non_contextual(HashMap::from([(tokens::EDITOR_LINE_NUMBERS, red)]));
    app.world_mut().insert_resource(UiTheme(theme));
    app.update();
    let world = app.world();
    assert_eq!(
        world
            .get::<EditorDecorationColors>(editor)
            .unwrap()
            .line_numbers,
        Some(red)
    );
    assert!(world.get::<SyntaxColors>(editor).is_none());
    assert_eq!(
        world.get::<BackgroundColor>(editor).unwrap().0,
        DEFAULT_BACKGROUND
    );
}

/// Feathers propagates `ThemeContext` from containers; a context with its
/// own colours restyles the widget.
#[test]
fn the_surface_context_picks_overrides() {
    let raised = Color::srgb(0.3, 0.3, 0.3);
    let mut theme = bevscode::dark_theme();
    theme.semantic_overrides.insert(
        SurfaceLevel::Highest,
        HashMap::from([(semantic::SURFACE_PANE_BODY, raised)]),
    );
    let mut app = app(theme);
    let editor = app.world_mut().spawn((CodeEditor, ThemedEditor)).id();
    app.update();
    assert_eq!(
        app.world().get::<BackgroundColor>(editor).unwrap().0,
        pane_body()
    );
    app.world_mut()
        .entity_mut(editor)
        .insert(ThemeContext(SurfaceLevel::Highest));
    app.update();
    assert_eq!(
        app.world().get::<BackgroundColor>(editor).unwrap().0,
        raised
    );
}

#[test]
fn the_dark_theme_styles_a_marked_markdown_view() {
    let link = Color::srgb(0.2, 0.8, 0.4);
    let mut theme = bevscode::dark_theme();
    theme.token_assignments.insert(
        tokens::MARKDOWN_LINK,
        bevy::feathers::theme::SemanticToken::new_static("test.link"),
    );
    theme.semantic_base.insert(
        bevy::feathers::theme::SemanticToken::new_static("test.link"),
        link,
    );
    let mut app = app(theme);
    let view = app.world_mut().spawn((Markdown, ThemedMarkdown)).id();
    app.update();
    let world = app.world();
    assert_eq!(world.get::<TextColor>(view).unwrap().0, text_default());
    let colors = world.get::<MarkdownColors>(view).unwrap();
    assert_eq!(colors.link, Some(link));
    assert_eq!(colors.code_bg, None);
    let code = world.get::<CodeColors>(view).unwrap();
    assert_eq!(
        Some(code.keyword),
        SyntaxColors::dark().color_for("keyword")
    );
    assert_eq!(Some(code.string), SyntaxColors::dark().color_for("string"));
}

#[test]
fn extending_keeps_the_hosts_tokens() {
    let mut props = create_dark_theme();
    props
        .token_assignments
        .insert(tokens::EDITOR_BG, semantic::SURFACE_WINDOW);
    bevscode::extend_dark_theme(&mut props);
    assert_eq!(
        props.token_assignments[&tokens::EDITOR_BG],
        semantic::SURFACE_WINDOW
    );
    assert_eq!(
        props.token_assignments[&tokens::EDITOR_TEXT],
        semantic::TEXT_DEFAULT
    );
}

#[test]
fn the_code_editor_scene_links_its_parts() {
    let mut app = app(bevscode::dark_theme());
    let row = app
        .world_mut()
        .spawn_scene(bevscode::code_editor())
        .unwrap()
        .id();
    app.update();
    let world = app.world();
    let children: Vec<Entity> = world.get::<Children>(row).unwrap().to_vec();
    assert_eq!(children.len(), 6);
    let editor = *children.last().unwrap();
    assert!(world.get::<CodeEditor>(editor).is_some());
    assert!(world.get::<ThemedEditor>(editor).is_some());
    for part in &children[..5] {
        assert_eq!(
            world.get::<EditorPartOf>(*part),
            Some(&EditorPartOf(editor))
        );
    }
    assert!(world.get::<LineNumbers>(children[1]).is_some());
    assert_eq!(world.get::<BackgroundColor>(editor).unwrap().0, pane_body());
}

#[test]
fn the_markdown_scene_is_a_themed_view() {
    let mut app = app(bevscode::dark_theme());
    let view = app
        .world_mut()
        .spawn_scene(bevscode::markdown("# Hello"))
        .unwrap()
        .id();
    app.update();
    let world = app.world();
    assert_eq!(
        world.get::<MarkdownSource>(view),
        Some(&MarkdownSource("# Hello".into()))
    );
    assert!(world.get::<Markdown>(view).is_some());
    assert_eq!(world.get::<TextColor>(view).unwrap().0, text_default());
}

#[test]
#[should_panic(expected = "FeathersPlugins")]
fn the_plugin_names_feathers_when_the_theme_is_missing() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, BevscodePlugin));
    app.finish();
}

/// The layering rule (design §3): no workspace crate but this one depends
/// on Feathers, and nothing depends on the crates the styled layer
/// replaced.
#[test]
fn only_bevscode_depends_on_feathers() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let cargo = |args: &[&str]| -> String {
        let output = Command::new(env!("CARGO"))
            .args(args)
            .arg("--offline")
            .current_dir(&root)
            .output()
            .expect("run cargo");
        assert!(
            output.status.success(),
            "cargo {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    };
    let tree = |package: &str| {
        cargo(&[
            "tree",
            "-p",
            package,
            "--all-features",
            "-e",
            "normal,build",
            "--prefix",
            "none",
            "-f",
            "{p}",
        ])
    };
    let depends_on = |tree: &str, name: &str| {
        tree.lines()
            .any(|line| line.split(' ').next() == Some(name))
    };

    let metadata: serde_json::Value =
        serde_json::from_str(&cargo(&["metadata", "--format-version", "1", "--no-deps"])).unwrap();
    let crates_dir = root.join("crates").canonicalize().unwrap();
    let crates: Vec<String> = metadata["packages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| {
            Path::new(p["manifest_path"].as_str().unwrap())
                .canonicalize()
                .unwrap()
                .starts_with(&crates_dir)
        })
        .map(|p| p["name"].as_str().unwrap().to_string())
        .collect();
    assert!(crates.iter().any(|c| c == "bevy_code_editor"), "{crates:?}");

    assert!(depends_on(&tree("bevscode"), "bevy_feathers"));
    for name in crates.iter().filter(|c| *c != "bevscode") {
        assert!(
            !depends_on(&tree(name), "bevy_feathers"),
            "{name} depends on bevy_feathers; only bevscode may"
        );
    }

    let workspace = cargo(&[
        "tree",
        "--workspace",
        "--all-features",
        "-e",
        "normal,build,dev",
        "--prefix",
        "none",
        "-f",
        "{p}",
    ]);
    for gone in ["tempera", "bevy_resvg", "bevy_ui_text_input"] {
        assert!(!depends_on(&workspace, gone), "something depends on {gone}");
    }
}
