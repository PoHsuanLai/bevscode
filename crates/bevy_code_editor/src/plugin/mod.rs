use crate::types::*;
use bevy::app::{PluginGroup, PluginGroupBuilder};
use bevy::prelude::*;

pub mod brackets;
pub mod copy_highlight;
pub mod cursor;
pub mod diagnostic_underlines;
pub mod editor_ui;
pub mod folding;
pub mod gutter_decorations;
pub mod line_numbers;
pub mod links;
pub mod scroll_animator;
pub mod syntax_highlighting;
pub mod ui_elements;

mod geometry_tests;

pub use self::brackets::BracketPlugin;
pub use self::cursor::CursorPlugin;
pub use self::editor_ui::EditorUiPlugin;
pub use self::folding::FoldingPlugin;
pub use self::gutter_decorations::{
    DecorationKind, GlyphKind, GlyphMarginClicked, GlyphMarker, GlyphMarkers, GutterDecorations,
    GutterFoldChevron, GutterIcon, GutterIconKind, LineDecoration,
};
pub use self::links::{HoveredLink, LinkRange, LinkRanges};
pub use self::scroll_animator::{ScrollAnimator, ScrollAnimatorPlugin};

pub use self::syntax_highlighting::{EditorSyntaxState, SyntaxPlugin};

pub(crate) use self::cursor::update_cursor_line_highlight;
pub(crate) use self::ui_elements::{
    update_fold_highlights, update_indent_guides, update_rulers, update_selection_highlight,
    update_whitespace_markers,
};

pub fn to_bevy_coords_dynamic(x: f32, y: f32, viewport_w: f32, viewport_h: f32) -> Vec3 {
    let world_x = -viewport_w / 2.0 + x;
    let world_y = viewport_h / 2.0 - y;
    Vec3::new(world_x, world_y, 0.0)
}

pub fn to_bevy_coords_left_aligned(
    x: f32,
    y: f32,
    viewport_w: f32,
    viewport_h: f32,
    scroll_x: f32,
) -> Vec3 {
    let world_x = -viewport_w / 2.0 + x - scroll_x;
    let world_y = viewport_h / 2.0 - y;
    Vec3::new(world_x, world_y, 0.0)
}

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct InputSet;

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct ApplyStateSet;

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct RenderingSet;

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct EditorSetupSet;

/// Core editor plugin -- systems, observers, and event wiring.
/// Most hosts should use [`CodeEditorPlugins`] instead. A host building its
/// own list adds the group's other plugins it wants; without
/// [`CompletionPlugin`](crate::completion::CompletionPlugin), a
/// `CompletionMenu` never opens.
#[derive(Default)]
pub struct CodeEditorPlugin;

impl Plugin for CodeEditorPlugin {
    fn build(&self, app: &mut App) {
        register_editor_types(app);
        crate::context_menu::build(app);

        app.configure_sets(Update, (InputSet, ApplyStateSet).chain());
        // The editor applies queued commands in `PostUpdate`: bevy_code_editor takes
        // back the keys its popups own just before, and follows up on the
        // applied text just after.
        app.configure_sets(
            PostUpdate,
            (
                crate::input::queue_filter::QueueFilterSet
                    .before(bevy_instanced_text_editor::EditorSystems::Apply),
                // So what losing focus queues is `keep_unfocused_selections`'
                // to take back, whatever else is in the schedule.
                bevy_instanced_text_editor::EditorSystems::Apply
                    .before(bevy::input_focus::InputFocusSystems::FocusChangeEvents),
                crate::input::queue_filter::AfterEditSet
                    .after(bevy_instanced_text_editor::EditorSystems::Apply)
                    .before(bevy_instanced_text_editor::EditorSystems::Emit),
            ),
        );
        app.add_systems(
            PostUpdate,
            (
                crate::plugin::editor_ui::sync_editing_policy,
                crate::input::queue_filter::filter_focused_queue
                    .in_set(crate::input::queue_filter::FocusedQueueFilter),
            )
                .chain()
                .in_set(crate::input::queue_filter::QueueFilterSet),
        );
        app.add_systems(
            PostUpdate,
            crate::input::queue_filter::keep_unfocused_selections
                .after(bevy::input_focus::InputFocusSystems::FocusChangeEvents)
                .before(bevy_instanced_text::TextEditSystems::ApplyEdits),
        );
        app.configure_sets(
            PostUpdate,
            RenderingSet
                .after(bevy_instanced_text::TextLayoutSystems)
                .before(bevy_instanced_text::TextViewRenderSystems),
        );

        app.register_type::<crate::types::events::FoldStateChanged>()
            .register_type::<crate::types::ModalOpen>();
        app.add_message::<crate::input::CopyRequested>();
        app.init_resource::<crate::input::queue_filter::EscapePressed>();
        app.add_observer(crate::input::queue_filter::note_escape);
        app.init_resource::<crate::input::queue_filter::LostFocus>();
        app.add_observer(crate::input::queue_filter::note_focus_lost);
        crate::input::commands::register(app);

        app.add_observer(crate::input::on_alt_click);
        app.add_observer(crate::input::on_click_past_eol_unfold);
        app.add_observer(crate::input::on_pointer_leave_reset_hover);
        app.add_observer(crate::plugin::links::on_ctrl_click_open_url);
        app.register_type::<crate::plugin::links::OpenLinkRequested>();
        app.add_observer(crate::plugin::links::on_pointer_move_for_link_hover);
        app.register_type::<crate::plugin::gutter_decorations::GlyphMarginClicked>();

        register_handler_systems(app);

        // After the editor's own plain-text copy, so the rich copy wins.
        app.add_systems(
            PostUpdate,
            crate::plugin::copy_highlight::handle_copy_with_highlighting
                .in_set(crate::input::queue_filter::AfterEditSet),
        );

        app.add_systems(
            Update,
            ui_elements::auto_scroll_to_cursor
                .run_if(ui_elements::should_auto_scroll)
                .in_set(ApplyStateSet),
        );
    }

