//! The app without a window: it starts with every prerequisite met; keys
//! reach the focused editor; files open and save; go-to-definition opens
//! the other file; server edits to files no editor holds go to disk.

use std::fs;
use std::path::{Path, PathBuf};

use bevscode_app::files::{
    apply_workspace_edit, is_dirty, OpenFile, OpenPath, SaveFile, Workspace,
};
use bevscode_app::keymap::Keymap;
use bevscode_app::{workspace_for, PolicyPlugin};
use bevscode_app::{IdePlugin, WidgetPlugins};
use bevy::feathers::theme::UiTheme;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::ButtonState;
use bevy::input_focus::{FocusCause, InputFocus, InputFocusPlugin};
use bevy::prelude::*;
use bevy::render::settings::{RenderCreation, WgpuSettings};
use bevy::render::RenderPlugin;
use bevy::winit::WinitPlugin;
use bevy_code_editor::input::commands::ToggleGotoLine;
use bevy_code_editor::prelude::CodeEditor;
use bevy_code_editor::text_view::InstancedText;
use bevy_code_editor::types::CursorState;
use bevy_code_editor_lsp::lsp_ui::{HoverText, NavigateToFile};
use bevy_instanced_text_editor::{CodeEdit, CodeEditQueue, RopeBuffer};
use bevy_lsp::{LspRequest, PositionEncoding};
use bevy_terminal_emulator::prelude::TerminalView;
use lsp_types::{
    CreateFile, DeleteFile, DocumentChangeOperation, DocumentChanges, OneOf,
    OptionalVersionedTextDocumentIdentifier, Position, Range, RenameFile, ResourceOp,
    TextDocumentEdit, TextEdit, Url, WorkspaceEdit,
};

/// A fresh directory for one test.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bevscode-app-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

fn app(root: &Path) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, bevy::input::InputPlugin, InputFocusPlugin))
        .add_message::<LspRequest>()
        .insert_resource(UiTheme(bevscode::dark_theme()))
        .add_plugins(PolicyPlugin {
            workspace: Workspace {
                root: root.to_path_buf(),
            },
        });
    app.update();
    app
}

fn spawn_editor(app: &mut App, text: &str) -> Entity {
    app.world_mut()
        .spawn((
            CodeEditor,
            InstancedText::<RopeBuffer>::new(RopeBuffer::new(text)),
        ))
        .id()
}

fn focus(app: &mut App, entity: Entity) {
    app.world_mut()
        .resource_mut::<InputFocus>()
        .set(entity, FocusCause::Navigated);
}

fn key(app: &mut App, code: KeyCode, state: ButtonState) {
    app.world_mut().write_message(KeyboardInput {
        key_code: code,
        logical_key: Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
        state,
        text: None,
        repeat: false,
        window: Entity::PLACEHOLDER,
    });
}

/// Press `chord` (modifiers first) and release it, one update each.
fn press(app: &mut App, chord: &[KeyCode]) {
    for &code in chord {
        key(app, code, ButtonState::Pressed);
    }
    app.update();
    for &code in chord.iter().rev() {
        key(app, code, ButtonState::Released);
    }
    app.update();
}

#[derive(Resource, Default)]
struct GotoLines(Vec<Entity>);

fn command() -> KeyCode {
    if cfg!(target_os = "macos") {
        KeyCode::SuperLeft
    } else {
        KeyCode::ControlLeft
    }
}

#[test]
fn a_bound_key_reaches_the_focused_editor_only() {
    let root = scratch("keys");
    let mut app = app(&root);
    app.init_resource::<GotoLines>()
        .add_observer(|ev: On<ToggleGotoLine>, mut seen: ResMut<GotoLines>| seen.0.push(ev.entity));
    let first = spawn_editor(&mut app, "");
    let second = spawn_editor(&mut app, "");
    let terminal = app.world_mut().spawn(TerminalView).id();

    focus(&mut app, second);
    press(&mut app, &[command(), KeyCode::KeyG]);
    assert_eq!(app.world().resource::<GotoLines>().0, vec![second]);

    // With the terminal focused the editor's keys stay out of the way.
    focus(&mut app, terminal);
    press(&mut app, &[command(), KeyCode::KeyG]);
    assert_eq!(app.world().resource::<GotoLines>().0, vec![second]);
    let _ = first;
}

