//! Embedding harness (design D2): a host adds `TreeSitterPlugin` to a
//! headless app before anything it needs, builds the app the way `App::run`
//! does, and runs two parse targets side by side. The crate must add no
//! plugin itself and keep every target's state on its own entity.

use std::time::{Duration, Instant};

use bevy_app::{App, TaskPoolPlugin};
use bevy_ecs::prelude::*;
use bevy_tree_sitter::{
    byte_to_point, grammars, ts, GrammarName, ParseInput, Parsing, SyntaxTree, SyntaxTreeUpdated,
    TreeSitterGrammar, TreeSitterPlugin,
};
use ropey::Rope;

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
    grammars::by_name("rust").expect("the lang-rust feature")
}

fn spawn_target(app: &mut App, text: &str) -> Entity {
    app.world_mut()
        .spawn((rust(), ParseInput(Rope::from_str(text))))
        .id()
}

/// The entity's current input text.
fn input(app: &App, entity: Entity) -> Rope {
    app.world().get::<ParseInput>(entity).unwrap().0.clone()
}

/// Replaces the text without reporting an edit.
fn set_text(app: &mut App, entity: Entity, text: &str) {
    app.world_mut()
        .entity_mut(entity)
        .insert(ParseInput(Rope::from_str(text)));
}

/// Replaces the whole text, reporting the edit to the tree first.
fn replace_all(app: &mut App, entity: Entity, text: &str) {
    let len = input(app, entity).len_bytes();
    replace(app, entity, 0..len, text);
}

/// Replaces `bytes` with `text`, reporting the edit to the tree in the same
/// step that inserts the new input.
fn replace(app: &mut App, entity: Entity, bytes: std::ops::Range<usize>, text: &str) {
    let old = input(app, entity);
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
    let mut target = app.world_mut().entity_mut(entity);
    target
        .get_mut::<SyntaxTree>()
        .unwrap()
        .bypass_change_detection()
        .edit(edit);
    target.insert(ParseInput(new));
}

/// The source text the entity's current tree spans.
fn parsed_text(app: &App, entity: Entity) -> Option<String> {
    let tree = app.world().get::<SyntaxTree>(entity)?;
    let root = tree.tree()?.root_node();
    assert!(!root.has_error(), "the tree has errors: {}", root.to_sexp());
    let rope = input(app, entity);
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
        .unwrap_or(0)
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
    let a = spawn_target(&mut app, "fn a() {}\n");
    let b = spawn_target(&mut app, "struct B { x: u32 }\n");

    update_until(&mut app, |app| {
        parsed_version(app, a) == 1 && parsed_version(app, b) == 1
    });
    assert_eq!(parsed_text(&app, a).as_deref(), Some("fn a() {}\n"));
    assert_eq!(
        parsed_text(&app, b).as_deref(),
        Some("struct B { x: u32 }\n")
    );
    let b_tree_version = app.world().get::<SyntaxTree>(b).unwrap().tree_version();

    // Changing one target's text re-parses that target only.
    replace_all(&mut app, a, "fn a() { let y = 1; }\n");
    update_until(&mut app, |app| parsed_version(app, a) == 2);
    assert_eq!(
        parsed_text(&app, a).as_deref(),
        Some("fn a() { let y = 1; }\n")
    );
    let b_tree = app.world().get::<SyntaxTree>(b).unwrap();
    assert_eq!(b_tree.content_version(), Some(1));
    assert_eq!(b_tree.tree_version(), b_tree_version);
}

#[test]
fn a_despawned_target_leaves_the_other_running() {
    let mut app = host_app();
    let a = spawn_target(&mut app, "fn a() {}\n");
    let b = spawn_target(&mut app, "fn b() {}\n");
    // Despawn `a` while its first parse may still be in flight.
    app.update();
    app.world_mut().despawn(a);

    update_until(&mut app, |app| parsed_version(app, b) == 1);
    assert_eq!(parsed_text(&app, b).as_deref(), Some("fn b() {}\n"));
}

