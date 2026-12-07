//! Performance test example with a very large file (sqlite3.c - 150k+ lines)
//!
//! This example loads sqlite3.c to test scrolling performance, viewport culling,
//! and entity pooling with a massive codebase. `--screenshot [PATH]` saves a
//! frame and exits (it was `editor_perf_screenshot`).

use bevy::prelude::*;
use bevy_code_editor::prelude::*;

/// `--screenshot [PATH]`: wait for the frames to settle, save the window
/// to PATH (default `target/editor_perf_screenshot.png`) and exit, for
/// visual-regression bisecting in a script.
#[derive(Resource)]
struct Capture {
    path: String,
    /// The frame to shoot: earlier ones may still be shaping and loading.
    at_frame: u64,
    /// The frame to exit at regardless.
    exit_frame: u64,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let capture = match args.as_slice() {
        [] => None,
        [flag] if flag == "--screenshot" => Some("target/editor_perf_screenshot.png".to_string()),
        [flag, path] if flag == "--screenshot" => Some(path.clone()),
        _ => {
            // A script expecting a screenshot shouldn't get a window that
            // never exits.
            eprintln!("usage: editor_perf [--screenshot [PATH]]");
            std::process::exit(2);
        }
    }
    .map(|path| Capture {
        path,
        at_frame: 180,
        exit_frame: 300,
    });

    let mut app = App::new();
    app.add_plugins(examples_common::default_plugins(
        "Bevy Code Editor - Performance Test (sqlite3.c - 150k lines)",
        (1400, 900),
    ))
    .add_plugins(examples_common::ExamplePlugins {
        lsp: cfg!(feature = "lsp"),
    })
    .add_systems(
        Startup,
        (examples_common::spawn_camera, examples_common::spawn_editor),
    )
    .add_systems(PostStartup, setup_editor);

    #[cfg(feature = "profile")]
    app.add_plugins(examples_common::PerfOverlayPlugin);

    if let Some(capture) = capture {
        app.insert_resource(capture)
            .add_systems(Update, capture_then_exit);
    }

    app.run();
}

fn capture_then_exit(
    mut commands: Commands,
    mut frame: Local<u64>,
    capture: Res<Capture>,
    mut exit: MessageWriter<AppExit>,
) {
    use bevy::render::view::screenshot::{save_to_disk, Screenshot};
    *frame += 1;
    if *frame == capture.at_frame {
        if let Some(parent) = std::path::Path::new(&capture.path).parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        println!("[screenshot] frame {} -> {}", *frame, capture.path);
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(capture.path.clone()));
    }
    if *frame >= capture.exit_frame {
        exit.write(AppExit::Success);
    }
}

fn setup_editor(
    mut commands: Commands,
    editor_query: Query<Entity, With<CodeEditor>>,
    asset_server: Res<AssetServer>,
    mut input_focus: ResMut<bevy::input_focus::InputFocus>,
    mut edit_queues: Query<&mut CodeEditQueue>,
) {
    let Ok(entity) = editor_query.single() else {
        return;
    };

    commands
        .entity(entity)
        .insert(examples_common::fira_mono(&asset_server, 14.0));

    input_focus.set(entity, bevy::input_focus::FocusCause::Navigated);

    let file_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/sqlite3.c");
    let content = match std::fs::read_to_string(&file_path) {
        Ok(content) => {
            println!(
                "Loaded {} with {} lines",
                file_path.display(),
                content.lines().count()
            );
            content
        }
        Err(e) => {
            eprintln!("Failed to load {}: {}", file_path.display(), e);
            format!(
                "// Failed to load sqlite3.c: {}\n// Make sure assets/sqlite3.c exists",
                e
            )
        }
    };

    if let Ok(mut queue) = edit_queues.get_mut(entity) {
        queue.push(CodeEdit::SetText(content));
    }

    commands.entity(entity).insert(TreeSitterGrammar::new(
        bevy_tree_sitter::grammars::c::language().into(),
        bevy_tree_sitter::grammars::c::HIGHLIGHTS_QUERY,
    ));
}
