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

#[path = "embedding/context_menu.rs"]
mod context_menu;
#[cfg(feature = "lsp")]
#[path = "embedding/hover_text.rs"]
mod hover_text;
#[cfg(feature = "lsp")]
#[path = "embedding/popups.rs"]
mod popups;

fn app(theme: ThemeProps) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        bevy::asset::AssetPlugin::default(),
        bevy::scene::ScenePlugin,
    ))
    .insert_resource(UiTheme(theme))
    .add_plugins((bevy_markdown::BevyMarkdownPlugin, BevscodePlugin));
    app.add_plugins((
        bevy::ui_widgets::popover::PopoverPlugin,
        bevy::ui_widgets::MenuPlugin,
        bevy::ui_widgets::ButtonPlugin,
    ))
    // Bevy's menus need it (`InputFocusPlugin`).
    .init_resource::<bevy::input_focus::InputFocus>()
    // The scenes load Feathers' Fira Mono.
    .init_asset::<bevy::text::Font>();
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
    // The accent at 35% as it looks over the pane, not as a raw alpha
    // (which Bevy's linear blending would show much stronger).
    assert_eq!(
        world.get::<TextSelectionColor>(editor).unwrap().0,
        bevy_code_editor::settings::tint(pane_body(), palette::ACCENT, 0.35)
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
        .spawn_scene(bevscode::code_editor(()))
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
    // The row behind the gutter has the editor's colour.
    assert_eq!(world.get::<BackgroundColor>(row).unwrap().0, pane_body());
    assert_eq!(world.get::<BackgroundColor>(editor).unwrap().0, pane_body());
    assert_eq!(
        world.get::<bevy::text::LineHeight>(editor),
        Some(&bevscode::LINE_HEIGHT)
    );
    // In Feathers' Fira Mono.
    let mono: Handle<bevy::text::Font> = world
        .resource::<AssetServer>()
        .load(bevy::feathers::constants::fonts::MONO);
    assert_eq!(
        world.get::<TextFont>(editor).unwrap().font,
        bevy::text::FontSource::Handle(mono)
    );
}

/// The editor's own scene can set another line height.
#[test]
fn the_editor_scene_overrides_the_line_height() {
    use bevy::text::LineHeight;
    const TIGHT: LineHeight = LineHeight::RelativeToFont(1.2);
    let mut app = app(bevscode::dark_theme());
    app.world_mut()
        .spawn_scene(bevscode::code_editor(bevy::scene::bsn! { TIGHT }))
        .unwrap();
    app.update();
    let world = app.world_mut();
    let heights: Vec<LineHeight> = world
        .query_filtered::<&LineHeight, With<CodeEditor>>()
        .iter(world)
        .copied()
        .collect();
    assert_eq!(heights, [TIGHT]);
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

/// Without Feathers the plugin inits an empty theme, so a theme the app
/// inserts later (from `Startup`, say) still applies.
#[test]
fn a_theme_inserted_after_startup_applies() {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        bevy_markdown::BevyMarkdownPlugin,
        BevscodePlugin,
        bevy::ui_widgets::popover::PopoverPlugin,
        bevy::ui_widgets::MenuPlugin,
        bevy::ui_widgets::ButtonPlugin,
    ))
    // Bevy's menus need it (`InputFocusPlugin`).
    .init_resource::<bevy::input_focus::InputFocus>();
    app.finish();
    let editor = app.world_mut().spawn((CodeEditor, ThemedEditor)).id();
    app.update();
    assert_eq!(
        app.world().get::<BackgroundColor>(editor).unwrap().0,
        DEFAULT_BACKGROUND
    );
    app.world_mut()
        .insert_resource(UiTheme(bevscode::dark_theme()));
    app.update();
    assert_eq!(
        app.world().get::<BackgroundColor>(editor).unwrap().0,
        pane_body()
    );
}

/// A theme with only the keyword token keeps the light preset's separate
/// control-flow colour.
#[test]
fn one_syntax_token_keeps_the_presets_other_colours() {
    let blue = Color::srgb(0.0, 0.0, 0.8);
    let theme = ThemeProps::new_non_contextual(HashMap::from([
        (tokens::EDITOR_BG, Color::WHITE),
        (tokens::SYNTAX_KEYWORD, blue),
    ]));
    let mut app = app(theme);
    let editor = app.world_mut().spawn((CodeEditor, ThemedEditor)).id();
    app.update();
    let syntax = app.world().get::<SyntaxColors>(editor).unwrap();
    assert_eq!(syntax.color_for("keyword"), Some(blue));
    assert_eq!(
        syntax.color_for("conditional"),
        SyntaxColors::light().color_for("conditional")
    );
    assert_ne!(syntax.color_for("conditional"), Some(blue));
}