/// Review of #82: with focus in a hover's text the editor's keys did
/// nothing.
#[test]
fn a_bound_key_in_a_hovers_text_is_its_editors() {
    let root = scratch("hover-keys");
    let mut app = app(&root);
    app.init_resource::<GotoLines>()
        .add_observer(|ev: On<ToggleGotoLine>, mut seen: ResMut<GotoLines>| seen.0.push(ev.entity));
    let editor = spawn_editor(&mut app, "");
    let hover = app.world_mut().spawn(HoverText { editor }).id();
    focus(&mut app, hover);
    press(&mut app, &[command(), KeyCode::KeyG]);
    assert_eq!(app.world().resource::<GotoLines>().0, vec![editor]);
    assert_eq!(app.world().resource::<InputFocus>().get(), Some(editor));
}

#[test]
fn delete_line_goes_to_the_editors_queue() {
    let root = scratch("delete-line");
    let mut app = app(&root);
    let editor = spawn_editor(&mut app, "a\nb\n");
    focus(&mut app, editor);
    press(&mut app, &[command(), KeyCode::ShiftLeft, KeyCode::KeyK]);
    let queue = app.world().get::<CodeEditQueue>(editor).unwrap();
    assert_eq!(queue.pending(), &[CodeEdit::DeleteLine]);
}

#[test]
fn ctrl_backquote_moves_focus_between_editor_and_terminal() {
    let root = scratch("toggle");
    let mut app = app(&root);
    let editor = spawn_editor(&mut app, "");
    let terminal = app.world_mut().spawn(TerminalView).id();
    focus(&mut app, editor);
    press(&mut app, &[KeyCode::ControlLeft, KeyCode::Backquote]);
    assert_eq!(app.world().resource::<InputFocus>().get(), Some(terminal));
    press(&mut app, &[KeyCode::ControlLeft, KeyCode::Backquote]);
    assert_eq!(app.world().resource::<InputFocus>().get(), Some(editor));
}

#[test]
fn save_writes_the_editors_text_to_its_file() {
    let root = scratch("save");
    let path = root.join("notes.toml");
    fs::write(&path, "old").unwrap();
    let mut app = app(&root);
    let editor = spawn_editor(&mut app, "a = 1\n");
    app.world_mut()
        .entity_mut(editor)
        .insert(OpenFile(path.clone()));
    app.world_mut().trigger(SaveFile { entity: editor });
    assert_eq!(fs::read_to_string(&path).unwrap(), "a = 1\n");
}

#[test]
fn opening_a_file_loads_it_with_its_grammar() {
    let root = scratch("open");
    let path = root.join("Cargo.toml");
    fs::write(&path, "[package]\n").unwrap();
    let mut app = app(&root);
    let editor = spawn_editor(&mut app, "");
    app.world_mut().trigger(OpenPath {
        entity: editor,
        path: path.clone(),
        reveal: None,
    });
    app.world_mut().flush();
    let world = app.world();
    assert_eq!(world.get::<OpenFile>(editor), Some(&OpenFile(path)));
    assert_eq!(
        world.get::<CodeEditQueue>(editor).unwrap().pending(),
        &[CodeEdit::SetText("[package]\n".into())]
    );
    assert_eq!(
        world.get::<bevy_tree_sitter::GrammarName>(editor),
        Some(&bevy_tree_sitter::GrammarName::from("toml"))
    );
}

#[test]
fn unsaved_changes_are_not_replaced_by_another_file() {
    let root = scratch("dirty");
    let kept = root.join("a.toml");
    let other = root.join("b.toml");
    fs::write(&kept, "a = 1\n").unwrap();
    fs::write(&other, "b = 2\n").unwrap();
    let mut app = app(&root);
    let editor = spawn_editor(&mut app, "a = 1\nedited\n");
    app.world_mut()
        .entity_mut(editor)
        .insert(OpenFile(kept.clone()));
    app.world_mut().trigger(OpenPath {
        entity: editor,
        path: other,
        reveal: None,
    });
    app.world_mut().flush();
    assert_eq!(app.world().get::<OpenFile>(editor), Some(&OpenFile(kept)));
    assert!(app.world().get::<CodeEditQueue>(editor).unwrap().is_empty());
}

