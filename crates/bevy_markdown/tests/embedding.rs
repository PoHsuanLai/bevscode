//! Embedding harness (design D2): a host adds `BevyMarkdownPlugin` to a
//! headless app before anything else it uses, builds the app the way
//! `App::run` does, and shows two documents with opposite themes. The crate
//! must add no plugin itself and build each document from its own source and
//! colours.

use bevy::prelude::*;
use bevy_markdown::{BevyMarkdownPlugin, Markdown, MarkdownColors};

const LIGHT_TEXT: Color = Color::srgb(0.1, 0.1, 0.12);
const DARK_TEXT: Color = Color::srgb(0.9, 0.9, 0.92);

/// `BevyMarkdownPlugin` first, then the host's own plugins, then
/// `finish`/`cleanup`.
fn host_app() -> App {
    let mut app = App::new();
    app.add_plugins(BevyMarkdownPlugin);
    app.add_plugins(MinimalPlugins);
    app.finish();
    app.cleanup();
    app
}

fn spawn_document(app: &mut App, source: &str, text: Color) -> Entity {
    app.world_mut()
        .spawn((
            Markdown {
                source: source.into(),
            },
            MarkdownColors { text, ..default() },
        ))
        .id()
}

/// Every text span under `root`, with its colour, in tree order.
fn spans(app: &mut App, root: Entity) -> Vec<(String, Color)> {
    let mut out = Vec::new();
    let mut stack = vec![root];
    let world = app.world_mut();
    while let Some(entity) = stack.pop() {
        let e = world.entity(entity);
        let text = e
            .get::<Text>()
            .map(|t| t.0.clone())
            .or_else(|| e.get::<TextSpan>().map(|t| t.0.clone()));
        if let (Some(text), Some(color)) = (text, e.get::<TextColor>()) {
            if !text.is_empty() {
                out.push((text, color.0));
            }
        }
        if let Some(children) = e.get::<Children>() {
            stack.extend(children.iter().rev());
        }
    }
    out
}

fn joined(spans: &[(String, Color)]) -> String {
    spans.iter().map(|(t, _)| t.as_str()).collect()
}

#[test]
fn two_documents_build_from_their_own_source_and_colours() {
    let mut app = host_app();
    let light = spawn_document(&mut app, "Hello *light*", LIGHT_TEXT);
    let dark = spawn_document(&mut app, "Hello **dark**", DARK_TEXT);
    app.update();

    let light_spans = spans(&mut app, light);
    let dark_spans = spans(&mut app, dark);
    assert_eq!(joined(&light_spans), "Hello light");
    assert_eq!(joined(&dark_spans), "Hello dark");
    assert!(light_spans.iter().all(|(_, c)| *c == LIGHT_TEXT));
    assert!(dark_spans.iter().all(|(_, c)| *c == DARK_TEXT));
}

#[test]
fn changing_one_document_rebuilds_only_that_one() {
    let mut app = host_app();
    let a = spawn_document(&mut app, "first", LIGHT_TEXT);
    let b = spawn_document(&mut app, "second", DARK_TEXT);
    app.update();
    let b_children: Vec<Entity> = app.world().get::<Children>(b).unwrap().to_vec();

    app.world_mut().get_mut::<Markdown>(a).unwrap().source = "changed".into();
    app.update();

    assert_eq!(joined(&spans(&mut app, a)), "changed");
    assert_eq!(joined(&spans(&mut app, b)), "second");
    assert_eq!(
        app.world().get::<Children>(b).unwrap().to_vec(),
        b_children,
        "an unchanged document keeps its children"
    );

    // A theme change alone rebuilds with the new colour.
    app.world_mut().get_mut::<MarkdownColors>(b).unwrap().text = LIGHT_TEXT;
    app.update();
    let rebuilt = spans(&mut app, b);
    assert_eq!(joined(&rebuilt), "second");
    assert!(rebuilt.iter().all(|(_, c)| *c == LIGHT_TEXT));
}

#[test]
fn a_document_despawned_before_its_rebuild_spawns_nothing() {
    let mut app = host_app();
    let a = spawn_document(&mut app, "gone", LIGHT_TEXT);
    let b = spawn_document(&mut app, "kept", DARK_TEXT);
    app.world_mut().despawn(a);
    app.update();

    assert_eq!(joined(&spans(&mut app, b)), "kept");
    let orphans = app
        .world_mut()
        .query_filtered::<Entity, (With<Text>, Without<ChildOf>)>()
        .iter(app.world())
        .count();
    assert_eq!(orphans, 0);
}
