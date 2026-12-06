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
pub use self::editor_ui::EditorUiPlugin;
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

        app.register_type::<crate::types::events::FoldStateChanged>();
        app.add_message::<crate::input::CopyRequested>();
        app.init_resource::<crate::input::queue_filter::EscapePressed>();
        app.add_observer(crate::input::queue_filter::note_escape);
        crate::input::commands::register(app);

        #[cfg(feature = "lsp")]
        {
            app.init_resource::<crate::input::keyboard::TypedChars>();
            app.init_resource::<crate::input::keyboard::RenameOwnedKeys>();
            app.add_systems(
                PostUpdate,
                (
                    crate::input::keyboard::complete_after_typing,
                    crate::completion::follow_completion_query,
                    crate::completion::start_snippet_tabstops,
                )
                    .chain()
                    .in_set(crate::input::queue_filter::AfterEditSet),
            );
            app.add_systems(Update, crate::completion::close_completion_on_blur);
            app.add_observer(crate::completion::on_request_completion)
                .add_observer(crate::completion::on_apply_completion)
                .add_observer(crate::completion::on_dismiss_completion);
            app.register_type::<crate::completion::CompletionAccepted>()
                .register_type::<crate::completion::WordCompletion>();
            app.add_observer(crate::input::on_focused_keyboard);
        }

        app.add_observer(crate::input::on_fold_gutter_press);
        app.add_observer(crate::input::on_alt_click);
        app.add_observer(crate::input::on_click_past_eol_unfold);
        app.add_observer(crate::input::on_pointer_move_for_gutter_hover);
        app.add_observer(crate::input::on_pointer_leave_reset_hover);
        app.add_observer(crate::plugin::links::on_ctrl_click_open_url);
        app.add_observer(crate::plugin::links::on_pointer_move_for_link_hover);
        app.add_observer(crate::plugin::gutter_decorations::on_glyph_margin_press);
        app.register_type::<crate::plugin::gutter_decorations::GlyphMarginClicked>();
        #[cfg(feature = "lsp")]
        {
            app.add_observer(crate::input::on_ctrl_click_goto_definition);
            app.add_observer(crate::input::on_pointer_move_for_hover);
            app.add_observer(crate::input::on_pointer_out_for_hover);
            app.add_systems(Update, crate::input::tick_lsp_hover_timer.in_set(InputSet));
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
        #[cfg(feature = "lsp")]
        let group = group
            .add(EditorLspPlugin)
            .add(crate::lsp_ui_tempera::LspUiTemperaPlugin);
        group
    }
}

fn register_handler_systems(app: &mut App) {
    use crate::input::handlers::*;

    app.add_observer(multi_cursor::on_add_cursor_at_next_occurrence)
        .add_observer(multi_cursor::on_add_cursor_above)
        .add_observer(multi_cursor::on_add_cursor_below)
        .add_observer(multi_cursor::on_clear_secondary_cursors)
        .add_observer(goto_line::on_toggle_goto_line)
        .add_observer(folding::on_toggle_fold)
        .add_observer(folding::on_fold)
        .add_observer(folding::on_unfold)
        .add_observer(folding::on_fold_all)
        .add_observer(folding::on_unfold_all);

    app.add_systems(Update, (folding::emit_fold_state_changed,).in_set(InputSet));

    #[cfg(feature = "lsp")]
    app.add_observer(lsp::on_rename_symbol);
}

/// Reflection for the editor entity, its events and the behaviour settings
/// no narrower plugin owns.
fn register_editor_types(app: &mut App) {
    use crate::settings::*;
    app.register_type::<CodeEditor>()
        .register_type::<crate::types::SelectionHighlight>();
    app.register_type::<AutoEdit>()
        .register_type::<EditorTheme>()
        .register_type::<Find>()
        .register_type::<Folding>()
        .register_type::<Guides>()
        .register_type::<Indentation>()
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