/// Leaving a container (its `ThemeContext` removed) goes back to the base
/// surface's colours.
#[test]
fn losing_the_surface_context_restyles() {
    let raised = Color::srgb(0.3, 0.3, 0.3);
    let mut theme = bevscode::dark_theme();
    theme.semantic_overrides.insert(
        SurfaceLevel::Highest,
        HashMap::from([(semantic::SURFACE_PANE_BODY, raised)]),
    );
    let mut app = app(theme);
    let editor = app
        .world_mut()
        .spawn((
            CodeEditor,
            ThemedEditor,
            ThemeContext(SurfaceLevel::Highest),
        ))
        .id();
    app.update();
    assert_eq!(
        app.world().get::<BackgroundColor>(editor).unwrap().0,
        raised
    );
    app.world_mut().entity_mut(editor).remove::<ThemeContext>();
    app.update();
    assert_eq!(
        app.world().get::<BackgroundColor>(editor).unwrap().0,
        pane_body()
    );
}

/// The layering rule (design §3): no workspace crate but the styled ones
/// depends on Feathers, and nothing depends on the crates the styled layer
/// replaced. Read from the manifests (`cargo metadata --no-deps`, no
/// network) and `Cargo.lock`.
#[test]
fn only_the_styled_crates_depend_on_feathers() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .current_dir(&root)
        .output()
        .expect("run cargo metadata");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let metadata: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let packages = metadata["packages"].as_array().unwrap();
    let crates_dir = root.join("crates").canonicalize().unwrap();
    let in_crates = |p: &serde_json::Value| {
        Path::new(p["manifest_path"].as_str().unwrap())
            .canonicalize()
            .unwrap()
            .starts_with(&crates_dir)
    };
    // Normal and build dependencies (dev-dependencies don't ship).
    let shipped = |p: &serde_json::Value| -> Vec<serde_json::Value> {
        p["dependencies"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|d| d["kind"].as_str() != Some("dev"))
            .cloned()
            .collect()
    };
    let feathers_directly = |p: &serde_json::Value| {
        shipped(p).iter().any(|d| {
            let name = d["name"].as_str().unwrap();
            name == "bevy_feathers"
                || (name == "bevy"
                    && d["features"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|f| f.as_str() == Some("bevy_feathers")))
        })
    };
    // Through other workspace crates too: grow the set to a fixed point.
    let mut reach: Vec<&str> = packages
        .iter()
        .filter(|p| feathers_directly(p))
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    loop {
        let more: Vec<&str> = packages
            .iter()
            .map(|p| p["name"].as_str().unwrap())
            .filter(|name| !reach.contains(name))
            .filter(|name| {
                let package = packages.iter().find(|p| p["name"] == *name).unwrap();
                shipped(package)
                    .iter()
                    .any(|d| reach.contains(&d["name"].as_str().unwrap()))
            })
            .collect();
        if more.is_empty() {
            break;
        }
        reach.extend(more);
    }

    assert!(reach.contains(&"bevscode"));
    let crates: Vec<&str> = packages
        .iter()
        .filter(|p| in_crates(p))
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert!(crates.contains(&"bevy_code_editor"), "{crates:?}");
    // The styled crates: bevscode, and bevscode_terminal for the terminal,
    // which a published bevscode can't depend on.
    let styled = ["bevscode", "bevscode_terminal"];
    for name in crates.iter().filter(|c| !styled.contains(c)) {
        assert!(
            !reach.contains(name),
            "{name} depends on bevy_feathers; only {styled:?} may"
        );
    }

    let lock = std::fs::read_to_string(root.join("Cargo.lock")).unwrap();
    for gone in ["tempera", "bevy_resvg", "bevy_ui_text_input"] {
        assert!(
            !lock.contains(&format!("name = \"{gone}\"\n")),
            "something depends on {gone}"
        );
    }
}

/// An app with image assets, so the gutter icons load, and a fixed frame
/// time for the chevron's turn.
fn app_with_images() -> App {
    let mut app = app(bevscode::dark_theme());
    app.init_asset::<Image>()
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_millis(40),
        ));
    app
}

