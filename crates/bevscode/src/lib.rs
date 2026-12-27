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
//! - The editor's context menu, on Bevy's `MenuPopup` ([`context_menu`]).
//! - With the `lsp` feature, views of the language-server adapter's popups
//!   (`popups`): completion, hover, signature help, code actions and the
//!   rename field.
//!
//! ```rust,no_run
//! use bevy::feathers::{theme::UiTheme, FeathersPlugins};
//! use bevy::prelude::*;
//!
//! App::new()
//!     .add_plugins((DefaultPlugins, FeathersPlugins))
//!     // ... and the widgets' own plugins (`CodeEditorPlugins`, and
//!     // `bevy_markdown::BevyMarkdownPlugin`, which this checks for).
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

pub mod context_menu;
pub mod fields;
pub mod gutter;
#[cfg(feature = "lsp")]
pub mod popups;
mod scenes;
mod sync;
mod terminal;
mod theme;
pub mod tokens;

pub use scenes::{code_editor, markdown, LINE_HEIGHT};
pub use sync::{ThemedBackground, ThemedBorder, ThemedEditor, ThemedMarkdown, ThemedText};
pub use terminal::{terminal_colors, TerminalColors};
pub use theme::{dark_theme, extend_dark_theme, theme_color};

/// Where the theme is written into the widgets.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BevscodeSystems {
    /// Theme tokens → widget colours. In `PostUpdate`, before the markdown
    /// view rebuilds.
    SyncTheme,
    /// Gutter icons and chevrons drawn. In `PostUpdate`, before UI layout.
    Gutter,
    /// The editor context menu, and with the `lsp` feature the adapter's
    /// popup cards, spawned, rebuilt or despawned from their state. In `PostUpdate`, after the editor's
    /// edits are applied and before the theme sync and UI layout.
    Popups,
}

/// Syncs theme tokens into [`ThemedEditor`], [`ThemedMarkdown`],
/// [`ThemedBackground`], [`ThemedText`] and [`ThemedBorder`] entities from
/// Feathers' [`UiTheme`] (inserting an empty one if the app has none yet,
/// so a theme inserted later, from a `Startup` system say, still applies),
/// and draws the editor gutter's icons and fold chevrons (when the app has
/// image assets), and an editor's go-to-line box while it's open. Its text
/// fields (go to line, rename) are Bevy's `TextInput`: they take keys with
/// `TextInputPlugin`, in `UiWidgetsPlugins`. It draws each editor's context
/// menu with Bevy's `MenuPopup` (`MenuPlugin`).
///
/// With the `lsp` feature it also draws the language-server adapter's
/// popups, and inserts the adapter's `LspPopupsPresented` so they take keys.
/// A hover's Copy button needs `ButtonPlugin`.
/// Cards and the menu are placed by Bevy's `PopoverPlugin`. All of them are
/// in `UiWidgetsPlugins`, which `DefaultPlugins` adds when Bevy's
/// `bevy_ui_widgets` feature is on (Feathers turns it on). An app without
/// it adds them; the plugin names them at startup if they're missing.
pub struct BevscodePlugin;

impl Plugin for BevscodePlugin {
    fn build(&self, app: &mut App) {
        app.register_type::<ThemedEditor>()
            .register_type::<ThemedMarkdown>()
            .register_type::<ThemedBackground>()
            .register_type::<ThemedText>()
            .register_type::<ThemedBorder>()
            .register_type::<gutter::ChevronTurn>()
            .register_type::<fields::GotoLineBox>()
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
                    fields::sync_goto_line_boxes,
                    sync::sync_editors,
                    sync::sync_markdown,
                    sync::sync_themed::<ThemedBackground>,
                    sync::sync_themed::<ThemedText>,
                    sync::sync_themed::<ThemedBorder>,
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
        app.configure_sets(
            PostUpdate,
            BevscodeSystems::Popups
                .after(bevy_code_editor::input::queue_filter::AfterEditSet)
                .before(BevscodeSystems::SyncTheme)
                .before(bevy::ui::UiSystems::Prepare),
        );
        context_menu::add_systems(app, BevscodeSystems::Popups);
        #[cfg(feature = "lsp")]
        {
            app.init_resource::<bevy_code_editor_lsp::lsp_ui::LspPopupsPresented>();
            popups::add_systems(app, BevscodeSystems::Popups);
        }
    }

    fn finish(&self, app: &mut App) {
        // The scenes' text is in Feathers' Fira Mono, which Feathers'
        // plugin registers: without it the text has no font. A warning,
        // not a panic: views and tests without the scenes don't need it.
        if !app.is_plugin_added::<bevy::feathers::FeathersCorePlugin>() {
            warn!(
                "BevscodePlugin: the `code_editor` and terminal scenes use Feathers' Fira Mono; \
                 add `bevy::feathers::FeathersPlugins` or their text has no font."
            );
        }
        // Without it markdown views (the `markdown` scene, hover cards)
        // stay empty, with no error.
        assert!(
            app.is_plugin_added::<bevy_markdown::BevyMarkdownPlugin>(),
            "BevscodePlugin's markdown views need `bevy_markdown::BevyMarkdownPlugin`: \
             add it to the app. bevscode adds no other crate's plugins."
        );
        assert!(
            app.is_plugin_added::<bevy::ui_widgets::popover::PopoverPlugin>()
                && app.is_plugin_added::<bevy::ui_widgets::MenuPlugin>(),
            "BevscodePlugin's popups and context menu need \
             `bevy::ui_widgets::popover::PopoverPlugin` and `bevy::ui_widgets::MenuPlugin`: \
             add them, or `bevy::ui_widgets::UiWidgetsPlugins`, to the app. bevscode adds \
             no other crate's plugins."
        );
        #[cfg(feature = "lsp")]
        assert!(
            app.is_plugin_added::<bevy::ui_widgets::ButtonPlugin>(),
            "BevscodePlugin's hover cards need `bevy::ui_widgets::ButtonPlugin` for their \
             Copy button: add it, or `bevy::ui_widgets::UiWidgetsPlugins`, to the app. \
             bevscode adds no other crate's plugins."
        );
    }
}
