//! Editor-core plugin: applies commands to every selection of each
//! [`TextEditor`](crate::TextEditor) and reports edits.

use bevy::prelude::*;
use bevy_instanced_text::widgets::InstancedTextWidgetsPlugin;
use bevy_instanced_text::{TextEditSystems, TextLayoutSystems};

use crate::apply::{apply_editor_commands, emit_edits, EditorSystems};
use crate::text::RopeBuffer;

/// Keyboard, IME and pointer input come from `bevy_instanced_text`'s widgets
/// plugin (added here if missing); this plugin applies what they queue.
#[derive(Clone, Copy, Debug, Default)]
pub struct InstancedTextEditPlugin;

impl Plugin for InstancedTextEditPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<InstancedTextWidgetsPlugin<RopeBuffer>>() {
            app.add_plugins(InstancedTextWidgetsPlugin::<RopeBuffer>::editable());
        }
        app.add_plugins(bevy_instanced_text::TextContentPlugin::<RopeBuffer>::default());

        app.register_type::<crate::TextEditor>()
            .register_type::<crate::IndentConfig>()
            .register_type::<crate::AutoEdits>()
            .register_type::<crate::OnEdit>()
            .register_type::<crate::TabMovesFocus>()
            .register_type::<crate::TextSource>();
        app.add_observer(crate::keyboard::on_editor_keyboard);

        app.configure_sets(
            PostUpdate,
            (
                EditorSystems::Apply.before(TextEditSystems::ApplyEdits),
                EditorSystems::Emit
                    .after(TextEditSystems::ApplyEdits)
                    .before(TextLayoutSystems),
            ),
        );
        app.add_systems(
            PostUpdate,
            (
                (crate::commands::load_text_sources, apply_editor_commands)
                    .chain()
                    .in_set(EditorSystems::Apply),
                emit_edits.in_set(EditorSystems::Emit),
            ),
        );
    }
}
