//! Embedding harness (design D2): a host adds `BevyMarkdownPlugin` to a
//! headless app before anything else it uses, builds the app the way
//! `App::run` does, and shows two documents with opposite themes. The crate
//! must add no plugin itself and build each document from its own source and
//! colours.

use bevy::prelude::*;
use bevy_markdown::{
    BevyMarkdownPlugin, Block, Inline, InlineStyle, Markdown, MarkdownColors, MarkdownDocument,
    MarkdownSource,
};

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
            MarkdownSource::from(source),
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

    app.world_mut()
        .entity_mut(a)
        .insert(MarkdownSource::from("changed"));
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

fn text_block(text: &str) -> Block {
    Block::Paragraph(vec![Inline::Text {
        text: text.into(),
        style: InlineStyle::default(),
    }])
}

/// A provider fills the model directly, no CommonMark involved, and each
/// new document (a streamed reply growing, say) rebuilds the view.
#[test]
fn a_document_from_a_provider_is_drawn_and_redrawn() {
    let mut app = host_app();
    let view = app
        .world_mut()
        .spawn((Markdown, MarkdownDocument(vec![text_block("Hel")])))
        .id();
    app.update();
    assert_eq!(joined(&spans(&mut app, view)), "Hel");

    app.world_mut()
        .entity_mut(view)
        .insert(MarkdownDocument(vec![
            text_block("Hello"),
            text_block("world"),
        ]));
    app.update();
    assert_eq!(joined(&spans(&mut app, view)), "Helloworld");
}

/// A source is parsed into the entity's document: the model is there to
/// read, whatever draws it.
#[test]
fn a_source_is_parsed_into_the_document() {
    let mut app = host_app();
    let view = spawn_document(&mut app, "# Title", LIGHT_TEXT);
    app.update();
    let document = app.world().get::<MarkdownDocument>(view).unwrap();
    assert_eq!(*document, MarkdownDocument::parse("# Title"));
    assert!(matches!(
        document.0.as_slice(),
        [Block::Heading { level: 1, .. }]
    ));
}

/// The model is reflected: a scene or inspector can read and clone it.
#[test]
fn the_document_is_reflected() {
    use bevy::reflect::PartialReflect;
    let app = host_app();
    let registry = app.world().resource::<AppTypeRegistry>().read();
    for type_id in [
        std::any::TypeId::of::<Markdown>(),
        std::any::TypeId::of::<MarkdownSource>(),
        std::any::TypeId::of::<MarkdownDocument>(),
        std::any::TypeId::of::<Block>(),
    ] {
        assert!(registry.contains(type_id));
    }
    let document = MarkdownDocument::parse("*a*");
    let cloned = document.reflect_clone().unwrap();
    assert!(cloned.reflect_partial_eq(&document).unwrap());
}

/// A theme change in the same frame as a new document still lands.
#[test]
fn a_theme_change_with_a_new_document_still_restyles() {
    let mut app = host_app();
    let view = spawn_document(&mut app, "one", LIGHT_TEXT);
    app.update();

    app.world_mut()
        .entity_mut(view)
        .insert(MarkdownSource::from("two"));
    app.world_mut()
        .get_mut::<MarkdownColors>(view)
        .unwrap()
        .text = DARK_TEXT;
    app.update();
    let drawn = spans(&mut app, view);
    assert_eq!(joined(&drawn), "two");
    assert!(drawn.iter().all(|(_, c)| *c == DARK_TEXT));
}

/// A view added to an entity that already holds a document draws it.
#[test]
fn a_view_added_after_its_document_draws_it() {
    let mut app = host_app();
    let entity = app
        .world_mut()
        .spawn(MarkdownDocument(vec![text_block("late view")]))
        .id();
    app.world_mut().entity_mut(entity).insert(Markdown);
    app.update();
    assert_eq!(joined(&spans(&mut app, entity)), "late view");
}

/// However many times a view is marked in a frame (its default document,
/// then the parsed one), it is built once.
#[test]
fn a_new_source_builds_its_view_once() {
    #[derive(Resource, Default)]
    struct TextsSpawned(usize);
    let mut app = host_app();
    app.init_resource::<TextsSpawned>();
    app.add_observer(|_: On<Add<Text>>, mut n: ResMut<TextsSpawned>| n.0 += 1);
    let view = spawn_document(&mut app, "hello", LIGHT_TEXT);
    app.update();
    assert_eq!(joined(&spans(&mut app, view)), "hello");
    assert_eq!(app.world().resource::<TextsSpawned>().0, 1);
}
