//! `bevscode [PATH]`: open a directory as the workspace, or a file in it.
//! With `BEVSCODE_SCREENSHOT` or `BEVSCODE_SCRIPT` set it runs headless
//! (`bevscode_headless`).

use bevscode_app::{workspace_for, IdePlugin, WidgetPlugins};
use bevy::feathers::theme::UiTheme;
use bevy::prelude::*;

const USAGE: &str = "usage: bevscode [PATH]

Opens PATH (a directory as the workspace, or a file) or the current directory.";

fn main() -> AppExit {
    let mut args = std::env::args_os().skip(1);
    let path = args.next().map(std::path::PathBuf::from);
    let flag = path
        .as_ref()
        .is_some_and(|p| p.to_string_lossy().starts_with('-'));
    if flag || args.next().is_some() {
        eprintln!("{USAGE}");
        return AppExit::error();
    }
    let cwd = std::env::current_dir().expect("the current directory");
    let (workspace, file) = match workspace_for(path.as_deref(), &cwd) {
        Ok(found) => found,
        Err(err) => {
            let shown = path.as_deref().unwrap_or(&cwd);
            eprintln!("bevscode: {}: {err}\n\n{USAGE}", shown.display());
            return AppExit::error();
        }
    };
    App::new()
        .add_plugins(bevscode_headless::headless_from_env(DefaultPlugins.set(
            WindowPlugin {
                primary_window: Some(Window {
                    title: "bevscode".into(),
                    resolution: (1280, 800).into(),
                    ..default()
                }),
                ..default()
            },
        )))
        .add_plugins(WidgetPlugins)
        .insert_resource(UiTheme(bevscode::dark_theme()))
        .add_plugins(IdePlugin { workspace, file })
        .run()
}
