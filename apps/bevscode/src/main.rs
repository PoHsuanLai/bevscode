//! `bevscode [PATH]`: open a directory as the workspace, or a file in it.

use bevscode_app::{workspace_for, IdePlugin, WidgetPlugins};
use bevy::feathers::theme::UiTheme;
use bevy::prelude::*;

fn main() -> AppExit {
    let path = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    let cwd = std::env::current_dir().expect("the current directory");
    let (workspace, file) = workspace_for(path.as_deref(), &cwd);
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "bevscode".into(),
                resolution: (1280, 800).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins(WidgetPlugins)
        .insert_resource(UiTheme(bevscode::dark_theme()))
        .add_plugins(IdePlugin { workspace, file })
        .run()
}
