//! The window's layout: the themed editor over a terminal panel, over the
//! status bar, in one flex column under one camera.

use bevscode::code_editor;
use bevy::ecs::template::VecTemplate;
use bevy::feathers::constants::fonts;
use bevy::prelude::*;
use bevy::scene::bsn;
use bevy::text::FontSourceTemplate;
use bevy_code_editor::settings::DEFAULT_BACKGROUND;
use bevy_code_editor::types::CodeEditor;

use bevy_terminal_emulator::prelude::TerminalConfig;

use crate::files::{OpenPath, Workspace};
use crate::status::{StatusBar, StatusPosition, StatusServer};
use crate::terminal::user_shell;

/// The file to open in the editor once it exists.
#[derive(Resource, Clone, Debug)]
pub(crate) struct InitialFile(pub std::path::PathBuf);

/// The terminal panel's share of the window's height.
const TERMINAL_HEIGHT: f32 = 35.0;
const FONT: FontSize = FontSize::Px(14.0);
const STATUS_FONT: FontSize = FontSize::Px(12.0);

pub(crate) fn spawn_layout(workspace: Res<Workspace>, mut commands: Commands) {
    commands.spawn((
        Camera2d,
        Camera {
            clear_color: ClearColorConfig::Custom(DEFAULT_BACKGROUND),
            ..default()
        },
    ));
    commands.spawn_scene(ide_layout(user_shell(&workspace.root)));
}

/// Coding fonts patched with the Nerd Font icons shell prompts use (branch,
/// language logos): private-use characters no font Bevy ships has, and no
/// system falls back for by script. All about as wide as Fira Mono, so an
/// icon takes one cell; the symbols-only Nerd Fonts are left out, as their
/// wider icons push the rest of the row off the grid.
const NERD_FONTS: [&str; 7] = [
    "JetBrainsMono",
    "FiraCode",
    "FiraMono",
    "SauceCodePro",
    "Hack",
    "MesloLGS",
    "CaskaydiaCove",
];

/// Fira Mono, as the editor's, then an installed Nerd Font for the
/// characters it lacks. With none installed, those stay boxes.
fn terminal_font() -> FontSourceTemplate {
    // The `Mono` variant keeps icons inside their cell.
    let icons = NERD_FONTS.iter().flat_map(|name| {
        ["Nerd Font Mono", "Nerd Font"]
            .map(|variant| FontSourceTemplate::Family(format!("{name} {variant}").into()))
    });
    let mut fonts = vec![FontSourceTemplate::Handle(fonts::MONO.into())];
    fonts.extend(icons);
    FontSourceTemplate::List(VecTemplate(fonts))
}

/// The window's layout, with `shell` in the terminal panel: the editor
/// over the terminal over the status bar, filling the window.
pub fn ide_layout(shell: TerminalConfig) -> impl Scene {
    let divider = BorderColor::all(Color::srgb(0.25, 0.25, 0.28));
    bsn! {
        #Ide
        Node {
            width: percent(100),
            height: percent(100),
            // Without this the column is at least as tall as the editor's
            // text (a flex item's automatic minimum is its content), so the
            // panels below ran off the window's bottom.
            min_height: px(0),
            flex_direction: FlexDirection::Column,
        }
        Children [
            @code_editor(bsn! { TextFont { font_size: FONT } })
            Node {
                flex_grow: 1.0,
                min_height: px(0),
            }
            --
            @bevscode_terminal::terminal(shell)
            TextFont { font: {terminal_font()}, font_size: FONT }
            Node {
                height: percent(TERMINAL_HEIGHT),
                flex_shrink: 0.0,
                border: UiRect::top(px(1)),
            }
            divider
            --
            StatusBar
            Children [
                StatusServer
                TextFont { font: FontSourceTemplate::Handle(fonts::MONO), font_size: STATUS_FONT }
                --
                StatusPosition
                TextFont { font: FontSourceTemplate::Handle(fonts::MONO), font_size: STATUS_FONT }
            ]
        ]
    }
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