    fn finish(&self, app: &mut App) {
        require_plugin::<bevy::input_focus::InputFocusPlugin>(
            app,
            "CodeEditorPlugin",
            "`DefaultPlugins` (or `InputFocusPlugin`)",
        );
        require_plugin::<bevy::input_focus::InputDispatchPlugin>(
            app,
            "CodeEditorPlugin",
            "`DefaultPlugins` (or `InputDispatchPlugin`)",
        );
        require_plugin::<bevy_instanced_text::InstancedTextPlugin>(
            app,
            "CodeEditorPlugin",
            "`bevy_instanced_text::InstancedTextPlugins`",
        );
        require_plugin::<bevy_instanced_text_editor::InstancedTextEditPlugin>(
            app,
            "CodeEditorPlugin",
            "`bevy_instanced_text_editor::InstancedTextEditPlugin`",
        );
    }
}

/// The editor's own plugins, and only those (D2): the app adds what they
/// need, and each plugin's `finish` names anything missing.
///
/// **Unstyled:** the gutter's fold toggles and glyph-margin icons are
/// placed, clickable nodes with no image (design D21). Add
/// `bevscode::BevscodePlugin` to draw them, or draw your own from
/// `GutterFoldChevron` / `GutterIcon`'s kind and colour.
///
/// ```rust,no_run
/// use bevy::prelude::*;
/// use bevy_code_editor::prelude::*;
///
/// App::new()
///     .add_plugins(DefaultPlugins)
///     .add_plugins(bevy_instanced_text::InstancedTextPlugins)
///     .add_plugins(bevy_instanced_text_editor::InstancedTextEditPlugin)
///     .add_plugins(bevy_tree_sitter::TreeSitterPlugin)
///     // For a language server: `bevy_lsp::LspPlugin` and
///     // `bevy_code_editor_lsp::EditorLspPlugin`.
///     .add_plugins(CodeEditorPlugins)
///     // The styled layer, which draws the gutter's icons and chevrons
///     // (it needs bevy_markdown's plugin too, for its markdown views):
///     // .add_plugins((bevy_markdown::BevyMarkdownPlugin, bevscode::BevscodePlugin))
///     .run();
/// ```
pub struct CodeEditorPlugins;

impl PluginGroup for CodeEditorPlugins {
    fn build(self) -> PluginGroupBuilder {
        PluginGroupBuilder::start::<Self>()
            .add(CodeEditorPlugin)
            .add(CursorPlugin)
            .add(syntax_highlighting::SyntaxPlugin)
            .add(FoldingPlugin)
            .add(BracketPlugin)
            .add(EditorUiPlugin)
            .add(crate::gutter::GutterPlugin)
            .add(ScrollAnimatorPlugin)
            .add(crate::display_map::DisplayMapPlugin)
            .add(crate::popup::PopupBehavioursPlugin)
            .add(crate::completion::CompletionPlugin)
            .add(crate::diagnostics::DiagnosticsPlugin)
            .add(crate::annotations::InlineAnnotationsPlugin)
            .add(crate::highlights::RangeHighlightsPlugin)
    }
}

fn register_handler_systems(app: &mut App) {
    use crate::input::handlers::*;

    app.add_observer(multi_cursor::on_add_cursor_at_next_occurrence)
        .add_observer(multi_cursor::on_add_cursor_above)
        .add_observer(multi_cursor::on_add_cursor_below)
        .add_observer(multi_cursor::on_clear_secondary_cursors)
        .add_observer(goto_line::on_toggle_goto_line)
        .add_observer(goto_line::on_goto_line_field_added)
        .add_observer(goto_line::on_goto_line_field_key)
        .add_observer(goto_line::on_goto_line_field_blur)
        .add_observer(crate::input::keep_field_keys::<crate::types::GotoLineField>)
        .add_observer(crate::input::refocus_editor_when_field_goes::<crate::types::GotoLineField>)
        .add_observer(folding::on_toggle_fold)
        .add_observer(folding::on_fold)
        .add_observer(folding::on_unfold)
        .add_observer(folding::on_fold_all)
        .add_observer(folding::on_unfold_all);

    app.register_type::<folding::FoldTransitions>()
        .add_systems(Update, (folding::emit_fold_state_changed,).in_set(InputSet));
}

/// Reflection for the editor entity, its events and the behaviour settings
/// no narrower plugin owns.
fn register_editor_types(app: &mut App) {
    use crate::settings::*;
    app.register_type::<CodeEditor>()
        .register_type::<crate::types::SelectionHighlight>();
    app.register_type::<AutoEdit>()
        .register_type::<EditorDecorationColors>()
        .register_type::<Folding>()
        .register_type::<Guides>()
        .register_type::<Indentation>()
        .register_type::<Misc>()
        .register_type::<RenderLineHighlight>()
        .register_type::<RenderSettings>()
        .register_type::<RenderWhitespace>()
        .register_type::<Rulers>()
        .register_type::<SelectionConfig>()
        .register_type::<SyntaxColors>();
}

/// Panic from a plugin's `finish` when `P`, which it needs, isn't in the
/// app. bevy_code_editor adds no other crate's plugins (D2), so the message names
/// what the app should add.
pub fn require_plugin<P: Plugin>(app: &App, needed_by: &str, add: &str) {
    assert!(
        app.is_plugin_added::<P>(),
        "{needed_by} needs `{}`: add {add} to the app. bevy_code_editor adds no other crate's plugins.",
        std::any::type_name::<P>(),
    );
}