/// A source that changes without anyone editing the cached tree must still
/// parse to its new text: the pipeline may only reuse a tree that was told
/// about the edits.
#[test]
fn a_change_nobody_reported_still_parses_the_new_text() {
    let mut app = host_app();
    let a = spawn_target(&mut app, "fn a() {}\n");
    update_until(&mut app, |app| parsed_version(app, a) == 1);

    set_text(&mut app, a, "fn a() { let y = 1; }\n");
    update_until(&mut app, |app| parsed_version(app, a) == 2);
    assert_eq!(
        parsed_text(&app, a).as_deref(),
        Some("fn a() { let y = 1; }\n")
    );
}

/// B1: edits reported while a parse runs are replayed onto its result, so
/// the next incremental parse starts from a tree that matches the text.
#[test]
fn edits_made_during_a_parse_are_kept() {
    let mut app = host_app();
    let a = spawn_target(&mut app, "fn a() {}\n");
    update_until(&mut app, |app| parsed_version(app, a) == 1);

    // Launch a parse, then edit before it lands.
    replace(&mut app, a, 8..8, " let x = 1; ");
    app.update();
    replace(&mut app, a, 0..0, "// lead\n");

    update_until(&mut app, |app| parsed_version(app, a) == 3);
    assert_eq!(
        parsed_text(&app, a).as_deref(),
        Some("// lead\nfn a() { let x = 1; }\n")
    );
}

/// B2: each parse reports the rows its own edits touched; rows edited while
/// it ran belong to the next one.
#[test]
fn each_parse_reports_its_own_rows() {
    let mut app = host_app();
    let a = spawn_target(&mut app, "fn a() {}\n\nfn b() {}\n\nfn c() {}\n");
    update_until(&mut app, |app| parsed_version(app, a) == 1);
    assert_eq!(last_rows(&app, a), None, "the first parse is a full one");

    // Row 2 edited, a parse launched, then row 4 edited while it runs.
    replace(&mut app, a, 19..19, " 2 ");
    app.update();
    let row_4 = input(&app, a).line_to_byte(4) + 8;
    replace(&mut app, a, row_4..row_4, " 4 ");

    update_until(&mut app, |app| parsed_version(app, a) == 2);
    assert_eq!(last_rows(&app, a), Some(2..3));
    update_until(&mut app, |app| parsed_version(app, a) == 3);
    assert_eq!(last_rows(&app, a), Some(4..5));
}

/// An edit can change what rows it didn't touch mean; those are reported too.
#[test]
fn rows_an_edit_gives_another_meaning_are_reported() {
    let mut app = host_app();
    let a = spawn_target(&mut app, "fn a() {}\n\nfn b() {}\n\nfn c() {}\n");
    update_until(&mut app, |app| parsed_version(app, a) == 1);

    replace(&mut app, a, 0..0, "/*");
    update_until(&mut app, |app| parsed_version(app, a) == 2);
    let rows = last_rows(&app, a).expect("an incremental parse");
    assert!(rows.start == 0 && rows.end >= 5, "{rows:?}");
}

/// An edit too big to re-parse incrementally gets a full parse.
#[test]
fn a_huge_edit_gets_a_full_parse() {
    let mut app = host_app();
    let a = spawn_target(&mut app, "fn a() {}\n");
    update_until(&mut app, |app| parsed_version(app, a) == 1);

    let body = "fn f() {}\n".repeat(10_000);
    replace(&mut app, a, 0..0, &body);
    update_until(&mut app, |app| parsed_version(app, a) == 2);
    assert_eq!(last_rows(&app, a), None);
    assert_eq!(
        parsed_text(&app, a).map(|t| t.len()),
        Some(body.len() + "fn a() {}\n".len())
    );
}

/// Each landed parse triggers one `SyntaxTreeUpdated` on its own entity, and
/// `Parsing` marks an entity only while its parse runs.
#[test]
fn each_landed_parse_is_announced_on_its_entity() {
    let mut app = host_app();
    let a = spawn_target(&mut app, "fn a() {}\n");
    let b = spawn_target(&mut app, "fn b() {}\n");
    app.update();
    assert!(app.world().entity(a).contains::<Parsing>());
    update_until(&mut app, |app| {
        parsed_version(app, a) == 1 && parsed_version(app, b) == 1
    });
    // `Parsing` is removed by the command that lands the tree.
    app.update();
    assert!(!app.world().entity(a).contains::<Parsing>());
    assert!(!app.world().entity(b).contains::<Parsing>());

    replace(&mut app, a, 8..8, " 1 ");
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
    let a = spawn_target(&mut app, "fn a() {}\n");
    app.update();
    assert!(app.world().entity(a).contains::<Parsing>());

    app.world_mut().entity_mut(a).remove::<TreeSitterGrammar>();
    app.update();
    assert!(!app.world().entity(a).contains::<Parsing>());

    replace(&mut app, a, 8..8, " 1 ");
    app.world_mut().entity_mut(a).insert(rust());
    update_until(&mut app, |app| parsed_version(app, a) == 2);
    assert_eq!(parsed_text(&app, a).as_deref(), Some("fn a() { 1 }\n"));
    assert_eq!(last_rows(&app, a), None, "it re-parses in full");
}

