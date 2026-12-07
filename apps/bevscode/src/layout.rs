//! The window's layout: the themed editor over a terminal panel, in one
//! flex column under one camera.

use bevscode::code_editor;
use bevy::prelude::*;
use bevy::scene::bsn;
use bevy_code_editor::settings::DEFAULT_BACKGROUND;
use bevy_code_editor::types::CodeEditor;
use bevy_terminal_emulator::prelude::TerminalView;

use crate::files::{OpenPath, Workspace};
use crate::terminal::user_shell;

/// The file to open in the editor once it exists.
#[derive(Resource, Clone, Debug)]
pub(crate) struct InitialFile(pub std::path::PathBuf);

/// The terminal panel's share of the window's height.
const TERMINAL_HEIGHT: f32 = 35.0;
const FONT: FontSize = FontSize::Px(14.0);

pub(crate) fn spawn_layout(workspace: Res<Workspace>, mut commands: Commands) {
    commands.spawn((
        Camera2d,
        Camera {
            clear_color: ClearColorConfig::Custom(DEFAULT_BACKGROUND),
            ..default()
        },
    ));
    let shell = user_shell(&workspace.root);
    let divider = BorderColor::all(Color::srgb(0.25, 0.25, 0.28));
    commands.spawn_scene(bsn! {
        #Ide
        Node {
            width: percent(100),
            height: percent(100),
            flex_direction: FlexDirection::Column,
        }
        Children [
            @code_editor(bsn! { TextFont { font_size: FONT } })
            Node {
                flex_grow: 1.0,
                min_height: px(0),
            }
            --
            #Terminal
            TerminalView
            shell
            TextFont { font_size: FONT }
            Node {
                height: percent(TERMINAL_HEIGHT),
                flex_shrink: 0.0,
                padding: UiRect::axes(px(12), px(6)),
                border: UiRect::top(px(1)),
            }
            divider
        ]
    });
}

/// The editor's focus, and the file it starts with.
pub(crate) fn on_editor_added(
    added: On<Add<CodeEditor>>,
    initial: Option<Res<InitialFile>>,
    mut focus: ResMut<bevy::input_focus::InputFocus>,
    mut commands: Commands,
) {
    let entity = added.entity;
    focus.set(entity, bevy::input_focus::FocusCause::Navigated);
    if let Some(file) = initial {
        commands.trigger(OpenPath {
            entity,
            path: file.0.clone(),
            reveal: None,
        });
        commands.remove_resource::<InitialFile>();
    }
}