#[test]
fn a_gutter_icon_gets_its_image_and_tint() {
    use bevy_code_editor::plugin::{GlyphKind, GutterIcon, GutterIconKind};
    let mut app = app_with_images();
    let red = Color::srgb(1.0, 0.0, 0.0);
    let icon = app
        .world_mut()
        .spawn(GutterIcon {
            line: 3,
            kind: GutterIconKind::Glyph(GlyphKind::DiagnosticError),
            color: red,
        })
        .id();
    app.update();
    let atlas = app
        .world()
        .resource::<bevscode::gutter::IconAtlas>()
        .clone();
    let image = app.world().get::<ImageNode>(icon).unwrap();
    assert_eq!(image.image, atlas.diag_error);
    assert_eq!(image.color, red);

    app.world_mut().get_mut::<GutterIcon>(icon).unwrap().kind = GutterIconKind::Deleted;
    app.update();
    assert_eq!(
        app.world().get::<ImageNode>(icon).unwrap().image,
        atlas.diff_removed
    );
}

/// A fold toggle's chevron starts turned to its state and turns over a
/// few frames when the toggle's `Checked` goes.
#[test]
fn a_fold_chevron_turns_with_its_toggle() {
    use bevscode::gutter::ChevronTurn;
    use bevy::ui::{Checked, UiTransform};
    use bevy_code_editor::plugin::GutterFoldChevron;
    let mut app = app_with_images();
    let toggle = app
        .world_mut()
        .spawn((
            GutterFoldChevron {
                line: 1,
                color: Color::WHITE,
            },
            Checked,
        ))
        .id();
    app.update();
    let atlas = app
        .world()
        .resource::<bevscode::gutter::IconAtlas>()
        .clone();
    assert_eq!(
        app.world().get::<ImageNode>(toggle).unwrap().image,
        atlas.chevron_down
    );
    assert_eq!(app.world().get::<ChevronTurn>(toggle).unwrap().angle(), 0.0);

    app.world_mut().entity_mut(toggle).remove::<Checked>();
    app.update();
    let midway = app.world().get::<ChevronTurn>(toggle).unwrap().angle();
    assert!(
        midway < 0.0 && midway > -std::f32::consts::FRAC_PI_2,
        "{midway}"
    );
    for _ in 0..5 {
        app.update();
    }
    let turned = app.world().get::<ChevronTurn>(toggle).unwrap().angle();
    assert!(
        (turned + std::f32::consts::FRAC_PI_2).abs() < 1e-4,
        "{turned}"
    );
    assert_eq!(
        app.world().get::<UiTransform>(toggle).unwrap().rotation,
        Rot2::radians(turned)
    );
}

/// Toggling again mid-turn continues from where the chevron is, and a
/// toggle reused for another line snaps instead of turning.
#[test]
fn a_chevron_retargets_mid_turn_and_snaps_on_a_new_line() {
    use bevscode::gutter::ChevronTurn;
    use bevy::ui::{Checked, UiTransform};
    use bevy_code_editor::plugin::GutterFoldChevron;
    let mut app = app_with_images();
    let toggle = app
        .world_mut()
        .spawn((
            GutterFoldChevron {
                line: 1,
                color: Color::WHITE,
            },
            Checked,
        ))
        .id();
    app.update();
    app.world_mut().entity_mut(toggle).remove::<Checked>();
    app.update();
    let midway = app.world().get::<ChevronTurn>(toggle).unwrap().angle();
    assert!(midway < 0.0, "{midway}");

    // Back to expanded: the next frame starts from `midway`, not from −π/2.
    app.world_mut().entity_mut(toggle).insert(Checked);
    app.update();
    let back = app.world().get::<ChevronTurn>(toggle).unwrap().angle();
    assert!(back > midway && back < 0.0, "{midway} → {back}");
    for _ in 0..5 {
        app.update();
    }
    assert_eq!(app.world().get::<ChevronTurn>(toggle).unwrap().angle(), 0.0);

    // Reused for a folded line: drawn folded at once.
    app.world_mut()
        .entity_mut(toggle)
        .remove::<Checked>()
        .insert(GutterFoldChevron {
            line: 10,
            color: Color::WHITE,
        });
    app.update();
    let snapped = app.world().get::<ChevronTurn>(toggle).unwrap().angle();
    assert_eq!(snapped, -std::f32::consts::FRAC_PI_2);
    assert_eq!(
        app.world().get::<UiTransform>(toggle).unwrap().rotation,
        Rot2::radians(snapped)
    );
}