/// Each `ParseInput` insert is one version; the tree is current once
/// `content_version` reaches it.
#[test]
fn every_input_is_one_version() {
    let mut app = host_app();
    let a = spawn_target(&mut app, "fn a() {}\n");
    let versions = |app: &App| {
        let st = app.world().get::<SyntaxTree>(a).unwrap();
        (st.content_version(), st.input_version())
    };
    assert_eq!(versions(&app), (None, 1));
    update_until(&mut app, |app| parsed_version(app, a) == 1);

    set_text(&mut app, a, "fn b() {}\n");
    set_text(&mut app, a, "fn c() {}\n");
    assert_eq!(versions(&app), (Some(1), 3));
    update_until(&mut app, |app| parsed_version(app, a) == 3);
    assert_eq!(parsed_text(&app, a).as_deref(), Some("fn c() {}\n"));
}

/// A replaced `SyntaxTree` has parsed nothing, so it parses the current
/// input without waiting for a new one.
#[test]
fn a_replaced_syntax_tree_parses_the_current_input() {
    let mut app = host_app();
    let a = spawn_target(&mut app, "fn a() {}\n");
    update_until(&mut app, |app| parsed_version(app, a) == 1);

    app.world_mut().entity_mut(a).insert(SyntaxTree::default());
    update_until(&mut app, |app| {
        app.world().get::<SyntaxTree>(a).unwrap().tree().is_some()
    });
    assert_eq!(parsed_text(&app, a).as_deref(), Some("fn a() {}\n"));
}

#[test]
fn bundled_grammars_by_name() {
    assert!(grammars::NAMES.contains(&"rust"));
    for name in grammars::NAMES {
        assert!(grammars::by_name(name).is_some(), "{name}");
    }
    assert!(grammars::by_name("cobol").is_none());
}

/// `GrammarName` sets the grammar on insert, replaces it on a new insert,
/// and takes it away when the name is unknown or removed; the entity then
/// parses with it like with a `TreeSitterGrammar` inserted directly.
#[test]
fn a_grammar_name_sets_the_grammar() {
    let mut app = host_app();
    let entity = app
        .world_mut()
        .spawn((
            GrammarName::from("rust"),
            ParseInput(Rope::from_str("fn main() {}\n")),
        ))
        .id();
    app.update();
    assert!(app.world().get::<TreeSitterGrammar>(entity).is_some());
    update_until(&mut app, |app| parsed_text(app, entity).is_some());

    app.world_mut()
        .entity_mut(entity)
        .insert(GrammarName::from("cobol"));
    app.update();
    assert!(app.world().get::<TreeSitterGrammar>(entity).is_none());

    app.world_mut()
        .entity_mut(entity)
        .insert(GrammarName::from("rust"));
    app.update();
    assert!(app.world().get::<TreeSitterGrammar>(entity).is_some());
    app.world_mut().entity_mut(entity).remove::<GrammarName>();
    app.update();
    assert!(app.world().get::<TreeSitterGrammar>(entity).is_none());
}

/// A grammar the host inserted itself survives an unknown name and the
/// name's removal.
#[test]
fn a_grammar_name_leaves_the_hosts_own_grammar() {
    let mut app = host_app();
    let entity = app
        .world_mut()
        .spawn((rust(), ParseInput(Rope::from_str("fn main() {}\n"))))
        .id();
    app.world_mut()
        .entity_mut(entity)
        .insert(GrammarName::from("cobol"));
    app.update();
    assert!(app.world().get::<TreeSitterGrammar>(entity).is_some());
    app.world_mut().entity_mut(entity).remove::<GrammarName>();
    app.update();
    assert!(app.world().get::<TreeSitterGrammar>(entity).is_some());
}