#[test]
fn a_saved_editor_is_clean() {
    let root = scratch("clean");
    let path = root.join("a.toml");
    fs::write(&path, "a = 1\n").unwrap();
    let file = OpenFile(path);
    assert!(!is_dirty(
        Some(&file),
        &ropey::Rope::from_str("a = 1\n"),
        &[]
    ));
    assert!(is_dirty(
        Some(&file),
        &ropey::Rope::from_str("a = 2\n"),
        &[]
    ));
    assert!(!is_dirty(None, &ropey::Rope::new(), &[]));
    assert!(is_dirty(None, &ropey::Rope::from_str("scratch"), &[]));
    // An open still in the queue is what the editor is about to hold.
    let queued = [CodeEdit::SetText("a = 1\n".into())];
    assert!(!is_dirty(
        Some(&file),
        &ropey::Rope::from_str("other"),
        &queued
    ));
}

#[test]
fn go_to_definition_in_another_file_opens_it_at_the_definition() {
    let root = scratch("navigate");
    let target = root.join("lib.toml");
    let text = "x = 1\nanswer = 42\n";
    fs::write(&target, text).unwrap();
    let mut app = app(&root);
    let editor = spawn_editor(&mut app, "");
    app.world_mut().trigger(NavigateToFile {
        entity: editor,
        uri: Url::from_file_path(&target).unwrap(),
        line: 1,
        character: 2,
        encoding: PositionEncoding::Utf16,
    });
    app.world_mut().flush();
    assert_eq!(app.world().get::<OpenFile>(editor), Some(&OpenFile(target)));
    // The editor applies its queue; here, by hand.
    apply_queue(&mut app, editor);
    app.update();
    assert_eq!(
        app.world().get::<CursorState>(editor).unwrap().position.0,
        "x = 1\nan".chars().count()
    );
}

/// Self-review: the caret move waited only for the buffer's length, so an
/// old text of the same length took it, at the old text's lines.
#[test]
fn the_caret_waits_for_the_new_text_not_one_of_its_length() {
    let root = scratch("navigate-same-length");
    let target = root.join("lib.toml");
    let text = "x = 1\nanswer\n";
    fs::write(&target, text).unwrap();
    let mut app = app(&root);
    let old = "0123456789ab\n";
    assert_eq!(old.chars().count(), text.chars().count());
    let editor = spawn_editor(&mut app, old);
    // Clean, so the other file may replace it.
    let current = root.join("old.toml");
    fs::write(&current, old).unwrap();
    app.world_mut().entity_mut(editor).insert(OpenFile(current));
    app.world_mut().trigger(NavigateToFile {
        entity: editor,
        uri: Url::from_file_path(&target).unwrap(),
        line: 1,
        character: 2,
        encoding: PositionEncoding::Utf16,
    });
    app.update();
    assert_eq!(
        app.world().get::<CursorState>(editor).unwrap().position.0,
        0
    );
    apply_queue(&mut app, editor);
    app.update();
    assert_eq!(
        app.world().get::<CursorState>(editor).unwrap().position.0,
        "x = 1\nan".chars().count()
    );
}

fn edit(
    start: (u32, u32),
    end: (u32, u32),
    text: &str,
) -> OneOf<TextEdit, lsp_types::AnnotatedTextEdit> {
    OneOf::Left(TextEdit::new(
        Range::new(Position::new(start.0, start.1), Position::new(end.0, end.1)),
        text.into(),
    ))
}

#[test]
fn a_workspace_edit_creates_edits_renames_and_deletes_files() {
    let root = scratch("workspace-edit");
    let old = root.join("old.rs");
    let gone = root.join("gone.rs");
    fs::write(&old, "fn old() {}\n").unwrap();
    fs::write(&gone, "").unwrap();
    let new = root.join("sub/new.rs");
    let created = root.join("created.rs");
    let uri = |p: &Path| Url::from_file_path(p).unwrap();
    let operations = vec![
        DocumentChangeOperation::Op(ResourceOp::Create(CreateFile {
            uri: uri(&created),
            options: None,
            annotation_id: None,
        })),
        DocumentChangeOperation::Edit(TextDocumentEdit {
            text_document: OptionalVersionedTextDocumentIdentifier {
                uri: uri(&old),
                version: None,
            },
            edits: vec![edit((0, 3), (0, 6), "new")],
        }),
        DocumentChangeOperation::Op(ResourceOp::Rename(RenameFile {
            old_uri: uri(&old),
            new_uri: uri(&new),
            options: None,
            annotation_id: None,
        })),
        DocumentChangeOperation::Op(ResourceOp::Delete(DeleteFile {
            uri: uri(&gone),
            options: None,
        })),
    ];
    let edit = WorkspaceEdit {
        document_changes: Some(DocumentChanges::Operations(operations)),
        ..Default::default()
    };
    apply_workspace_edit(&edit, PositionEncoding::Utf16).unwrap();
    assert_eq!(fs::read_to_string(&new).unwrap(), "fn new() {}\n");
    assert!(!old.exists());
    assert!(!gone.exists());
    assert_eq!(fs::read_to_string(&created).unwrap(), "");
}

