use crate::types::*;
use bevy::app::{PluginGroup, PluginGroupBuilder};
use bevy::prelude::*;

pub mod brackets;
pub mod copy_highlight;
pub mod cursor;
#[cfg(feature = "lsp")]
pub mod diagnostic_underlines;
pub mod editor_ui;
pub mod folding;
pub mod gutter_decorations;
pub mod line_numbers;
pub mod links;
#[cfg(feature = "lsp")]
pub mod lsp;
pub mod scroll_animator;
pub mod syntax_highlighting;
pub mod ui_elements;

mod geometry_tests;

#[cfg(feature = "lsp")]
pub use self::lsp::EditorLspPlugin;

pub use self::brackets::BracketPlugin;
pub use self::cursor::CursorPlugin;
#[cfg(feature = "lsp")]
pub use self::diagnostic_underlines::{DiagnosticUnderlineRects, DocumentHighlightRects};
pub use self::editor_ui::{AutoResizeViewport, EditorUiPlugin};
pub use self::folding::FoldingPlugin;
pub use self::gutter_decorations::{
    DecorationKind, GlyphKind, GlyphMarginClicked, GlyphMarginRects, GlyphMarker, GlyphMarkers,
    GutterDecorations, GutterIcon, IconAtlas, LineDecoration, LineDecorationRects,
};
pub use self::links::{HoveredLink, LinkRange, LinkRanges, LinkRects};
pub use self::scroll_animator::{ScrollAnimator, ScrollAnimatorPlugin};

pub use self::syntax_highlighting::{EditorSyntaxState, SyntaxPlugin};

pub(crate) use self::cursor::update_cursor_line_highlight;
pub(crate) use self::line_numbers::{
    setup_gutter_text_view, sync_gutter_container, sync_gutter_text_font, sync_gutter_text_view,
};
pub(crate) use self::ui_elements::{
    update_fold_highlights, update_indent_guides, update_rulers, update_selection_highlight,
    update_whitespace_markers,
};

#[derive(Component)]
#[require(KeyRepeatState)]
pub struct EditorInputManager;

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
pub struct ActionDispatchSet;

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct ApplyStateSet;

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct RenderingSet;

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct EditorSetupSet;

/// Convenience trait for hosts adding their own per-action handler systems.
///
/// Drops a system into [`Update`] inside [`InputSet`] running after
/// [`ActionDispatchSet`] — the same wiring used by the built-in IDE handlers.
/// Hosts that want different scheduling can call `app.add_systems(...)`
/// directly with the public system-set markers from this module.
///
/// ```rust,no_run
/// # use bevy::prelude::*;
/// # use bevscode::prelude::*;
/// # use bevscode::plugin::EditorAppExt;
/// # #[derive(Message)] struct MyActionRequested;
/// # fn handle_my_action(_: MessageReader<MyActionRequested>) {}
/// # fn build(app: &mut App) {
/// app.add_message::<MyActionRequested>()
///    .add_editor_action_handler(handle_my_action);
/// # }
/// ```
pub trait EditorAppExt {
    /// Register a per-action handler system that runs after the action dispatcher.
    fn add_editor_action_handler<M>(
        &mut self,
        system: impl bevy::ecs::schedule::IntoScheduleConfigs<bevy::ecs::system::ScheduleSystem, M>,
    ) -> &mut Self;
}

impl EditorAppExt for App {
    fn add_editor_action_handler<M>(
        &mut self,
        system: impl bevy::ecs::schedule::IntoScheduleConfigs<bevy::ecs::system::ScheduleSystem, M>,
    ) -> &mut Self {
        self.add_systems(Update, system.in_set(InputSet).after(ActionDispatchSet));
        self
    }
}

/// Self-contained keybinding frontend: leafwing `InputManagerPlugin`, the
/// default `EditorInputManager` spawn, and the `dispatch_action_events` system.
///
/// Requires the `leafwing` feature, and is the only plugin that does. It is
/// also the only part of [`CodeEditorPlugins`] a host has to think about when
/// it owns its own input pipeline — two ways to opt out:
///
/// - **Turn the `leafwing` feature off.** This plugin ceases to exist, and the
///   host drives [`execute_editor_action`](crate::input::execute_editor_action)
///   from its own pipeline. Preferred: no leafwing in the dependency graph, and
///   no chance of two input systems binding the same key.
/// - **`.disable::<EditorDispatchPlugin>()`** with the feature left on, when the
///   host wants leafwing but its own `InputMap` or run conditions.
#[cfg(feature = "leafwing")]
#[derive(Default)]
pub struct EditorDispatchPlugin;

#[cfg(feature = "leafwing")]
impl Plugin for EditorDispatchPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(leafwing_input_manager::plugin::InputManagerPlugin::<
            crate::input::EditorAction,
        >::default());
        app.add_systems(PostStartup, spawn_default_input_manager);
        app.add_systems(
            Update,
            crate::input::dispatch_action_events
                .in_set(InputSet)
                .in_set(ActionDispatchSet),
        );
    }
}

