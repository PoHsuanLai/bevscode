//! Embedding harness (design D2): a host adds `TreeSitterPlugin` to a
//! headless app before anything it needs, builds the app the way `App::run`
//! does, and runs two parse targets side by side. The crate must add no
//! plugin itself and keep every target's state on its own entity.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bevy_app::{App, TaskPoolPlugin};
use bevy_ecs::prelude::*;
use bevy_tree_sitter::{
    byte_to_point, ts, ParseSource, ParseSourceComp, SyntaxTree, TreeSitterGrammar,
    TreeSitterPlugin,
};
use ropey::Rope;

/// A host's text: a rope behind a lock and a version it bumps on change.
#[derive(Default)]
struct HostText {
    version: AtomicU64,
    rope: Mutex<Rope>,
}

impl HostText {
    fn set(&self, text: &str) {
        *self.rope.lock().unwrap() = Rope::from_str(text);
        self.version.fetch_add(1, Ordering::SeqCst);
    }
}

#[derive(Clone)]
struct Shared(Arc<HostText>);

impl ParseSource for Shared {
    fn content_version(&self) -> u64 {
        self.0.version.load(Ordering::SeqCst)
    }

    fn snapshot(&self) -> Rope {
        self.0.rope.lock().unwrap().clone()
    }
}

/// `TreeSitterPlugin` first, then its prerequisite, then `finish`/`cleanup`.
fn host_app() -> App {
    let mut app = App::new();
    app.add_plugins(TreeSitterPlugin);
    app.add_plugins(TaskPoolPlugin::default());
    app.finish();
    app.cleanup();
    app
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

/// Replaces the whole text, editing the cached tree the way a host must
/// today (item 1 moves this behind `SyntaxTree::edit`).
fn replace_all(app: &mut App, entity: Entity, host: &HostText, text: &str) {
    let old = host.rope.lock().unwrap().clone();
    let new = Rope::from_str(text);
    let edit = ts::InputEdit {
        start_byte: 0,
        old_end_byte: old.len_bytes(),
        new_end_byte: new.len_bytes(),
        start_position: ts::Point::new(0, 0),
        old_end_position: byte_to_point(&old, old.len_bytes()),
        new_end_position: byte_to_point(&new, new.len_bytes()),
    };
    if let Some(tree) = app
        .world_mut()
        .get_mut::<SyntaxTree>(entity)
        .unwrap()
        .tree
        .as_mut()
    {
        tree.edit(&edit);
    }
    host.set(text);
}

/// The source text the entity's current tree spans.
fn parsed_text(app: &App, entity: Entity, host: &HostText) -> Option<String> {
    let tree = app.world().get::<SyntaxTree>(entity)?;
    let root = tree.tree.as_ref()?.root_node();
    let rope = host.rope.lock().unwrap();
    (root.end_byte() <= rope.len_bytes()).then(|| {
        rope.byte_slice(root.start_byte()..root.end_byte())
            .to_string()
    })
}

fn parsed_version(app: &App, entity: Entity) -> u64 {
    app.world()
        .get::<SyntaxTree>(entity)
        .unwrap()
        .content_version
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
    let b_tree_version = app.world().get::<SyntaxTree>(b).unwrap().tree_version;

    // Changing one target's text re-parses that target only. Today a host
    // edits the cached tree itself before the next parse.
    replace_all(&mut app, a, &text_a, "fn a() { let y = 1; }\n");
    update_until(&mut app, |app| parsed_version(app, a) == 2);
    assert_eq!(
        parsed_text(&app, a, &text_a).as_deref(),
        Some("fn a() { let y = 1; }\n")
    );
    let b_tree = app.world().get::<SyntaxTree>(b).unwrap();
    assert_eq!(b_tree.content_version, 1);
    assert_eq!(b_tree.tree_version, b_tree_version);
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
#[ignore = "fixed in item 1 (SyntaxTree::edit)"]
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
