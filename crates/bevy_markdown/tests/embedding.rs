//! Embedding harness (design D2): a host adds `BevyMarkdownPlugin` to a
//! headless app before anything else it uses, builds the app the way
//! `App::run` does, and shows two documents with opposite themes. The crate
//! must add no plugin itself and build each document from its own source and
//! colours.

use bevy::prelude::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use bevy_markdown::{
    BevyMarkdownPlugin, Block, CodeColors, CodeHighlighter, CodeSpan, Inline, InlineStyle,
    Markdown, MarkdownColors, MarkdownDocument, MarkdownHighlighter, MarkdownSource,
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
        .spawn((MarkdownSource::from(source), TextColor(text)))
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
    app.world_mut().get_mut::<TextColor>(b).unwrap().0 = LIGHT_TEXT;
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
    app.world_mut().get_mut::<TextColor>(view).unwrap().0 = DARK_TEXT;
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

/// Names every `fn` a keyword, slowly, counting its calls.
struct SlowFnHighlighter {
    calls: Arc<AtomicUsize>,
}

impl CodeHighlighter for SlowFnHighlighter {
    fn highlight(&self, _lang: Option<&str>, code: &str) -> Vec<CodeSpan> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(30));
        code.match_indices("fn")
            .map(|(i, _)| CodeSpan {
                range: i..i + 2,
                token: "keyword".into(),
            })
            .collect()
    }
}

const CODE_DOC: &str = "```rust\nfn main() {}\n```";

fn keyword_color() -> Color {
    CodeColors::default().keyword
}

fn has_keyword_span(app: &mut App, root: Entity) -> bool {
    spans(app, root)
        .iter()
        .any(|(t, c)| t == "fn" && *c == keyword_color())
}