/// A toggle that already has an `ImageNode` still gets a turning chevron.
#[test]
fn a_toggle_with_its_own_image_still_turns() {
    use bevscode::gutter::ChevronTurn;
    use bevy_code_editor::plugin::GutterFoldChevron;
    let mut app = app_with_images();
    let toggle = app
        .world_mut()
        .spawn((
            GutterFoldChevron {
                line: 1,
                color: Color::WHITE,
            },
            ImageNode::default(),
        ))
        .id();
    app.update();
    assert!(app.world().get::<ChevronTurn>(toggle).is_some());
}

/// Image assets added after startup still get the gutter its icons.
#[test]
fn icons_load_when_image_assets_arrive_late() {
    let mut app = app(bevscode::dark_theme());
    app.update();
    assert!(!app
        .world()
        .contains_resource::<bevscode::gutter::IconAtlas>());
    app.init_asset::<Image>();
    app.update();
    assert!(app
        .world()
        .contains_resource::<bevscode::gutter::IconAtlas>());
}

#[test]
fn a_default_chevron_turn_is_settled() {
    let turn = bevscode::gutter::ChevronTurn::default();
    assert_eq!(turn.angle(), 0.0);
}

/// A theme without bevscode's terminal tokens leaves every terminal colour
/// to the terminal; the dark theme sets them all.
#[test]
fn terminal_colors_come_only_from_the_theme() {
    use bevy::feathers::theme::UiTheme;
    let none = bevscode::terminal_colors(
        &UiTheme(bevy::feathers::dark_theme::create_dark_theme()),
        Default::default(),
    );
    assert_eq!(none, bevscode::TerminalColors::default());
    let dark = bevscode::terminal_colors(&UiTheme(bevscode::dark_theme()), Default::default());
    assert!(dark.background.is_some() && dark.text.is_some());
    assert!(dark.caret.is_some() && dark.selection.is_some());
    assert!(dark.ansi.iter().all(Option::is_some));
}

/// 32d: an editor's go-to-line box opens with its state, holding a text
/// input marked for the editor's go-to-line field, and closes with it.
#[test]
fn the_go_to_line_box_follows_its_state() {
    use bevscode::fields::GotoLineBox;
    use bevy_code_editor::types::{GotoLineField, GotoLineState};

    let mut app = app(bevscode::dark_theme());
    let editor = app
        .world_mut()
        .spawn((CodeEditor, GotoLineState::default()))
        .id();
    app.update();
    let boxes = |app: &mut App| {
        app.world_mut()
            .query::<(Entity, &GotoLineBox)>()
            .iter(app.world())
            .map(|(e, b)| (e, b.editor))
            .collect::<Vec<_>>()
    };
    assert!(boxes(&mut app).is_empty());

    app.world_mut()
        .get_mut::<GotoLineState>(editor)
        .unwrap()
        .active = true;
    app.update();
    let open = boxes(&mut app);
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].1, editor);
    assert_eq!(
        app.world().get::<ChildOf>(open[0].0).map(ChildOf::parent),
        Some(editor)
    );
    let fields: Vec<Entity> = app
        .world_mut()
        .query::<(Entity, &GotoLineField, &bevy::ui_widgets::TextInput)>()
        .iter(app.world())
        .filter(|(_, f, _)| f.editor == editor)
        .map(|(e, ..)| e)
        .collect();
    assert_eq!(fields.len(), 1);

    app.world_mut()
        .get_mut::<GotoLineState>(editor)
        .unwrap()
        .clear();
    app.update();
    assert!(boxes(&mut app).is_empty());
    assert!(app.world().get_entity(fields[0]).is_err());
}

/// The context menu needs Bevy's `MenuPlugin`, named at start-up, with or
/// without the `lsp` feature.
#[test]
#[should_panic(expected = "MenuPlugin")]
fn the_plugin_names_the_menu_plugin_when_missing() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins).add_plugins((
        bevy_markdown::BevyMarkdownPlugin,
        bevy::ui_widgets::popover::PopoverPlugin,
        BevscodePlugin,
    ));
    app.finish();
}

/// A hover's Copy button is Bevy's `Button`, which needs its plugin.
#[cfg(feature = "lsp")]
#[test]
#[should_panic(expected = "ButtonPlugin")]
fn the_plugin_names_the_button_plugin_when_missing() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins).add_plugins((
        bevy_markdown::BevyMarkdownPlugin,
        bevy::ui_widgets::popover::PopoverPlugin,
        bevy::ui_widgets::MenuPlugin,
        BevscodePlugin,
    ));
    app.finish();
}