/// Core editor plugin -- systems, observers, and event wiring.
/// Most hosts should use [`CodeEditorPlugins`] instead.
#[derive(Default)]
pub struct CodeEditorPlugin;

impl Plugin for CodeEditorPlugin {
    fn build(&self, app: &mut App) {
        register_editor_types(app);

        app.configure_sets(Update, (InputSet, ApplyStateSet).chain());
        // The editor applies queued commands in `PostUpdate`: bevscode takes
        // back the keys its popups own just before, and follows up on the
        // applied text just after.
        app.configure_sets(
            PostUpdate,
            (
                crate::input::queue_filter::QueueFilterSet
                    .before(bevy_instanced_text_editor::EditorSystems::Apply),
                crate::input::queue_filter::AfterEditSet
                    .after(bevy_instanced_text_editor::EditorSystems::Apply)
                    .before(bevy_instanced_text_editor::EditorSystems::Emit),
            ),
        );
        app.add_systems(
            PostUpdate,
            (
                crate::plugin::editor_ui::sync_editing_policy,
                crate::input::queue_filter::filter_focused_queue,
            )
                .chain()
                .in_set(crate::input::queue_filter::QueueFilterSet),
        );
        app.configure_sets(
            PostUpdate,
            RenderingSet
                .after(bevy_instanced_text::TextLayoutSystems)
                .before(bevy_instanced_text::TextViewRenderSystems),
        );

        app.add_message::<SaveRequested>();
        app.add_message::<OpenRequested>();
        app.add_message::<crate::types::events::FoldStateChanged>();
        app.register_type::<crate::types::events::FoldStateChanged>();
        app.add_message::<crate::types::events::SetLanguageRequested>();
        register_ide_action_events(app);

        #[cfg(feature = "lsp")]
        {
            app.init_resource::<crate::input::handlers::lsp_followup::PendingActionFollowup>();
            app.init_resource::<crate::input::keyboard::TypedChars>();
            app.init_resource::<crate::input::keyboard::RenameOwnedKeys>();
            app.add_systems(
                PostUpdate,
                (
                    crate::input::handlers::lsp_followup::lsp_followup,
                    crate::input::keyboard::complete_after_typing,
                )
                    .in_set(crate::input::queue_filter::AfterEditSet),
            );
            app.add_observer(crate::input::on_focused_keyboard);
        }

        app.add_observer(crate::input::on_fold_gutter_press);
        app.add_observer(crate::input::on_alt_click);
        app.add_observer(crate::input::on_click_past_eol_unfold);
        app.add_observer(crate::input::on_pointer_move_for_gutter_hover);
        app.add_observer(crate::plugin::links::on_ctrl_click_open_url);
        app.add_observer(crate::plugin::links::on_pointer_move_for_link_hover);
        app.add_observer(crate::plugin::gutter_decorations::on_glyph_margin_press);
        app.add_message::<crate::plugin::gutter_decorations::GlyphMarginClicked>();
        #[cfg(feature = "lsp")]
        {
            app.add_observer(crate::input::on_ctrl_click_goto_definition);
            app.add_observer(crate::input::on_pointer_move_for_hover);
            app.add_observer(crate::input::on_pointer_out_for_hover);
            app.add_systems(
                Update,
                crate::input::tick_lsp_hover_timer
                    .in_set(InputSet)
                    .after(ActionDispatchSet),
            );
        }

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
        #[cfg(feature = "lsp")]
        require_plugin::<bevy_lsp::LspPlugin>(
            app,
            "CodeEditorPlugin (with the `lsp` feature)",
            "`bevy_lsp::LspPlugin`",
        );
    }
}

/// The editor's own plugins, and only those (D2): the app adds what they
/// need, and each plugin's `finish` names anything missing.
///
/// ```rust,no_run
/// use bevy::prelude::*;
/// use bevscode::deps::{bevy_resvg::plugin::SvgPlugin, tempera::TemperaPlugins};
/// use bevscode::prelude::*;
///
/// App::new()
///     .add_plugins(DefaultPlugins)
///     .add_plugins(bevy_instanced_text::InstancedTextPlugins)
///     .add_plugins(bevy_instanced_text_editor::InstancedTextEditPlugin)
///     .add_plugins(bevy_tree_sitter::TreeSitterPlugin)
///     .add_plugins((TemperaPlugins, SvgPlugin))
///     // With the `lsp` feature: `bevy_lsp::LspPlugin` and
///     // `bevy_markdown::BevyMarkdownPlugin` too.
///     .add_plugins(CodeEditorPlugins)
///     .run();
/// ```
pub struct CodeEditorPlugins;

