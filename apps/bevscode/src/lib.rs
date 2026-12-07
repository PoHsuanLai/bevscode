//! The bevscode IDE: bevscode's widgets with an app's policy. The widget
//! crates decide nothing an app should (design doc 001, D9–D11); this crate
//! decides all of it: the keymap, the shell, reading and writing files,
//! which language servers to start, the window and the theme.
//!
//! [`WidgetPlugins`] adds the widgets and what they need beyond
//! `DefaultPlugins`; [`IdePlugin`] adds the policy and the layout.

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use leafwing_input_manager::prelude::InputManagerPlugin;

pub mod files;
pub mod keymap;
pub mod language;
mod layout;
pub mod script;
pub mod status;
pub mod terminal;

use files::{OpenFile, Workspace};
use keymap::{IdeAction, Keymap};
pub use layout::ide_layout;

/// The widgets: the editor with its language-server adapter and styled
/// views, and the terminal. Add after `DefaultPlugins`.
pub struct WidgetPlugins;

impl Plugin for WidgetPlugins {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            bevy_instanced_text::InstancedTextPlugins,
            bevy_instanced_text_editor::InstancedTextEditPlugin,
            bevy_instanced_text::widgets::InstancedTextWidgetsPlugin::<String>::default(),
            bevy_tree_sitter::TreeSitterPlugin,
            bevy::picking::cursor::CursorIconPlugin,
            bevy_lsp::LspPlugin,
            bevy_code_editor::prelude::CodeEditorPlugins,
            bevy_code_editor_lsp::EditorLspPlugin,
            bevy_markdown::BevyMarkdownPlugin,
            bevscode::BevscodePlugin,
            bevy_terminal_emulator::prelude::TerminalPlugins,
            bevscode_terminal::BevscodeTerminalPlugin,
        ));
    }
}

/// The app's policy and layout, for a workspace and the file to open.
pub struct IdePlugin {
    pub workspace: Workspace,
    pub file: Option<PathBuf>,
}

impl Plugin for IdePlugin {
    fn build(&self, app: &mut App) {
        // Fira Mono (SIL OFL 1.1, `src/assets/fonts/FiraMono-LICENSE`), as
        // Feathers ships it: Bevy's default font is a subset without `…`
        // and the box-drawing chars a terminal shows.
        bevy::asset::embedded_asset!(app, "assets/fonts/FiraMono-Medium.ttf");
        app.add_plugins(PolicyPlugin {
            workspace: self.workspace.clone(),
        })
        .add_plugins(script::ScriptConditionsPlugin)
        .add_observer(layout::on_editor_added)
        .add_systems(Startup, layout::spawn_layout);
        if let Some(file) = &self.file {
            app.insert_resource(layout::InitialFile(file.clone()));
        }
    }
}

/// The policy alone, with no layout or window: the keymap, file I/O,
/// language servers and terminal colours. Needs `InputPlugin` and
/// `InputFocusPlugin`.
pub struct PolicyPlugin {
    pub workspace: Workspace,
}

impl Plugin for PolicyPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(InputManagerPlugin::<IdeAction>::default())
            .insert_resource(self.workspace.clone())
            .init_resource::<language::LanguageServers>()
            .add_observer(files::on_open_path)
            .add_observer(files::on_save_file)
            .add_observer(files::on_navigate_to_file)
            .add_observer(files::on_workspace_edit)
            .add_observer(language::forget_crashed_server)
            .add_observer(language::forget_uninitialized_server)
            .add_systems(Startup, (spawn_keymap, keymap::label_context_menu_keys))
            .add_systems(
                Update,
                (
                    keymap::run_actions,
                    files::reveal_pending,
                    title_from_file,
                    status::update_status_bar,
                ),
            );
    }
}

fn spawn_keymap(mut commands: Commands) {
    commands.spawn((Name::new("Keymap"), Keymap, keymap::default_keymap()));
}

/// The window's title names the open file.
fn title_from_file(
    files: Query<&OpenFile, Changed<OpenFile>>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
) {
    let Some(file) = files.iter().last() else {
        return;
    };
    let Ok(mut window) = windows.single_mut() else {
        return;
    };
    let name = file.0.file_name().unwrap_or(file.0.as_os_str());
    window.title = format!("{} — bevscode", name.to_string_lossy());
}

/// The workspace and the file to open for `bevscode [PATH]`, run in `cwd`:
/// a directory is the workspace; a file is opened, in `cwd` if it is inside
/// it, else in its own directory; no path is `cwd` with no file. Paths are
/// canonical (no `.`, `..` or symlinks), so `../x` can't pass for inside
/// `cwd`; a path that doesn't exist is an error.
pub fn workspace_for(
    path: Option<&Path>,
    cwd: &Path,
) -> std::io::Result<(Workspace, Option<PathBuf>)> {
    let cwd = cwd.canonicalize()?;
    let Some(path) = path else {
        return Ok((Workspace { root: cwd }, None));
    };
    let path = cwd.join(path).canonicalize()?;
    if path.is_dir() {
        return Ok((Workspace { root: path }, None));
    }
    let root = if path.starts_with(&cwd) {
        cwd
    } else {
        path.parent().map_or(cwd.clone(), Path::to_path_buf)
    };
    Ok((Workspace { root }, Some(path)))
}
