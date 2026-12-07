//! The styled layer for [`bevy_code_editor`] and [`bevy_markdown`], built
//! on Bevy's Feathers, as `bevy_feathers` is for `bevy_ui_widgets`.
//!
//! - [`tokens`]: `bevscode.*` design tokens in Feathers' token namespace.
//! - [`extend_dark_theme`] / [`dark_theme`]: Feathers' dark theme with
//!   defaults for them.
//! - [`ThemedEditor`] / [`ThemedMarkdown`]: mark a widget and the theme
//!   styles it, falling back to the widget's own colours for tokens the
//!   theme lacks ([`theme_color`]).
//! - [`code_editor`] / [`markdown`]: scene functions assembling the widgets,
//!   themed.
//! - The editor gutter's drawing: icon images on its `GutterIcon` nodes and
//!   turning chevrons on its fold toggles ([`gutter`]).
//!
//! ```rust,no_run
//! use bevy::feathers::{theme::UiTheme, FeathersPlugins};
//! use bevy::prelude::*;
//!
//! App::new()
//!     .add_plugins((DefaultPlugins, FeathersPlugins))
//!     // ... and the widgets' own plugins (`CodeEditorPlugins`, `BevyMarkdownPlugin`).
//!     .add_plugins(bevscode::BevscodePlugin)
//!     .insert_resource(UiTheme(bevscode::dark_theme()))
//!     .add_systems(Startup, |mut commands: Commands| {
//!         commands.spawn(Camera2d);
//!         commands.spawn_scene(bevscode::markdown("# Hello"));
//!     })
//!     .run();
//! ```
//!
//! [`BevscodePlugin`] adds no other crate's plugins: the app adds Feathers
//! and the widget plugins.

use bevy::feathers::theme::UiTheme;
use bevy::prelude::*;

pub mod gutter;
mod scenes;
mod sync;
mod theme;
pub mod tokens;

pub use scenes::{code_editor, markdown};
pub use sync::{ThemedBackground, ThemedEditor, ThemedMarkdown};
pub use theme::{dark_theme, extend_dark_theme, theme_color};

/// Where the theme is written into the widgets.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BevscodeSystems {
    /// Theme tokens → widget colours. In `PostUpdate`, before the markdown
    /// view rebuilds.
    SyncTheme,
    /// Gutter icons and chevrons drawn. In `PostUpdate`, before UI layout.
    Gutter,
}

/// Syncs theme tokens into [`ThemedEditor`], [`ThemedMarkdown`] and
/// [`ThemedBackground`] entities from Feathers' [`UiTheme`] (inserting an
/// empty one if the app has none yet, so a theme inserted later, from a
/// `Startup` system say, still applies), and draws the editor gutter's
/// icons and fold chevrons (when the app has image assets).
pub struct BevscodePlugin;

impl Plugin for BevscodePlugin {
    fn build(&self, app: &mut App) {
        app.register_type::<ThemedEditor>()
            .register_type::<ThemedMarkdown>()
            .register_type::<ThemedBackground>()
            .register_type::<gutter::ChevronTurn>()
            // Feathers inits it too; without Feathers every token falls
            // back to the widgets' own colours until the app inserts one.
            .init_resource::<UiTheme>()
            .configure_sets(
                PostUpdate,
                BevscodeSystems::SyncTheme.before(bevy_markdown::MarkdownSystems::Rebuild),
            )
            .add_systems(
                PostUpdate,
                (
                    sync::sync_editors,
                    sync::sync_markdown,
                    sync::sync_backgrounds,
                )
                    .in_set(BevscodeSystems::SyncTheme),
            )
            .configure_sets(
                PostUpdate,
                BevscodeSystems::Gutter.before(bevy::ui::UiSystems::Prepare),
            )
            .add_systems(
                PostUpdate,
                (
                    // Whenever image assets appear, even after startup.
                    gutter::setup_icon_atlas
                        .run_if(resource_exists::<Assets<Image>>)
                        .run_if(not(resource_exists::<gutter::IconAtlas>)),
                    (
                        gutter::draw_gutter_icons,
                        gutter::draw_fold_chevrons,
                        gutter::turn_fold_chevrons,
                    )
                        .chain()
                        .run_if(resource_exists::<gutter::IconAtlas>),
                )
                    .chain()
                    .in_set(BevscodeSystems::Gutter),
            );
    }
}
