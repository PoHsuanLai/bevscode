//! The apply loop in a headless app: commands queued the way upstream's
//! keyboard observer and a host queue them.

use bevy::prelude::*;
use bevy::text::TextEdit;
use bevy_instanced_text::{
    InstancedText, SelectionState, TextEditQueue, TextEditable, TextEditingPlugin,
};
use bevy_instanced_text_editor::{
    AutoClose, AutoEdits, CodeEdit, CodeEditQueue, InstancedTextEditPlugin, OnEdit, RopeBuffer,
    TextEditor, TextSource,
};

#[derive(Resource, Default)]
struct Edits(Vec<OnEdit>);

fn app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(bevy::input::InputPlugin);
    app.add_plugins(bevy::asset::AssetPlugin::default());
    app.add_plugins(bevy::image::ImagePlugin::default());
    app.add_plugins((
        bevy::text::TextPlugin,
        bevy_instanced_text::GlyphAtlasPlugin,
        bevy::input_focus::InputFocusPlugin,
    ));
    app.add_message::<bevy::window::WindowEvent>();
    app.add_plugins(InstancedTextEditPlugin);
    app.init_resource::<Edits>();
    app.add_observer(|t: On<OnEdit>, mut edits: ResMut<Edits>| edits.0.push(t.event().clone()));
    app
}

fn spawn(app: &mut App, text: &str, carets: &[usize]) -> Entity {
    let entity = app
        .world_mut()
        .spawn((
            TextEditor,
            InstancedText::<RopeBuffer>::new(RopeBuffer::new(text)),
        ))
        .id();
    let mut sel = app.world_mut().get_mut::<SelectionState>(entity).unwrap();
    sel.selections.set_cursor(carets[0]);
    for &c in &carets[1..] {
        sel.selections.add_cursor(c);
    }
    entity
}

fn queue(app: &mut App, entity: Entity, edits: &[TextEdit]) {
    let mut q = app.world_mut().get_mut::<TextEditQueue>(entity).unwrap();
    for e in edits {
        q.queue_edit(e.clone());
    }
}

fn code(app: &mut App, entity: Entity, edit: CodeEdit) {
    app.world_mut()
        .get_mut::<CodeEditQueue>(entity)
        .unwrap()
        .push(edit);
}

fn text(app: &App, entity: Entity) -> String {
    app.world()
        .get::<InstancedText<RopeBuffer>>(entity)
        .unwrap()
        .rope()
        .to_string()
}

fn heads(app: &App, entity: Entity) -> Vec<usize> {
    app.world()
        .get::<SelectionState>(entity)
        .unwrap()
        .selections
        .iter()
        .map(|s| s.head_offset().0)
        .collect()
}

#[test]
fn every_caret_types_deletes_and_moves() {
    let mut app = app();
    let e = spawn(&mut app, "ab\ncd\nef\n", &[1, 4, 7]);
    queue(&mut app, e, &[TextEdit::Insert("X".into())]);
    app.update();
    assert_eq!(text(&app, e), "aXb\ncXd\neXf\n");
    assert_eq!(heads(&app, e), vec![2, 6, 10]);

    queue(&mut app, e, &[TextEdit::Backspace, TextEdit::Right(false)]);
    app.update();
    assert_eq!(text(&app, e), "ab\ncd\nef\n");
    assert_eq!(heads(&app, e), vec![2, 5, 8]);
}

#[test]
fn one_on_edit_per_frame_lists_every_change_in_replay_order() {
    let mut app = app();
    let e = spawn(&mut app, "ab\ncd\n", &[1, 4]);
    queue(
        &mut app,
        e,
        &[TextEdit::Insert("X".into()), TextEdit::Insert("Y".into())],
    );
    app.update();
    let edits = &app.world().resource::<Edits>().0;
    assert_eq!(edits.len(), 1, "one OnEdit for the frame");
    let starts: Vec<usize> = edits[0].edits.iter().map(|e| e.start_byte).collect();
    // Last caret first, each in the text the previous edit left.
    assert_eq!(starts, vec![4, 1, 6, 2]);
    let after = app
        .world()
        .get::<InstancedText<RopeBuffer>>(e)
        .unwrap()
        .rope()
        .clone();
    assert_eq!(edits[0].text_before(&after).to_string(), "ab\ncd\n");
}