#[test]
fn creating_an_existing_file_fails_unless_told_what_to_do() {
    let root = scratch("create-existing");
    let path = root.join("a.rs");
    fs::write(&path, "keep").unwrap();
    let create = |options| WorkspaceEdit {
        document_changes: Some(DocumentChanges::Operations(vec![
            DocumentChangeOperation::Op(ResourceOp::Create(CreateFile {
                uri: Url::from_file_path(&path).unwrap(),
                options,
                annotation_id: None,
            })),
        ])),
        ..Default::default()
    };
    assert!(apply_workspace_edit(&create(None), PositionEncoding::Utf16).is_err());
    let ignore = lsp_types::CreateFileOptions {
        overwrite: None,
        ignore_if_exists: Some(true),
    };
    apply_workspace_edit(&create(Some(ignore)), PositionEncoding::Utf16).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "keep");
}

#[test]
fn the_workspace_is_the_directory_or_the_files_home() {
    let cwd = scratch("args");
    fs::create_dir_all(cwd.join("proj")).unwrap();
    fs::write(cwd.join("main.rs"), "").unwrap();
    let at = |path: Option<&Path>| workspace_for(path, &cwd).unwrap();

    let (ws, file) = at(None);
    assert_eq!((ws.root, file), (cwd.clone(), None));

    let (ws, file) = at(Some(Path::new("proj")));
    assert_eq!((ws.root, file), (cwd.join("proj"), None));

    let (ws, file) = at(Some(Path::new("main.rs")));
    assert_eq!((ws.root, file), (cwd.clone(), Some(cwd.join("main.rs"))));

    let elsewhere = scratch("args-elsewhere").join("x.rs");
    fs::write(&elsewhere, "").unwrap();
    let (ws, file) = at(Some(&elsewhere));
    assert_eq!(
        (ws.root, file),
        (elsewhere.parent().unwrap().to_path_buf(), Some(elsewhere))
    );

    assert!(workspace_for(Some(Path::new("srx/main.rs")), &cwd).is_err());
}

/// Review of #67: paths weren't normalized, so `../other/x.rs` counted as
/// inside the current directory (a lexical `starts_with`), and `.` gave the
/// server a root ending in `/.`.
#[test]
fn dot_and_dot_dot_are_resolved() {
    let cwd = scratch("args-dots");
    let other = scratch("args-dots-other").join("x.rs");
    fs::write(&other, "").unwrap();
    let up = Path::new("..").join(other.strip_prefix(cwd.parent().unwrap()).unwrap());
    let (ws, file) = workspace_for(Some(&up), &cwd).unwrap();
    assert_eq!(ws.root, other.parent().unwrap());
    assert_eq!(file, Some(other));

    let (ws, _) = workspace_for(Some(Path::new(".")), &cwd).unwrap();
    assert_eq!(ws.root, cwd);
}

/// Review of #67: a file opened through a symlink didn't match the
/// server's (canonical) URI for it, so a definition in the same file
/// reloaded it.
#[cfg(unix)]
#[test]
fn a_definition_in_the_file_opened_through_a_symlink_doesnt_reload_it() {
    let root = scratch("symlink");
    fs::create_dir_all(root.join("real")).unwrap();
    std::os::unix::fs::symlink(root.join("real"), root.join("link")).unwrap();
    let real = root.join("real/a.toml");
    fs::write(&real, "a = 1\n").unwrap();
    let mut app = app(&root);
    let editor = spawn_editor(&mut app, "");
    app.world_mut().trigger(OpenPath {
        entity: editor,
        path: root.join("link/./a.toml"),
        reveal: None,
    });
    app.world_mut().flush();
    apply_queue(&mut app, editor);
    app.world_mut().trigger(NavigateToFile {
        entity: editor,
        uri: Url::from_file_path(&real).unwrap(),
        line: 0,
        character: 4,
        encoding: PositionEncoding::Utf16,
    });
    app.update();
    assert!(app.world().get::<CodeEditQueue>(editor).unwrap().is_empty());
    assert_eq!(
        app.world().get::<CursorState>(editor).unwrap().position.0,
        4
    );
}

