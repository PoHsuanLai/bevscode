use bevy::app::PluginGroupBuilder;
use bevy::prelude::*;
use bevy_instanced_text::widgets::InstancedTextWidgetsPlugin;
use bevy_instanced_text::TextLayoutSystems;

use crate::drain::drain_pty_events;
use crate::messages::*;
use crate::text::{
    TerminalBlockState, TerminalColorPalette, TerminalConfig, TerminalDefaultBackground,
    TerminalGridSnapshot, TerminalInputMode, TerminalScrollFollow, TerminalScrollback,
    TerminalShellInfo, TerminalView,
};

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct TerminalPtyDrainSet;

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct TerminalApplyStateSet;

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct TerminalSnapshotSet;

/// Terminal renderer plugin (no PTY). Add [`crate::TerminalPtyPlugin`] for
/// native PTY, or supply your own session for WASM / custom IO.
///
/// It adds no other crate's plugins. The app adds Bevy's `InputFocusPlugin`
/// and `InputDispatchPlugin` (both in `DefaultPlugins`),
/// `bevy_instanced_text`'s `InstancedTextPlugins`, and
/// `InstancedTextWidgetsPlugin::<String>` (pointer selection, wheel scroll,
/// copy, focus and a11y on the read-only grid). A missing one is named when
/// the app starts. Drawing is `InstancedTextPlugins`' render plugin, which
/// isn't checked: a headless app leaves it out.
#[derive(Default)]
pub struct TerminalPlugin;

/// Panic naming `P` if the app hasn't added it.
pub(crate) fn require_plugin<P: Plugin>(app: &App, needed_by: &str, add: &str) {
    assert!(
        app.is_plugin_added::<P>(),
        "{needed_by} needs `{}`: add {add} to the app. bevy_terminal_emulator adds no other \
         crate's plugins.",
        std::any::type_name::<P>(),
    );
}

impl Plugin for TerminalPlugin {
    fn finish(&self, app: &mut App) {
        require_plugin::<bevy::input_focus::InputFocusPlugin>(
            app,
            "TerminalPlugin",
            "`bevy::input_focus::InputFocusPlugin` (in `DefaultPlugins`)",
        );
        require_plugin::<bevy::input_focus::InputDispatchPlugin>(
            app,
            "TerminalPlugin",
            "`bevy::input_focus::InputDispatchPlugin` (in `DefaultPlugins`)",
        );
        require_plugin::<bevy_instanced_text::InstancedTextPlugin>(
            app,
            "TerminalPlugin",
            "`bevy_instanced_text::InstancedTextPlugins`",
        );
        require_plugin::<bevy_instanced_text::GlyphAtlasPlugin>(
            app,
            "TerminalPlugin",
            "`bevy_instanced_text::InstancedTextPlugins`",
        );
        require_plugin::<InstancedTextWidgetsPlugin<String>>(
            app,
            "TerminalPlugin",
            "`bevy_instanced_text::widgets::InstancedTextWidgetsPlugin::<String>::default()`",
        );
    }

