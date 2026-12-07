//! Embedding harness (design D2): a host adds `TreeSitterPlugin` to a
//! headless app before anything it needs, builds the app the way `App::run`
//! does, and runs two parse targets side by side. The crate must add no
//! plugin itself and keep every target's state on its own entity.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bevy_app::{App, TaskPoolPlugin};
use bevy_ecs::prelude::*;
use bevy_tree_sitter::{
    byte_to_point, ts, ParseSource, ParseSourceComp, Parsing, SyntaxTree, SyntaxTreeUpdated,
    TreeSitterGrammar, TreeSitterPlugin,
};
use ropey::Rope;

/// A host's text: a rope and the version it bumps on change, behind one
/// lock so a reader never sees one without the other.
#[derive(Default)]
struct HostText(Mutex<(u64, Rope)>);

impl HostText {
    fn set(&self, text: &str) {
        let mut state = self.0.lock().unwrap();
        state.0 += 1;
        state.1 = Rope::from_str(text);
    }

    fn rope(&self) -> Rope {
        self.0.lock().unwrap().1.clone()
    }
}

#[derive(Clone)]
struct Shared(Arc<HostText>);

impl ParseSource for Shared {
    fn content_version(&self) -> u64 {
        self.0 .0.lock().unwrap().0
    }

    fn snapshot(&self) -> Rope {
        self.0.rope()
    }
}

/// `TreeSitterPlugin` first, then its prerequisite, then `finish`/`cleanup`.
fn host_app() -> App {
    let mut app = App::new();
    app.add_plugins(TreeSitterPlugin);
    app.add_plugins(TaskPoolPlugin::default());
    app.finish();
    app.cleanup();
    app.init_resource::<Updates>();
    app.add_observer(|u: On<SyntaxTreeUpdated>, mut updates: ResMut<Updates>| {
        updates.0.push(u.event().clone());
    });
    app
}

/// Every `SyntaxTreeUpdated` so far, in order.
#[derive(Resource, Default)]
struct Updates(Vec<SyntaxTreeUpdated>);

/// The `changed_rows` of `entity`'s latest update.
fn last_rows(app: &App, entity: Entity) -> Option<std::ops::Range<u32>> {
    app.world()
        .resource::<Updates>()
        .0
        .iter()
        .rev()
        .find(|u| u.entity == entity)
        .expect("no update yet")
        .changed_rows
        .clone()
}

fn rust() -> TreeSitterGrammar {
    TreeSitterGrammar::new(
        arborium::lang_rust::language().into(),
        arborium::lang_rust::HIGHLIGHTS_QUERY,
    )
}

fn spawn_target(app: &mut App, text: &str) -> (Entity, Arc<HostText>) {
    let host = Arc::new(HostText::default());
    host.set(text);
    let entity = app
        .world_mut()
        .spawn((
            rust(),
            ParseSourceComp::new(Shared(host.clone())),
            SyntaxTree::default(),
        ))
        .id();
    (entity, host)
}

/// Replaces the whole text, reporting the edit to the tree first.
fn replace_all(app: &mut App, entity: Entity, host: &HostText, text: &str) {
    let len = host.rope().len_bytes();
    replace(app, entity, host, 0..len, text);
}

/// Replaces `bytes` with `text`, reporting the edit to the tree before the
/// source's version moves.
fn replace(
    app: &mut App,
    entity: Entity,
    host: &HostText,
    bytes: std::ops::Range<usize>,
    text: &str,
) {
    let old = host.rope();
    let mut new = old.clone();
    let (start, end) = (old.byte_to_char(bytes.start), old.byte_to_char(bytes.end));
    new.remove(start..end);
    new.insert(start, text);
    let new_end = bytes.start + text.len();
    let edit = ts::InputEdit {
        start_byte: bytes.start,
        old_end_byte: bytes.end,
        new_end_byte: new_end,
        start_position: byte_to_point(&old, bytes.start),
        old_end_position: byte_to_point(&old, bytes.end),
        new_end_position: byte_to_point(&new, new_end),
    };
    app.world_mut()
        .get_mut::<SyntaxTree>(entity)
        .unwrap()
        .bypass_change_detection()
        .edit(edit);
    host.set(&new.to_string());
}