/// Review of #67: a second open queued before the first was applied saw
/// the old text against the new file, and was refused as unsaved.
#[test]
fn a_second_open_before_the_first_is_applied_is_allowed() {
    let root = scratch("two-opens");
    let (a, b) = (root.join("a.toml"), root.join("b.toml"));
    fs::write(&a, "a = 1\n").unwrap();
    fs::write(&b, "b = 2\n").unwrap();
    let mut app = app(&root);
    let editor = spawn_editor(&mut app, "");
    for path in [a, b.clone()] {
        app.world_mut().trigger(OpenPath {
            entity: editor,
            path,
            reveal: None,
        });
        app.world_mut().flush();
    }
    assert_eq!(app.world().get::<OpenFile>(editor), Some(&OpenFile(b)));
}

/// Review of #67: the caret waited for the buffer to equal the file's text,
/// forever if the editor stored it differently (line endings).
#[test]
fn the_caret_moves_once_the_queue_is_applied_whatever_the_text() {
    let root = scratch("reveal-normalized");
    let target = root.join("crlf.toml");
    fs::write(&target, "x = 1\r\nanswer\r\n").unwrap();
    let mut app = app(&root);
    let editor = spawn_editor(&mut app, "");
    app.world_mut().trigger(NavigateToFile {
        entity: editor,
        uri: Url::from_file_path(&target).unwrap(),
        line: 1,
        character: 2,
        encoding: PositionEncoding::Utf16,
    });
    app.world_mut().flush();
    // The editor stores the text with its line endings normalized.
    app.world_mut()
        .get_mut::<InstancedText<RopeBuffer>>(editor)
        .unwrap()
        .set_text("x = 1\nanswer\n");
    app.world_mut()
        .get_mut::<CodeEditQueue>(editor)
        .unwrap()
        .retain(|_| false);
    app.update();
    assert_eq!(
        app.world().get::<CursorState>(editor).unwrap().position.0,
        "x = 1\nan".chars().count()
    );
}

/// What the editor does with its queue: apply the `SetText`.
fn apply_queue(app: &mut App, editor: Entity) {
    let mut queue = app.world_mut().get_mut::<CodeEditQueue>(editor).unwrap();
    let text = queue.pending().iter().rev().find_map(|e| match e {
        CodeEdit::SetText(t) => Some(t.clone()),
        _ => None,
    });
    queue.retain(|_| false);
    if let Some(text) = text {
        app.world_mut()
            .get_mut::<InstancedText<RopeBuffer>>(editor)
            .unwrap()
            .set_text(&text);
    }
}

#[test]
fn the_app_starts_with_an_editor_showing_the_file_and_a_terminal() {
    let root = std::env::temp_dir().join(format!("bevscode-app-{}-startup", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    fs::write(root.join("Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();
    let (workspace, file) = workspace_for(Some("Cargo.toml".as_ref()), &root).unwrap();

    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: bevy::window::ExitCondition::DontExit,
                ..default()
            })
            .set(RenderPlugin {
                render_creation: RenderCreation::Automatic(Box::new(WgpuSettings {
                    backends: None,
                    ..default()
                })),
                ..default()
            })
            .disable::<WinitPlugin>(),
    )
    .add_plugins(WidgetPlugins)
    .insert_resource(UiTheme(bevscode::dark_theme()))
    .add_plugins(IdePlugin { workspace, file });
    app.finish();
    app.cleanup();
    for _ in 0..5 {
        app.update();
    }

    let world = app.world_mut();
    let (open, text) = world
        .query_filtered::<(&OpenFile, &InstancedText<RopeBuffer>), With<CodeEditor>>()
        .single(world)
        .expect("one editor, showing the file");
    assert_eq!(open.0, root.join("Cargo.toml"));
    assert_eq!(text.rope().to_string(), "[package]\nname = \"x\"\n");
    let (background, _) = world
        .query_filtered::<(&BackgroundColor, &TerminalView), With<bevscode_terminal::ThemedTerminal>>()
        .single(world)
        .expect("one terminal, themed");
    let theme = bevscode::terminal_colors(&UiTheme(bevscode::dark_theme()), Default::default());
    assert_eq!(Some(background.0), theme.background);
    assert_eq!(
        world
            .query_filtered::<(), With<Keymap>>()
            .iter(world)
            .count(),
        1
    );
}