    fn build(&self, app: &mut App) {
        app.register_type::<TerminalView>()
            .register_type::<TerminalConfig>()
            .register_type::<TerminalGridSnapshot>()
            .register_type::<TerminalShellInfo>()
            .register_type::<TerminalInputMode>()
            .register_type::<TerminalBlockState>()
            .register_type::<TerminalColorPalette>()
            .register_type::<TerminalDefaultBackground>()
            .register_type::<TerminalScrollback>()
            .register_type::<TerminalScrollFollow>()
            .register_type::<crate::text::ScrollFollowState>()
            .register_type::<TerminalExited>()
            .register_type::<TerminalTitleChanged>()
            .register_type::<TerminalBell>()
            .register_type::<TerminalReady>()
            .register_type::<TerminalSpawnFailed>()
            .register_type::<TerminalCwdChanged>()
            .register_type::<TerminalBlockFinished>()
            .register_type::<TerminalBlockSelected>()
            .register_type::<TerminalScrollFollowChanged>()
            .register_type::<TerminalWriteBytes>()
            .register_type::<TerminalRunCommand>()
            .register_type::<TerminalCopySelection>()
            .register_type::<TerminalPaste>()
            .register_type::<TerminalResize>()
            .register_type::<TerminalScrollTo>()
            .register_type::<TerminalScrollToBottom>()
            .register_type::<TerminalScrollToTop>()
            .register_type::<TerminalSendSignal>()
            .register_type::<TerminalFocus>()
            .register_type::<TerminalClear>();

        app.add_message::<TerminalExited>()
            .add_message::<TerminalTitleChanged>()
            .add_message::<TerminalBell>()
            .add_message::<TerminalReady>()
            .add_message::<TerminalSpawnFailed>()
            .add_message::<TerminalCwdChanged>()
            .add_message::<TerminalBlockFinished>()
            .add_message::<TerminalBlockSelected>()
            .add_message::<TerminalScrollFollowChanged>()
            .add_message::<TerminalWriteBytes>()
            .add_message::<TerminalRunCommand>()
            .add_message::<TerminalCopySelection>()
            .add_message::<TerminalPaste>()
            .add_message::<TerminalResize>()
            .add_message::<TerminalScrollTo>()
            .add_message::<TerminalScrollToBottom>()
            .add_message::<TerminalScrollToTop>()
            .add_message::<TerminalKeyInput>()
            .add_message::<TerminalSendSignal>()
            .add_message::<TerminalFocus>()
            .add_message::<TerminalClear>();

        app.configure_sets(
            Update,
            (
                TerminalPtyDrainSet,
                TerminalApplyStateSet.after(TerminalPtyDrainSet),
                TerminalSnapshotSet.after(TerminalApplyStateSet),
            )
                .chain(),
        );
        app.configure_sets(Update, TextLayoutSystems.after(TerminalSnapshotSet));

        app.add_systems(
            Update,
            (warn_session_without_screen, drain_pty_events)
                .chain()
                .in_set(TerminalPtyDrainSet),
        );
        app.add_systems(
            Update,
            crate::viewport::sync_terminal_size.in_set(TerminalApplyStateSet),
        );
        app.add_systems(
            Update,
            (
                crate::clipboard::handle_copy_selection,
                crate::clipboard::resolve_pending_paste,
                crate::clipboard::handle_paste,
                crate::clipboard::handle_write_bytes,
                crate::clipboard::handle_run_command,
                crate::clipboard::handle_resize,
                crate::clipboard::handle_scroll_to,
                crate::clipboard::handle_scroll_to_bottom,
                crate::clipboard::handle_scroll_to_top,
                crate::clipboard::handle_key_input,
                crate::clipboard::handle_focus,
                crate::clipboard::handle_clear,
            )
                .in_set(TerminalApplyStateSet),
        );
        app.add_systems(
            Update,
            crate::clipboard::emit_scroll_follow_changed
                .in_set(TerminalSnapshotSet)
                .after(crate::pipeline::sync_grid_snapshot),
        );
        app.add_systems(
            Update,
            crate::pipeline::sync_grid_snapshot.in_set(TerminalSnapshotSet),
        );
        app.add_systems(
            Update,
            crate::blocks::extract_blocks
                .in_set(TerminalSnapshotSet)
                .after(crate::pipeline::sync_grid_snapshot),
        );

        app.register_type::<crate::cursor::TerminalCursorCell>();
        app.add_systems(
            Update,
            (
                crate::cursor::track_cursor_blink,
                crate::cursor::push_terminal_caret,
            )
                .chain()
                .in_set(TerminalSnapshotSet)
                .after(crate::pipeline::sync_grid_snapshot),
        );

        app.add_observer(crate::input::on_focused_terminal_keyboard);
        app.add_observer(crate::picking_backend::on_terminal_block_press);
    }
}

/// A session with no screen does nothing (nothing reads its output, and the
/// PTY backend leaves the view alone), so say so instead of failing quietly.
fn warn_session_without_screen(
    q: Query<
        Entity,
        (
            Added<crate::TerminalSession>,
            Without<crate::TerminalScreen>,
        ),
    >,
) {
    for entity in &q {
        warn!(
            "bevy_terminal: {entity:?} has a TerminalSession but no TerminalScreen; \
             insert the screen made with TerminalScreen::new alongside it"
        );
    }
}

/// The terminal's plugins: [`TerminalPlugin`] and, with the `pty` feature,
/// the native PTY backend. Like [`TerminalPlugin`], it adds no other
/// crate's plugins.
pub struct TerminalPlugins;

impl PluginGroup for TerminalPlugins {
    fn build(self) -> PluginGroupBuilder {
        #[allow(unused_mut)]
        let mut group = PluginGroupBuilder::start::<Self>().add(TerminalPlugin);
        #[cfg(feature = "pty")]
        {
            group = group.add(crate::session::TerminalPtyPlugin);
        }
        group
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The terminal adds no other crate's plugins; a missing one is named.
    #[test]
    #[should_panic(expected = "InstancedTextWidgetsPlugin")]
    fn a_missing_prerequisite_is_named_when_the_app_starts() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            bevy::input::InputPlugin,
            bevy::input_focus::InputFocusPlugin,
            bevy::input_focus::InputDispatchPlugin,
            bevy::asset::AssetPlugin::default(),
            bevy::image::ImagePlugin::default(),
            bevy::text::TextPlugin,
            bevy_instanced_text::GlyphAtlasPlugin,
            bevy_instanced_text::InstancedTextPlugin,
            TerminalPlugin,
        ));
        app.finish();
    }
}