#[test]
fn a_multi_caret_command_undoes_as_one_step() {
    let mut app = app();
    let e = spawn(&mut app, "ab\ncd\n", &[1, 4]);
    queue(&mut app, e, &[TextEdit::Insert("X".into())]);
    app.update();
    code(&mut app, e, CodeEdit::Undo);
    app.update();
    assert_eq!(text(&app, e), "ab\ncd\n");
    code(&mut app, e, CodeEdit::Redo);
    app.update();
    assert_eq!(text(&app, e), "aXb\ncXd\n");
}

#[test]
fn auto_close_and_surround_are_undoable() {
    let mut app = app();
    let e = spawn(&mut app, "foo\n", &[0]);
    app.world_mut().entity_mut(e).insert(AutoEdits {
        close_brackets: AutoClose::Always,
        surround_brackets: true,
        ..default()
    });
    app.world_mut()
        .get_mut::<SelectionState>(e)
        .unwrap()
        .selections
        .set_selection(3, 0);
    queue(&mut app, e, &[TextEdit::Insert("(".into())]);
    app.update();
    assert_eq!(text(&app, e), "(foo)\n");
    code(&mut app, e, CodeEdit::Undo);
    app.update();
    assert_eq!(text(&app, e), "foo\n");
}

#[test]
fn read_only_mode_moves_but_does_not_edit() {
    let mut app = app();
    let e = spawn(&mut app, "ab\n", &[0]);
    app.world_mut()
        .entity_mut(e)
        .insert(bevy::text::TextReadWriteMode::ReadOnly);
    queue(
        &mut app,
        e,
        &[TextEdit::Insert("X".into()), TextEdit::Right(false)],
    );
    code(&mut app, e, CodeEdit::Tab);
    app.update();
    assert_eq!(text(&app, e), "ab\n");
    assert_eq!(heads(&app, e), vec![1]);
}

#[test]
fn tab_indents_a_multi_line_selection_and_outdent_reverts_it() {
    let mut app = app();
    let e = spawn(&mut app, "a\nb\n", &[0]);
    app.world_mut()
        .get_mut::<SelectionState>(e)
        .unwrap()
        .selections
        .set_selection(3, 0);
    code(&mut app, e, CodeEdit::Tab);
    app.update();
    assert_eq!(text(&app, e), "    a\n    b\n");
    code(&mut app, e, CodeEdit::Outdent);
    app.update();
    assert_eq!(text(&app, e), "a\nb\n");
}

#[test]
fn host_replace_shifts_carets_after_it() {
    let mut app = app();
    let e = spawn(&mut app, "one two\n", &[7]);
    code(
        &mut app,
        e,
        CodeEdit::Replace {
            range: 0..3,
            text: "three".into(),
        },
    );
    app.update();
    assert_eq!(text(&app, e), "three two\n");
    assert_eq!(heads(&app, e), vec![9]);
}

fn revision(app: &App, entity: Entity) -> bevy_instanced_text_editor::TextRevision {
    app.world()
        .get::<InstancedText<RopeBuffer>>(entity)
        .unwrap()
        .revision()
}

#[test]
fn replace_many_applies_against_the_original_text_and_undoes_as_one_step() {
    let mut app = app();
    let e = spawn(&mut app, "let x = x + 1;\n", &[14]);
    let at = revision(&app, e);
    // Unsorted, and every range is in the original text.
    code(
        &mut app,
        e,
        CodeEdit::ReplaceMany {
            at,
            edits: vec![(4..5, "total".into()), (8..9, "total".into())],
        },
    );
    app.update();
    assert_eq!(text(&app, e), "let total = total + 1;\n");
    assert_eq!(
        heads(&app, e),
        vec![22],
        "the caret after both edits shifts"
    );
    code(&mut app, e, CodeEdit::Undo);
    app.update();
    assert_eq!(text(&app, e), "let x = x + 1;\n", "one undo reverts both");
}

#[test]
fn replace_many_keeps_list_order_at_one_offset() {
    let mut app = app();
    let e = spawn(&mut app, "fn main() {}\nabc\n", &[0]);
    let at = revision(&app, e);
    code(
        &mut app,
        e,
        CodeEdit::ReplaceMany {
            at,
            edits: vec![
                (0..0, "use a;\n".into()),
                (0..0, "use b;\n".into()),
                (13..13, "x".into()),
                (13..16, "y".into()),
            ],
        },
    );
    app.update();
    assert_eq!(text(&app, e), "use a;\nuse b;\nfn main() {}\nxy\n");
}

