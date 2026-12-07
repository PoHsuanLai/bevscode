//! Minimal editable text field — proves `bevy_instanced_text_editor` works
//! standalone, without `bevy_code_editor`'s IDE features.
//!
//! Spawns one [`TextEditor`] entity with the engine's GPU rendering, plus
//! [`InstancedTextEditPlugin`] which gives you typed-character insertion, cursor
//! movement (via the editing-event observers), drag selection, scroll, and
//! clipboard copy out of the box.
//!
//! What you DON'T get here: line numbers, multi-cursor, folding, brackets,
//! syntax highlighting, LSP. That's the point — those live in the editor
//! crate one tier up.

use bevy::prelude::*;
use bevy::text::LineHeight;
use bevy::text::TextFont;
use bevy_instanced_text::prelude::*;
use bevy_instanced_text_editor::{InstancedTextEditPlugin, RopeBuffer, TextEditor};

fn main() {
    App::new()
        .add_plugins(examples_common::default_plugins(
            "bevy_instanced_text_editor — simple text input",
            (800, 400),
        ))
        // Feathers' Fira Mono.
        .add_plugins(bevy::feathers::FeathersPlugins)
        .add_plugins(InstancedTextPlugins)
        .add_plugins(InstancedTextEditPlugin)
        .add_systems(Startup, setup)
        .run();
}

fn setup(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mut focus: ResMut<bevy::input_focus::InputFocus>,
) {
    commands.spawn(Camera2d);

    let field = commands
        .spawn((
            TextEditor,
            InstancedText::<RopeBuffer>::new(RopeBuffer::new(
                "Type here. Arrows move, Shift+arrows select, drag to select.\n",
            )),
            TextFont::from_font_size(20.0)
                .with_font(asset_server.load(bevy::feathers::constants::fonts::MONO)),
            LineHeight::RelativeToFont(1.4),
            // A TextEditor is a UI node; without a size it lays out empty.
            Node {
                width: percent(100),
                height: percent(100),
                padding: UiRect::all(px(16)),
                ..default()
            },
            Name::new("simple-text-input"),
        ))
        .id();
    focus.set(field, bevy::input_focus::FocusCause::Navigated);
}