/// Updates until `done`, or panics after about two seconds.
fn update_until(app: &mut App, mut done: impl FnMut(&mut App) -> bool) {
    for _ in 0..200 {
        app.update();
        if done(app) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("condition not reached");
}

fn spawn_with_highlighter(app: &mut App, highlighter: MarkdownHighlighter) -> Entity {
    app.world_mut()
        .spawn((MarkdownSource::from(CODE_DOC), highlighter))
        .id()
}

#[test]
fn a_code_block_is_drawn_plain_then_recoloured_by_its_views_highlighter() {
    let mut app = host_app();
    let calls = Arc::new(AtomicUsize::new(0));
    let view = spawn_with_highlighter(
        &mut app,
        MarkdownHighlighter::new(SlowFnHighlighter {
            calls: calls.clone(),
        }),
    );
    app.update();
    assert_eq!(joined(&spans(&mut app, view)), "fn main() {}");
    assert!(!has_keyword_span(&mut app, view), "highlighted too soon");

    update_until(&mut app, |app| has_keyword_span(app, view));
    assert_eq!(joined(&spans(&mut app, view)), "fn main() {}");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn a_rebuilt_view_is_coloured_at_once_from_the_cache() {
    let mut app = host_app();
    let calls = Arc::new(AtomicUsize::new(0));
    let view = spawn_with_highlighter(
        &mut app,
        MarkdownHighlighter::new(SlowFnHighlighter {
            calls: calls.clone(),
        }),
    );
    update_until(&mut app, |app| has_keyword_span(app, view));

    let purple = Color::srgb(0.5, 0.0, 0.5);
    app.world_mut().entity_mut(view).insert(CodeColors {
        keyword: purple,
        ..default()
    });
    app.update();
    let spans = spans(&mut app, view);
    assert!(
        spans.iter().any(|(t, c)| t == "fn" && *c == purple),
        "{spans:?}"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn a_view_rebuilt_every_frame_still_gets_coloured() {
    // Each rebuild despawns the block mid-highlight; its task must still
    // finish and fill the cache (a queued task is detached, not cancelled),
    // or a reply re-inserted every frame is never coloured.
    let mut app = host_app();
    let calls = Arc::new(AtomicUsize::new(0));
    let view = spawn_with_highlighter(
        &mut app,
        MarkdownHighlighter::new(SlowFnHighlighter { calls }),
    );
    let document = MarkdownDocument::parse(CODE_DOC);
    update_until(&mut app, |app| {
        app.world_mut().entity_mut(view).insert(document.clone());
        app.update();
        has_keyword_span(app, view)
    });
}

#[test]
fn views_keep_their_own_highlighters() {
    let mut app = host_app();
    let highlighted = spawn_with_highlighter(
        &mut app,
        MarkdownHighlighter::new(SlowFnHighlighter {
            calls: Default::default(),
        }),
    );
    let plain = spawn_with_highlighter(
        &mut app,
        MarkdownHighlighter::new(bevy_markdown::NoHighlight),
    );
    update_until(&mut app, |app| has_keyword_span(app, highlighted));
    for _ in 0..5 {
        app.update();
    }
    let text = TextColor::default().0;
    assert!(spans(&mut app, plain).iter().all(|(_, c)| *c == text));
}

#[cfg(feature = "syntect")]
#[test]
fn the_default_highlighter_colours_rust() {
    let mut app = host_app();
    let view = app.world_mut().spawn(MarkdownSource::from(CODE_DOC)).id();
    update_until(&mut app, |app| has_keyword_span(app, view));
}

#[cfg(not(feature = "syntect"))]
#[test]
fn without_syntect_code_stays_plain() {
    let mut app = host_app();
    let view = app.world_mut().spawn(MarkdownSource::from(CODE_DOC)).id();
    for _ in 0..20 {
        app.update();
        std::thread::sleep(Duration::from_millis(5));
    }
    let text = TextColor::default().0;
    let spans = spans(&mut app, view);
    assert_eq!(joined(&spans), "fn main() {}");
    assert!(spans.iter().all(|(_, c)| *c == text));
}

/// Records how many highlights run at once.
struct ConcurrencyProbe {
    running: Arc<AtomicUsize>,
    peak: Arc<AtomicUsize>,
    calls: Arc<AtomicUsize>,
}

impl CodeHighlighter for ConcurrencyProbe {
    fn highlight(&self, _lang: Option<&str>, _code: &str) -> Vec<CodeSpan> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let now = self.running.fetch_add(1, Ordering::SeqCst) + 1;
        self.peak.fetch_max(now, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(20));
        self.running.fetch_sub(1, Ordering::SeqCst);
        Vec::new()
    }
}

fn probe() -> (MarkdownHighlighter, Arc<AtomicUsize>, Arc<AtomicUsize>) {
    let (peak, calls) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let hl = MarkdownHighlighter::new(ConcurrencyProbe {
        running: Default::default(),
        peak: peak.clone(),
        calls: calls.clone(),
    });
    (hl, peak, calls)
}

#[test]
fn the_same_block_in_many_views_is_highlighted_once() {
    let mut app = host_app();
    let (hl, _, calls) = probe();
    for _ in 0..8 {
        app.world_mut()
            .spawn((MarkdownSource::from(CODE_DOC), hl.clone()));
    }
    update_until(&mut app, |_| calls.load(Ordering::SeqCst) >= 1);
    for _ in 0..10 {
        app.update();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn a_highlighter_runs_at_most_max_in_flight_tasks() {
    let mut app = host_app();
    let (hl, peak, calls) = probe();
    let blocks = 12;
    for i in 0..blocks {
        app.world_mut().spawn((
            MarkdownSource::from(format!("```rust\nfn f{i}() {{}}\n```")),
            hl.clone(),
        ));
    }
    update_until(&mut app, |_| calls.load(Ordering::SeqCst) == blocks);
    assert!(peak.load(Ordering::SeqCst) <= bevy_markdown::highlight::MAX_IN_FLIGHT);
}

fn view_with(app: &mut App, source: &str) -> Entity {
    let view = app.world_mut().spawn(MarkdownSource::from(source)).id();
    app.update();
    view
}

/// Every component `C` under `root`.
fn markers<C: Component + Clone>(app: &mut App, root: Entity) -> Vec<C> {
    let world = app.world_mut();
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(entity) = stack.pop() {
        let e = world.entity(entity);
        if let Some(c) = e.get::<C>() {
            out.push(c.clone());
        }
        if let Some(children) = e.get::<Children>() {
            stack.extend(children.iter().rev());
        }
    }
    out
}

#[test]
fn every_block_node_has_its_marker() {
    use bevy_markdown::blocks::*;
    let mut app = host_app();
    let view = view_with(
        &mut app,
        "## Title\n\nText.\n\n```py\nx = 1\n```\n\n> quote\n\n- a\n\n---\n",
    );
    assert_eq!(markers::<Heading>(&mut app, view), [Heading { level: 2 }]);
    // The quote's paragraph counts too.
    assert_eq!(markers::<Paragraph>(&mut app, view).len(), 3);
    assert_eq!(
        markers::<CodeBlock>(&mut app, view),
        [CodeBlock {
            lang: Some("py".into())
        }]
    );
    assert_eq!(markers::<Quote>(&mut app, view).len(), 1);
    assert_eq!(markers::<List>(&mut app, view), [List { start: None }]);
    assert_eq!(markers::<ListItem>(&mut app, view).len(), 1);
    assert_eq!(markers::<Rule>(&mut app, view).len(), 1);
}

#[test]
fn an_ordered_list_counts_from_its_start() {
    let mut app = host_app();
    let view = view_with(&mut app, "7. seven\n8. eight");
    assert_eq!(
        markers::<bevy_markdown::blocks::List>(&mut app, view),
        [bevy_markdown::blocks::List { start: Some(7) }]
    );
    let text = joined(&spans(&mut app, view));
    assert!(text.starts_with("7.seven8.eight"), "{text}");
}

#[test]
fn task_items_draw_checkboxes_ticked_as_checked() {
    use bevy_markdown::blocks::{ListItem, TaskCheckbox};
    let mut app = host_app();
    let view = view_with(&mut app, "- [x] done\n- [ ] todo");
    assert_eq!(
        markers::<ListItem>(&mut app, view),
        [
            ListItem {
                checked: Some(true)
            },
            ListItem {
                checked: Some(false)
            }
        ]
    );
    let world = app.world_mut();
    let boxes: Vec<bool> = world
        .query_filtered::<Has<bevy::ui::Checked>, With<TaskCheckbox>>()
        .iter(world)
        .collect();
    assert_eq!(boxes.len(), 2);
    assert_eq!(boxes.iter().filter(|c| **c).count(), 1);
    // No bullet glyph next to a checkbox.
    assert_eq!(joined(&spans(&mut app, view)), "donetodo");
}

#[test]
fn a_table_is_a_grid_of_cells_with_short_rows_padded() {
    use bevy_markdown::blocks::{Table, TableCell};
    let mut app = host_app();
    let view = view_with(&mut app, "| a | b |\n|---|--:|\n| 1 |\n| 3 | 4 |");
    assert_eq!(markers::<Table>(&mut app, view), [Table { columns: 2 }]);
    let cells = markers::<TableCell>(&mut app, view);
    assert_eq!(cells.len(), 6);
    assert_eq!(cells.iter().filter(|c| c.header).count(), 2);
    assert!(cells.contains(&TableCell {
        row: 2,
        column: 1,
        header: false
    }));
    assert_eq!(joined(&spans(&mut app, view)), "ab134");
}

#[test]
fn an_image_line_is_an_image_block_showing_its_alt_text() {
    use bevy_markdown::blocks::{ImageBlock, Paragraph};
    let mut app = host_app();
    let view = view_with(&mut app, "![A cat](cat.png)\n\nSee ![dog](dog.png) here.");
    assert_eq!(
        markers::<ImageBlock>(&mut app, view),
        [ImageBlock {
            src: "cat.png".into(),
            title: String::new(),
            alt: "A cat".into(),
        }]
    );
    // The image among text is a paragraph with its alt text inline.
    assert_eq!(markers::<Paragraph>(&mut app, view).len(), 1);
    assert_eq!(joined(&spans(&mut app, view)), "A catSee dog here.");
}

#[test]
fn a_host_can_replace_an_image_block_from_an_observer() {
    // The README's pattern, minus the asset load.
    use bevy_markdown::blocks::ImageBlock;
    #[derive(Component)]
    struct Loaded(String);
    let mut app = host_app();
    app.add_observer(
        |added: On<Add<ImageBlock>>, blocks: Query<&ImageBlock>, mut commands: Commands| {
            let entity = added.event().entity;
            let Ok(block) = blocks.get(entity) else {
                return;
            };
            commands
                .entity(entity)
                .remove::<Text>()
                .insert(Loaded(block.src.clone()));
        },
    );
    let view = view_with(&mut app, "![A cat](cat.png)");
    app.update();
    let world = app.world_mut();
    let loaded: Vec<String> = world
        .query::<&Loaded>()
        .iter(world)
        .map(|l| l.0.clone())
        .collect();
    assert_eq!(loaded, ["cat.png"]);
    assert_eq!(joined(&spans(&mut app, view)), "");
}

#[test]
fn a_linked_image_line_is_an_image_block_keeping_its_link() {
    use bevy_markdown::blocks::ImageBlock;
    use bevy_markdown::LinkTarget;
    let mut app = host_app();
    let view = view_with(
        &mut app,
        "[![build](badge.svg)](https://ci) [![docs](d.svg)](https://docs)",
    );
    let images = markers::<ImageBlock>(&mut app, view);
    assert_eq!(images.len(), 2);
    assert_eq!(images[0].src, "badge.svg");
    let links: Vec<String> = markers::<LinkTarget>(&mut app, view)
        .into_iter()
        .map(|l| l.0)
        .collect();
    assert_eq!(links, ["https://ci", "https://docs"]);
}

#[test]
fn an_image_inside_a_tight_list_item_stays_inline() {
    use bevy_markdown::blocks::ImageBlock;
    let mut app = host_app();
    let view = view_with(&mut app, "- see ![logo](logo.png) here");
    assert!(markers::<ImageBlock>(&mut app, view).is_empty());
    assert!(joined(&spans(&mut app, view)).contains("see logo here"));
}

/// The `TextFont` of the first node with marker `M` under `root`.
fn font_of<M: Component>(app: &mut App, root: Entity) -> TextFont {
    let world = app.world_mut();
    let mut stack = vec![root];
    while let Some(entity) = stack.pop() {
        let e = world.entity(entity);
        if e.contains::<M>() {
            return e
                .get::<TextFont>()
                .cloned()
                .expect("marker node has a TextFont");
        }
        if let Some(children) = e.get::<Children>() {
            stack.extend(children.iter());
        }
    }
    panic!("no marker under the view");
}

#[test]
fn sizes_follow_the_views_text_font_in_its_own_unit() {
    use bevy::text::FontSize;
    use bevy_markdown::blocks::{Heading, Paragraph};
    let mut app = host_app();
    let px = app
        .world_mut()
        .spawn((
            MarkdownSource::from("# Big\n\nBody"),
            TextFont::from_font_size(FontSize::Px(10.0)),
        ))
        .id();
    let rem = app
        .world_mut()
        .spawn((
            MarkdownSource::from("## Rem\n\nBody"),
            TextFont::from_font_size(FontSize::Rem(1.0)),
        ))
        .id();
    app.update();
    assert_eq!(
        font_of::<Heading>(&mut app, px).font_size,
        FontSize::Px(20.0)
    );
    assert_eq!(
        font_of::<Paragraph>(&mut app, px).font_size,
        FontSize::Px(10.0)
    );
    assert_eq!(
        font_of::<Heading>(&mut app, rem).font_size,
        FontSize::Rem(bevy_markdown::HEADING_SCALES[1])
    );
}

#[test]
fn changing_the_views_text_font_resizes_it() {
    use bevy::text::FontSize;
    use bevy_markdown::blocks::Paragraph;
    let mut app = host_app();
    let view = view_with(&mut app, "Body");
    app.world_mut()
        .entity_mut(view)
        .insert(TextFont::from_font_size(FontSize::Px(30.0)));
    app.update();
    assert_eq!(
        font_of::<Paragraph>(&mut app, view).font_size,
        FontSize::Px(30.0)
    );
}

#[test]
fn every_node_under_the_view_carries_a_text_font() {
    // `Val::Em` resolves from a node's own `TextFont`; without one it uses
    // Bevy's default size and stops scaling with the document.
    let mut app = host_app();
    let view = view_with(
        &mut app,
        "# H\n\nText ![i](i.png)\n\n![img](a.png)\n\n```\ncode\n```\n\n\
         - item\n- [x] task\n\n> quote\n\n---\n\n| a | b |\n|---|---|\n| 1 | 2 |",
    );
    let world = app.world_mut();
    let mut stack: Vec<Entity> = world
        .entity(view)
        .get::<Children>()
        .map(|c| c.iter().collect())
        .unwrap_or_default();
    let mut nodes = 0;
    let mut ems = 0;
    while let Some(entity) = stack.pop() {
        let e = world.entity(entity);
        if let Some(node) = e.get::<Node>() {
            nodes += 1;
            assert!(
                e.contains::<TextFont>(),
                "node without a TextFont: {node:?}"
            );
            let rects = [node.margin, node.padding];
            ems += rects
                .iter()
                .flat_map(|r| [r.left, r.right, r.top, r.bottom])
                .filter(|v| matches!(v, Val::Em(_)))
                .count();
        }
        if let Some(children) = e.get::<Children>() {
            stack.extend(children.iter());
        }
    }
    assert!(nodes > 15, "{nodes}");
    assert!(ems > 10, "gaps are ems: {ems}");
}

#[test]
fn headings_have_the_same_gaps_at_every_level() {
    use bevy::text::FontSize;
    use bevy_markdown::blocks::Heading;
    let mut app = host_app();
    app.world_mut().spawn((
        MarkdownSource::from("# One\n\n###### Six"),
        TextFont::from_font_size(FontSize::Px(10.0)),
    ));
    app.update();
    let world = app.world_mut();
    let tops: Vec<f32> = world
        .query::<(&Heading, &Node, &TextFont)>()
        .iter(world)
        .map(|(_, node, font)| match (node.margin.top, font.font_size) {
            (Val::Em(em), FontSize::Px(px)) => em * px,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(tops.len(), 2);
    assert!((tops[0] - tops[1]).abs() < 1e-4, "{tops:?}");
}

#[test]
fn a_task_checkbox_is_centred_on_a_pixel_line_height() {
    use bevy::text::{FontSize, LineHeight};
    use bevy_markdown::blocks::TaskCheckbox;
    let mut app = host_app();
    app.world_mut().spawn((
        MarkdownSource::from("- [ ] task"),
        TextFont::from_font_size(FontSize::Px(14.0)),
        LineHeight::Px(30.0),
    ));
    app.update();
    let world = app.world_mut();
    let node = world
        .query_filtered::<&Node, With<TaskCheckbox>>()
        .single(world)
        .unwrap()
        .clone();
    // 14 * 0.75 = 10.5, rounded to 11; (30 - 11) / 2 = 9.5, rounded to 10.
    assert_eq!(node.width, Val::Px(11.0));
    assert_eq!(node.margin.top, Val::Px(10.0));
}

#[test]
fn text_nodes_take_the_views_line_height() {
    use bevy::text::LineHeight;
    let mut app = host_app();
    app.world_mut().spawn((
        MarkdownSource::from("# H\n\nBody\n\n```\ncode\n```"),
        LineHeight::RelativeToFont(2.0),
    ));
    app.update();
    let world = app.world_mut();
    let heights: Vec<LineHeight> = world
        .query_filtered::<&LineHeight, With<Text>>()
        .iter(world)
        .copied()
        .collect();
    assert_eq!(heights.len(), 3);
    assert!(heights
        .iter()
        .all(|h| *h == LineHeight::RelativeToFont(2.0)));
}

fn code_block_background(app: &mut App) -> Color {
    let world = app.world_mut();
    world
        .query_filtered::<&BackgroundColor, With<bevy_markdown::blocks::CodeBlock>>()
        .single(world)
        .unwrap()
        .0
}

#[test]
fn decorations_derive_from_the_views_text_colour() {
    let mut app = host_app();
    let view = spawn_document(&mut app, "```\ncode\n```\n\n[link](x)", LIGHT_TEXT);
    app.update();
    // A faint tint of the text: dark text gets a dark tint.
    let bg = code_block_background(&mut app);
    assert_eq!(bg, LIGHT_TEXT.with_alpha(0.07));
    // The link is a blue for a light background.
    let link = spans(&mut app, view)
        .into_iter()
        .find(|(t, _)| t == "link")
        .unwrap()
        .1;
    assert_eq!(link, MarkdownColors::default().resolve(LIGHT_TEXT).link);
    assert_ne!(link, MarkdownColors::default().resolve(DARK_TEXT).link);
}

#[test]
fn a_colour_override_replaces_only_its_field() {
    let mut app = host_app();
    let red = Color::srgb(1.0, 0.0, 0.0);
    app.world_mut().spawn((
        MarkdownSource::from("```\ncode\n```\n\n---"),
        MarkdownColors {
            code_bg: Some(red),
            ..default()
        },
    ));
    app.update();
    assert_eq!(code_block_background(&mut app), red);
    let world = app.world_mut();
    let hr = world
        .query_filtered::<&BackgroundColor, With<bevy_markdown::blocks::Rule>>()
        .single(world)
        .unwrap()
        .0;
    assert_eq!(
        hr,
        Color::WHITE.with_alpha(0.2),
        "derived from the default white text"
    );
}

#[test]
fn dark_text_gets_the_light_code_preset_until_code_colours_are_set() {
    let mut app = host_app();
    let view = app
        .world_mut()
        .spawn((
            MarkdownSource::from(CODE_DOC),
            TextColor(LIGHT_TEXT),
            MarkdownHighlighter::new(SlowFnHighlighter {
                calls: Default::default(),
            }),
        ))
        .id();
    let light_keyword = CodeColors::light().keyword;
    update_until(&mut app, |app| {
        spans(app, view)
            .iter()
            .any(|(t, c)| t == "fn" && *c == light_keyword)
    });

    let purple = Color::srgb(0.5, 0.0, 0.5);
    app.world_mut().entity_mut(view).insert(CodeColors {
        keyword: purple,
        ..CodeColors::light()
    });
    app.update();
    assert!(spans(&mut app, view)
        .iter()
        .any(|(t, c)| t == "fn" && *c == purple));

    // Removing it goes back to the preset.
    app.world_mut().entity_mut(view).remove::<CodeColors>();
    app.update();
    assert!(spans(&mut app, view)
        .iter()
        .any(|(t, c)| t == "fn" && *c == light_keyword));
}

#[test]
fn inline_code_has_a_background_and_the_text_colour() {
    let mut app = host_app();
    spawn_document(&mut app, "Run `cargo test` now.", DARK_TEXT);
    app.update();
    let world = app.world_mut();
    let (span, color, bg) = world
        .query::<(&TextSpan, &TextColor, &TextBackgroundColor)>()
        .single(world)
        .unwrap();
    assert_eq!(span.0, "cargo test");
    assert_eq!(color.0, DARK_TEXT);
    assert_eq!(bg.0, DARK_TEXT.with_alpha(0.12));
}

#[test]
fn links_are_underlined_and_carry_their_target() {
    use bevy_markdown::LinkTarget;
    let mut app = host_app();
    spawn_document(&mut app, "See [the docs](https://docs.rs) here.", DARK_TEXT);
    app.update();
    let world = app.world_mut();
    let links: Vec<(String, String, bool)> = world
        .query::<(&TextSpan, &LinkTarget, Has<Underline>)>()
        .iter(world)
        .map(|(s, l, u)| (s.0.clone(), l.0.clone(), u))
        .collect();
    assert_eq!(links, [("the docs".into(), "https://docs.rs".into(), true)]);
}

#[test]
fn styled_runs_use_text_font_weight_style_and_strikethrough() {
    use bevy::text::{FontStyle, FontWeight};
    let mut app = host_app();
    spawn_document(&mut app, "**b** *i* ~~s~~", DARK_TEXT);
    app.update();
    let world = app.world_mut();
    let runs: Vec<(String, FontWeight, FontStyle, bool)> = world
        .query::<(&TextSpan, &TextFont, Has<Strikethrough>)>()
        .iter(world)
        .filter(|(s, ..)| !s.0.trim().is_empty())
        .map(|(s, f, strike)| (s.0.clone(), f.weight, f.style, strike))
        .collect();
    assert!(runs.contains(&("b".into(), FontWeight::BOLD, FontStyle::Normal, false)));
    assert!(runs.contains(&("i".into(), FontWeight::NORMAL, FontStyle::Italic, false)));
    assert!(runs.contains(&("s".into(), FontWeight::NORMAL, FontStyle::Normal, true)));
}

#[test]
fn a_link_click_bubbles_from_the_span_to_the_view() {
    use bevy_markdown::{LinkClicked, LinkTarget};
    #[derive(Resource, Default)]
    struct Opened(Vec<String>);
    let mut app = host_app();
    app.init_resource::<Opened>();
    let view = spawn_document(&mut app, "[a](https://a.example)", DARK_TEXT);
    app.world_mut().entity_mut(view).observe(
        |clicked: On<LinkClicked>, mut opened: ResMut<Opened>| {
            opened.0.push(clicked.href.clone());
        },
    );
    app.update();
    let world = app.world_mut();
    let span = world
        .query_filtered::<Entity, With<LinkTarget>>()
        .single(world)
        .unwrap();
    world.trigger(LinkClicked {
        entity: span,
        span,
        href: "https://a.example".into(),
    });
    assert_eq!(app.world().resource::<Opened>().0, ["https://a.example"]);
}

/// A picking click on `entity`, as Bevy's UI backend delivers it: on the
/// span under the pointer, bubbling up.
#[cfg(feature = "picking")]
fn click(app: &mut App, entity: Entity, button: bevy::picking::pointer::PointerButton) {
    use bevy::camera::NormalizedRenderTarget;
    use bevy::picking::backend::HitData;
    use bevy::picking::events::{Pointer, PointerClick};
    use bevy::picking::pointer::{Location, PointerId};
    let location = Location {
        target: NormalizedRenderTarget::None {
            width: 1,
            height: 1,
        },
        position: Vec2::ZERO,
    };
    app.world_mut().trigger(PointerClick {
        entity,
        pointer: Pointer::new(PointerId::Mouse, location),
        button,
        hit: HitData::new(Entity::PLACEHOLDER, 0.0, None, None),
        duration: Duration::ZERO,
        count: 1,
    });
    app.world_mut().flush();
}

#[cfg(feature = "picking")]
#[test]
fn a_primary_click_on_a_link_span_fires_link_clicked_once() {
    use bevy::picking::pointer::PointerButton;
    use bevy_markdown::{LinkClicked, LinkTarget};
    #[derive(Resource, Default)]
    struct Clicked(Vec<(Entity, Entity, String)>);
    let mut app = host_app();
    app.init_resource::<Clicked>();
    let view = spawn_document(&mut app, "Text [a](https://a.example) text", DARK_TEXT);
    app.world_mut()
        .entity_mut(view)
        .observe(|c: On<LinkClicked>, mut clicked: ResMut<Clicked>| {
            clicked.0.push((c.entity, c.span, c.href.clone()));
        });
    app.update();
    let world = app.world_mut();
    let span = world
        .query_filtered::<Entity, With<LinkTarget>>()
        .single(world)
        .unwrap();
    let plain = world
        .query::<(Entity, &TextSpan)>()
        .iter(world)
        .find(|(_, t)| t.0.starts_with("Text"))
        .unwrap()
        .0;

    click(&mut app, plain, PointerButton::Primary);
    click(&mut app, span, PointerButton::Secondary);
    assert!(app.world().resource::<Clicked>().0.is_empty());

    click(&mut app, span, PointerButton::Primary);
    // Once, though the click bubbles through the span's ancestors; at the
    // view, `entity` is the view and `span` the link.
    assert_eq!(
        app.world().resource::<Clicked>().0,
        [(view, span, "https://a.example".to_string())]
    );
}

/// A view spawned without a `Node` stacks its blocks, as a document reads;
/// one with the host's `Node` keeps it.
#[test]
fn a_view_stacks_its_blocks_unless_the_host_lays_it_out() {
    let mut app = host_app();
    let view = app.world_mut().spawn(MarkdownSource::from("a\n\nb")).id();
    assert_eq!(
        app.world().get::<Node>(view).unwrap().flex_direction,
        FlexDirection::Column
    );
    let row = app
        .world_mut()
        .spawn((MarkdownSource::from("a"), Node::default()))
        .id();
    assert_eq!(
        app.world().get::<Node>(row).unwrap().flex_direction,
        FlexDirection::Row
    );
}