#[test]
fn replace_many_maps_through_keys_applied_before_it() {
    let mut app = app();
    let e = spawn(&mut app, "abc def\n", &[0]);
    let at = revision(&app, e);
    // A key queued first: it applies before the edit, three chars earlier.
    queue(&mut app, e, &[TextEdit::Insert("// ".into())]);
    code(
        &mut app,
        e,
        CodeEdit::ReplaceMany {
            at,
            edits: vec![(4..7, "xyz".into())],
        },
    );
    app.update();
    assert_eq!(text(&app, e), "// abc xyz\n");
}

#[test]
fn replace_many_from_a_drained_revision_is_dropped() {
    let mut app = app();
    let e = spawn(&mut app, "abc\n", &[0]);
    let at = revision(&app, e);
    queue(&mut app, e, &[TextEdit::Insert("x".into())]);
    app.update();
    code(
        &mut app,
        e,
        CodeEdit::ReplaceMany {
            at,
            edits: vec![(0..3, "zzz".into())],
        },
    );
    app.update();
    assert_eq!(text(&app, e), "xabc\n", "stale ranges are not applied");
}

/// With one caret the loop must do what upstream's own queue does.
#[test]
fn single_caret_matches_upstream_apply_text_edit_queue() {
    let edits = [
        TextEdit::Insert("hello".into()),
        TextEdit::WordLeft(false),
        TextEdit::Insert("_".into()),
        TextEdit::Right(true),
        TextEdit::Delete,
        TextEdit::TextEnd(false),
        TextEdit::BackspaceWord,
        TextEdit::Insert(" end".into()),
        TextEdit::HardLineStart(true),
        TextEdit::Backspace,
    ];
    let mut ours = app();
    let e = spawn(&mut ours, "start\n", &[5]);
    for edit in &edits {
        queue(&mut ours, e, std::slice::from_ref(edit));
        ours.update();
    }

    let mut upstream = App::new();
    upstream.add_plugins(MinimalPlugins);
    upstream.add_plugins(TextEditingPlugin::<RopeBuffer>::editable());
    let u = upstream
        .world_mut()
        .spawn((
            InstancedText::<RopeBuffer>::new(RopeBuffer::new("start\n")),
            TextEditable::default(),
        ))
        .id();
    upstream
        .world_mut()
        .get_mut::<SelectionState>(u)
        .unwrap()
        .selections
        .set_cursor(5);
    for edit in &edits {
        queue(&mut upstream, u, std::slice::from_ref(edit));
        upstream.update();
    }

    assert_ne!(text(&ours, e), "start\n", "the edits were applied");
    assert_eq!(text(&ours, e), text(&upstream, u));
    assert_eq!(heads(&ours, e), heads(&upstream, u));
}

#[test]
fn an_edit_reaching_back_past_its_caret_merges_the_caret_it_covers() {
    let mut app = app();
    // `foo b|ar|`: the word backspace at 7 deletes `bar`, covering the caret
    // at 5; that caret must not run again from its stale offset.
    let e = spawn(&mut app, "foo bar", &[5, 7]);
    queue(&mut app, e, &[TextEdit::BackspaceWord]);
    app.update();
    assert_eq!(text(&app, e), "foo ");
    assert_eq!(heads(&app, e), vec![4]);
}

#[test]
fn a_line_command_shifts_carets_before_it_on_the_same_line() {
    let mut app = app();
    // Two carets on line 0; indenting the line for the later one must move
    // the earlier one with its text.
    let e = spawn(&mut app, "ab\ncd\n", &[1, 2]);
    code(&mut app, e, CodeEdit::Indent);
    app.update();
    assert_eq!(text(&app, e), "    ab\ncd\n");
    assert_eq!(heads(&app, e), vec![5, 6]);
}