impl PluginGroup for CodeEditorPlugins {
    fn build(self) -> PluginGroupBuilder {
        let group = PluginGroupBuilder::start::<Self>()
            .add(CodeEditorPlugin)
            .add(CursorPlugin)
            .add(syntax_highlighting::SyntaxPlugin)
            .add(FoldingPlugin)
            .add(BracketPlugin)
            .add(EditorUiPlugin)
            .add(ScrollAnimatorPlugin)
            .add(crate::display_map::DisplayMapPlugin);
        let group = group.add(crate::ui_kit::BevscodePalettePlugin);
        // The keybinding frontend. Added last among the input plugins so a host
        // that keeps the feature can still `.disable::<EditorDispatchPlugin>()`
        // without disturbing the rest of the group.
        #[cfg(feature = "leafwing")]
        let group = group.add(EditorDispatchPlugin);
        #[cfg(feature = "lsp")]
        let group = group
            .add(EditorLspPlugin)
            .add(crate::lsp_ui_tempera::LspUiTemperaPlugin);
        group
    }
}

fn register_ide_action_events(app: &mut App) {
    use crate::input::action_events::*;

    macro_rules! register {
        ($($ty:ty),* $(,)?) => {
            $( app.add_message::<$ty>(); )*
        };
    }

    register!(
        CopyRequested,
        GotoLineRequested,
        RequestCompletionRequested,
        GotoDefinitionRequested,
        RenameSymbolRequested,
        AddCursorAtNextOccurrenceRequested,
        AddCursorAboveRequested,
        AddCursorBelowRequested,
        ClearSecondaryCursorsRequested,
        ToggleFoldRequested,
        FoldRequested,
        UnfoldRequested,
        FoldAllRequested,
        UnfoldAllRequested,
    );
}

fn register_handler_systems(app: &mut App) {
    use crate::input::handlers::*;

    app.add_systems(
        Update,
        (
            multi_cursor::handle_add_cursor_at_next_occurrence,
            multi_cursor::handle_add_cursor_above,
            multi_cursor::handle_add_cursor_below,
            multi_cursor::handle_clear_secondary_cursors,
            goto_line::handle_goto_line,
        )
            .in_set(InputSet)
            .after(ActionDispatchSet),
    );

    app.add_systems(
        Update,
        (
            folding::handle_toggle_fold,
            folding::handle_fold,
            folding::handle_unfold,
            folding::handle_fold_all,
            folding::handle_unfold_all,
        )
            .in_set(InputSet)
            .after(ActionDispatchSet),
    );

    app.add_systems(
        Update,
        folding::emit_fold_state_changed
            .in_set(InputSet)
            .after(folding::handle_unfold_all),
    );

    app.add_systems(
        Update,
        crate::syntax::language_swap::handle_set_language
            .in_set(InputSet)
            .after(ActionDispatchSet),
    );

    #[cfg(feature = "lsp")]
    app.add_systems(
        Update,
        (lsp::handle_request_completion, lsp::handle_rename_symbol)
            .in_set(InputSet)
            .after(ActionDispatchSet),
    );
}

/// Spawn the default `InputMap<EditorAction>` holder, unless the host already
/// spawned its own `EditorInputManager` (in which case its bindings win).
#[cfg(feature = "leafwing")]
fn spawn_default_input_manager(
    mut commands: Commands,
    existing: Query<(), With<EditorInputManager>>,
) {
    if !existing.is_empty() {
        return;
    }
    commands.spawn((
        EditorInputManager,
        crate::input::default_input_map(),
        Name::new("EditorInputManager"),
    ));
}

/// Reflection for the editor entity, its events and the behaviour settings
/// no narrower plugin owns.
fn register_editor_types(app: &mut App) {
    use crate::settings::*;
    app.register_type::<CodeEditor>()
        .register_type::<crate::types::KeyRepeatState>()
        .register_type::<OpenRequested>()
        .register_type::<SaveRequested>()
        .register_type::<crate::types::SelectionHighlight>()
        .register_type::<crate::input::EditorAction>();
    app.register_type::<AutoEdit>()
        .register_type::<EditorTheme>()
        .register_type::<Find>()
        .register_type::<Folding>()
        .register_type::<Guides>()
        .register_type::<Indentation>()
        .register_type::<KeyRepeatSettings>()
        .register_type::<Minimap>()
        .register_type::<Misc>()
        .register_type::<Padding>()
        .register_type::<Performance>()
        .register_type::<RenderLineHighlight>()
        .register_type::<RenderSettings>()
        .register_type::<RenderWhitespace>()
        .register_type::<Rulers>()
        .register_type::<SelectionConfig>()
        .register_type::<StickyScroll>()
        .register_type::<SyntaxColors>()
        .register_type::<Wrapping>();
}

/// Panic from a plugin's `finish` when `P`, which it needs, isn't in the
/// app. bevscode adds no other crate's plugins (D2), so the message names
/// what the app should add.
pub(crate) fn require_plugin<P: Plugin>(app: &App, needed_by: &str, add: &str) {
    assert!(
        app.is_plugin_added::<P>(),
        "{needed_by} needs `{}`: add {add} to the app. bevscode adds no other crate's plugins.",
        std::any::type_name::<P>(),
    );
}