/// The source text the entity's current tree spans.
fn parsed_text(app: &App, entity: Entity, host: &HostText) -> Option<String> {
    let tree = app.world().get::<SyntaxTree>(entity)?;
    let root = tree.tree()?.root_node();
    assert!(!root.has_error(), "the tree has errors: {}", root.to_sexp());
    let rope = host.rope();
    (root.end_byte() <= rope.len_bytes()).then(|| {
        rope.byte_slice(root.start_byte()..root.end_byte())
            .to_string()
    })
}

fn parsed_version(app: &App, entity: Entity) -> u64 {
    app.world()
        .get::<SyntaxTree>(entity)
        .unwrap()
        .content_version()
}

fn update_until(app: &mut App, mut done: impl FnMut(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        app.update();
        if done(app) {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("the parse never finished");
}

#[test]
fn two_targets_parse_independently() {
    let mut app = host_app();
    let (a, text_a) = spawn_target(&mut app, "fn a() {}\n");
    let (b, text_b) = spawn_target(&mut app, "struct B { x: u32 }\n");

    update_until(&mut app, |app| {
        parsed_version(app, a) == 1 && parsed_version(app, b) == 1
    });
    assert_eq!(
        parsed_text(&app, a, &text_a).as_deref(),
        Some("fn a() {}\n")
    );
    assert_eq!(
        parsed_text(&app, b, &text_b).as_deref(),
        Some("struct B { x: u32 }\n")
    );
    let b_tree_version = app.world().get::<SyntaxTree>(b).unwrap().tree_version();

    // Changing one target's text re-parses that target only.
    replace_all(&mut app, a, &text_a, "fn a() { let y = 1; }\n");
    update_until(&mut app, |app| parsed_version(app, a) == 2);
    assert_eq!(
        parsed_text(&app, a, &text_a).as_deref(),
        Some("fn a() { let y = 1; }\n")
    );
    let b_tree = app.world().get::<SyntaxTree>(b).unwrap();
    assert_eq!(b_tree.content_version(), 1);
    assert_eq!(b_tree.tree_version(), b_tree_version);
}

#[test]
fn a_despawned_target_leaves_the_other_running() {
    let mut app = host_app();
    let (a, _text_a) = spawn_target(&mut app, "fn a() {}\n");
    let (b, text_b) = spawn_target(&mut app, "fn b() {}\n");
    // Despawn `a` while its first parse may still be in flight.
    app.update();
    app.world_mut().despawn(a);

    update_until(&mut app, |app| parsed_version(app, b) == 1);
    assert_eq!(
        parsed_text(&app, b, &text_b).as_deref(),
        Some("fn b() {}\n")
    );
}

/// A source that changes without anyone editing the cached tree must still
/// parse to its new text: the pipeline may only reuse a tree that was told
/// about the edits.
#[test]
fn a_change_nobody_reported_still_parses_the_new_text() {
    let mut app = host_app();
    let (a, text_a) = spawn_target(&mut app, "fn a() {}\n");
    update_until(&mut app, |app| parsed_version(app, a) == 1);

    text_a.set("fn a() { let y = 1; }\n");
    update_until(&mut app, |app| parsed_version(app, a) == 2);
    assert_eq!(
        parsed_text(&app, a, &text_a).as_deref(),
        Some("fn a() { let y = 1; }\n")
    );
}

/// B1: edits reported while a parse runs are replayed onto its result, so
/// the next incremental parse starts from a tree that matches the text.
#[test]
fn edits_made_during_a_parse_are_kept() {
    let mut app = host_app();
    let (a, text_a) = spawn_target(&mut app, "fn a() {}\n");
    update_until(&mut app, |app| parsed_version(app, a) == 1);

    // Launch a parse, then edit before it lands.
    replace(&mut app, a, &text_a, 8..8, " let x = 1; ");
    app.update();
    replace(&mut app, a, &text_a, 0..0, "// lead\n");

    update_until(&mut app, |app| parsed_version(app, a) == 3);
    assert_eq!(
        parsed_text(&app, a, &text_a).as_deref(),
        Some("// lead\nfn a() { let x = 1; }\n")
    );
}

/// B2: each parse reports the rows its own edits touched; rows edited while
/// it ran belong to the next one.
#[test]
fn each_parse_reports_its_own_rows() {
    let mut app = host_app();
    let (a, text_a) = spawn_target(&mut app, "fn a() {}\n\nfn b() {}\n\nfn c() {}\n");
    update_until(&mut app, |app| parsed_version(app, a) == 1);
    assert_eq!(last_rows(&app, a), None, "the first parse is a full one");

    // Row 2 edited, a parse launched, then row 4 edited while it runs.
    replace(&mut app, a, &text_a, 19..19, " 2 ");
    app.update();
    let row_4 = text_a.rope().line_to_byte(4) + 8;
    replace(&mut app, a, &text_a, row_4..row_4, " 4 ");

    update_until(&mut app, |app| parsed_version(app, a) == 2);
    assert_eq!(last_rows(&app, a), Some(2..3));
    update_until(&mut app, |app| parsed_version(app, a) == 3);
    assert_eq!(last_rows(&app, a), Some(4..5));
}

/// An edit too big to re-parse incrementally gets a full parse.
#[test]
fn a_huge_edit_gets_a_full_parse() {
    let mut app = host_app();
    let (a, text_a) = spawn_target(&mut app, "fn a() {}\n");
    update_until(&mut app, |app| parsed_version(app, a) == 1);

    let body = "fn f() {}\n".repeat(10_000);
    replace(&mut app, a, &text_a, 0..0, &body);
    update_until(&mut app, |app| parsed_version(app, a) == 2);
    assert_eq!(last_rows(&app, a), None);
    assert_eq!(
        parsed_text(&app, a, &text_a).map(|t| t.len()),
        Some(body.len() + "fn a() {}\n".len())
    );
}

/// Each landed parse triggers one `SyntaxTreeUpdated` on its own entity, and
/// `Parsing` marks an entity only while its parse runs.
#[test]
fn each_landed_parse_is_announced_on_its_entity() {
    let mut app = host_app();
    let (a, text_a) = spawn_target(&mut app, "fn a() {}\n");
    let (b, _text_b) = spawn_target(&mut app, "fn b() {}\n");
    app.update();
    assert!(app.world().entity(a).contains::<Parsing>());
    update_until(&mut app, |app| {
        parsed_version(app, a) == 1 && parsed_version(app, b) == 1
    });
    // `Parsing` is removed by the command that lands the tree.
    app.update();
    assert!(!app.world().entity(a).contains::<Parsing>());
    assert!(!app.world().entity(b).contains::<Parsing>());

    replace(&mut app, a, &text_a, 8..8, " 1 ");
    update_until(&mut app, |app| parsed_version(app, a) == 2);
    let per_entity = |e: Entity| {
        app.world()
            .resource::<Updates>()
            .0
            .iter()
            .filter(|u| u.entity == e)
            .count()
    };
    assert_eq!((per_entity(a), per_entity(b)), (2, 1));
}

/// A target that loses its grammar mid-parse drops the parse and its
/// `Parsing` marker; given a grammar again, it parses its current text.
#[test]
fn losing_the_grammar_mid_parse_clears_parsing() {
    let mut app = host_app();
    let (a, text_a) = spawn_target(&mut app, "fn a() {}\n");
    app.update();
    assert!(app.world().entity(a).contains::<Parsing>());

    app.world_mut().entity_mut(a).remove::<TreeSitterGrammar>();
    app.update();
    assert!(!app.world().entity(a).contains::<Parsing>());

    replace(&mut app, a, &text_a, 8..8, " 1 ");
    app.world_mut().entity_mut(a).insert(rust());
    update_until(&mut app, |app| parsed_version(app, a) == 2);
    assert_eq!(
        parsed_text(&app, a, &text_a).as_deref(),
        Some("fn a() { 1 }\n")
    );
    assert_eq!(last_rows(&app, a), None, "it re-parses in full");
}