#[test]
fn host_set_text_and_replace_apply_in_read_only_mode() {
    let mut app = app();
    let e = spawn(&mut app, "", &[0]);
    app.world_mut()
        .entity_mut(e)
        .insert(bevy::text::TextReadWriteMode::ReadOnly);
    code(&mut app, e, CodeEdit::SetText("hello\n".into()));
    code(
        &mut app,
        e,
        CodeEdit::Replace {
            range: 0..1,
            text: "j".into(),
        },
    );
    app.update();
    assert_eq!(text(&app, e), "jello\n");
}

#[test]
fn escape_with_several_carets_keeps_only_the_primary() {
    let mut app = app();
    let e = spawn(&mut app, "ab\ncd\n", &[1, 4]);
    queue(&mut app, e, &[TextEdit::CollapseSelection]);
    app.update();
    assert_eq!(heads(&app, e), vec![1]);
}

fn complete(app: &App, e: Entity, range: std::ops::Range<usize>, text: &str) -> CodeEdit {
    CodeEdit::Complete {
        at: revision(app, e),
        range,
        text: text.into(),
        additional: Vec::new(),
    }
}

#[test]
fn complete_covers_a_letter_typed_in_the_same_frame() {
    let mut app = app();
    let e = spawn(&mut app, "fo", &[2]);
    // Typed `o`, then accepted a completion computed for `fo`, in one frame.
    let edit = complete(&app, e, 0..2, "foobar");
    queue(&mut app, e, &[TextEdit::Insert("o".into())]);
    code(&mut app, e, edit);
    app.update();
    assert_eq!(text(&app, e), "foobar");
    assert_eq!(heads(&app, e), vec![6]);
}

#[test]
fn complete_keeps_a_word_ending_char_typed_in_the_same_frame() {
    let mut app = app();
    let e = spawn(&mut app, "fo", &[2]);
    let edit = complete(&app, e, 0..2, "foo");
    queue(&mut app, e, &[TextEdit::Insert("(".into())]);
    code(&mut app, e, edit);
    app.update();
    assert_eq!(text(&app, e), "foo(");
    assert_eq!(heads(&app, e), vec![4]);
}

#[test]
fn complete_before_its_start_does_nothing() {
    let mut app = app();
    let e = spawn(&mut app, "abc", &[1]);
    let edit = complete(&app, e, 2..3, "x");
    code(&mut app, e, edit);
    app.update();
    assert_eq!(text(&app, e), "abc");
}

#[test]
fn complete_applies_additional_edits_and_undoes_as_one_step() {
    let mut app = app();
    let e = spawn(&mut app, "\nfo", &[3]);
    let edit = CodeEdit::Complete {
        at: revision(&app, e),
        range: 1..3,
        text: "foo".into(),
        additional: vec![(0..0, "use foo;".into())],
    };
    code(&mut app, e, edit);
    app.update();
    assert_eq!(text(&app, e), "use foo;\nfoo");
    assert_eq!(heads(&app, e), vec![12]);
    code(&mut app, e, CodeEdit::Undo);
    app.update();
    assert_eq!(text(&app, e), "\nfo");
}

/// A `TextSource` loads its text whichever is inserted first, it or the
/// editor, and a new one replaces the text again; edits don't touch it.
#[test]
fn a_text_source_loads_and_reloads_the_text() {
    let mut app = app();
    let before = app.world_mut().spawn(TextSource::from("first\n")).id();
    app.world_mut().entity_mut(before).insert(TextEditor);
    let after = app
        .world_mut()
        .spawn((TextEditor, TextSource::from("second\n")))
        .id();
    app.update();
    let text = |app: &App, e: Entity| {
        app.world()
            .get::<InstancedText<RopeBuffer>>(e)
            .unwrap()
            .rope()
            .to_string()
    };
    assert_eq!(text(&app, before), "first\n");
    assert_eq!(text(&app, after), "second\n");

    // The editor a frame after its source.
    let late = app.world_mut().spawn(TextSource::from("late\n")).id();
    app.update();
    app.world_mut().entity_mut(late).insert(TextEditor);
    app.update();
    assert_eq!(text(&app, late), "late\n");

    code(&mut app, after, CodeEdit::DeleteLine);
    app.update();
    assert_eq!(text(&app, after), "");
    assert_eq!(
        app.world().get::<TextSource>(after),
        Some(&TextSource::from("second\n"))
    );
    app.world_mut()
        .entity_mut(after)
        .insert(TextSource::from("third\n"));
    app.update();
    assert_eq!(text(&app, after), "third\n");
}
