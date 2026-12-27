//! CommonMark renderer for `bevy_ui` + `bevy_text`.
//!
//! Put a [`MarkdownSource`] on an entity: it is parsed into a
//! [`MarkdownDocument`] (the model) and drawn by the [`Markdown`] view as
//! UI children, rebuilt whenever the document is replaced or a theme
//! component changes. A provider can insert a [`MarkdownDocument`]
//! directly.
//!
//! ```rust,no_run
//! use bevy::prelude::*;
//! use bevy_markdown::prelude::*;
//!
//! fn setup(mut commands: Commands, assets: Res<AssetServer>) {
//!     commands.spawn(Camera2d);
//!     commands.spawn((
//!         MarkdownSource::from("# Hello\n\nSome **bold** text."),
//!         // The body font and size; headings and gaps scale with it.
//!         TextFont {
//!             font: assets.load("fonts/Inter.ttf").into(),
//!             font_size: FontSize::Px(15.0),
//!             ..default()
//!         },
//!         MarkdownFonts {
//!             mono: assets.load("fonts/FiraMono.ttf").into(),
//!             ..default()
//!         },
//!         Node {
//!             flex_direction: FlexDirection::Column,
//!             padding: UiRect::all(Val::Px(16.0)),
//!             ..default()
//!         },
//!     ));
//! }
//!
//! App::new()
//!     .add_plugins(DefaultPlugins)
//!     .add_plugins(BevyMarkdownPlugin)
//!     .add_systems(Startup, setup)
//!     .run();
//! ```
//!
//! # Features
//!
//! - `picking` (default): clicking a link fires [`LinkClicked`] (needs
//!   Bevy's UI picking backend in the app, as `DefaultPlugins` has).
//! - `syntect` (default): highlights fenced code blocks with
//!   `syntect::SyntectHighlighter`, pure Rust. Without it, blocks stay
//!   plain unless a view's [`MarkdownHighlighter`] wraps your own
//!   [`CodeHighlighter`].
//!
//! The crate enables only the Bevy features it uses (`bevy_ui`,
//! `bevy_text`, `bevy_color`, `bevy_asset`): no renderer and no font. The
//! app needs Bevy's UI rendering (`bevy_ui_render`) and a font (Bevy's
//! `default_font` feature, or the view's `TextFont` and [`MarkdownFonts`]).

pub mod blocks;
pub mod highlight;
pub mod links;
pub mod parse;
mod plain;
pub mod spawn;
#[cfg(feature = "syntect")]
pub mod syntect;
pub mod theme;

use bevy::prelude::*;
use bevy::text::LineHeight;

pub use highlight::{CodeColors, CodeHighlighter, CodeSpan, MarkdownHighlighter, NoHighlight};
pub use links::{LinkClicked, LinkTarget};
pub use parse::{parse, Block, ColumnAlignment, Inline, InlineStyle, ListEntry};
pub use plain::plain_text;
pub use spawn::spawn_markdown;
pub use theme::{
    MarkdownColors, MarkdownFonts, MarkdownPalette, MarkdownTheme, HEADING_SCALES,
    INLINE_CODE_SCALE,
};

/// A parsed markdown document: the model a [`Markdown`] view draws.
///
/// Fill it from CommonMark with [`MarkdownSource`] or
/// [`MarkdownDocument::parse`], or build the blocks yourself (a provider
/// streaming a reply, say). Immutable: insert a new one to change it; each
/// insert rebuilds the view.
#[derive(Component, Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(Component, Default, Debug, PartialEq, Clone)]
#[component(immutable)]
pub struct MarkdownDocument(pub Vec<Block>);

impl MarkdownDocument {
    /// Parses CommonMark.
    pub fn parse(source: &str) -> Self {
        Self(parse(source))
    }

    /// The document as it reads, without markup, for a copy command (see
    /// [`plain_text`]).
    pub fn plain_text(&self) -> String {
        plain_text(&self.0)
    }
}

/// CommonMark source: each insert parses it into the entity's
/// [`MarkdownDocument`], replacing whatever document was there. Use either a
/// source or documents you insert yourself, not both. Immutable: insert a
/// new one to change it.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Component, Default, Debug, PartialEq, Clone)]
#[component(immutable)]
#[require(Markdown)]
pub struct MarkdownSource(pub String);

impl<S: Into<String>> From<S> for MarkdownSource {
    fn from(source: S) -> Self {
        Self(source.into())
    }
}

/// The view: draws the entity's [`MarkdownDocument`] as `Node`/`Text`/
/// `TextSpan` children, sized from its `TextFont` and `LineHeight`, rebuilt (once per frame, in
/// [`MarkdownSystems::Rebuild`]) when the view or its document is inserted
/// or a theme component changes. Fenced code is highlighted by the view's
/// [`MarkdownHighlighter`] and coloured by its [`CodeColors`].
#[derive(Component, Clone, Copy, Debug, Default, Reflect)]
#[reflect(Component, Default, Debug, Clone)]
#[require(
    Node = Markdown::node(),
    MarkdownDocument,
    TextFont,
    TextColor,
    LineHeight = theme::DEFAULT_LINE_HEIGHT,
    MarkdownFonts,
    MarkdownColors,
    MarkdownHighlighter
)]
pub struct Markdown;

impl Markdown {
    /// The view's own `Node` when it has none: its blocks stacked in a
    /// column. A `Node` of the host's replaces it whole, so one that sets
    /// padding or a width sets `flex_direction: FlexDirection::Column` too.
    pub fn node() -> Node {
        Node {
            flex_direction: FlexDirection::Column,
            ..default()
        }
    }
}

/// The view's children are out of date: inserted when the view or its
/// document is, cleared by [`MarkdownSystems::Rebuild`].
#[derive(Component, Clone, Copy, Debug, Default, Reflect)]
#[reflect(Component, Default, Debug, Clone)]
pub struct MarkdownStale;

/// Where views are rebuilt: in [`PostUpdate`], before UI layout, so a view
/// changed this frame is laid out this frame.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MarkdownSystems {
    Rebuild,
    /// Starts code-block highlights and recolours the blocks whose result
    /// is in, after [`MarkdownSystems::Rebuild`].
    Highlight,
}

/// Adds the observers that parse sources and mark views stale, and the
/// system that rebuilds stale or re-themed views. Adds no other plugin.
pub struct BevyMarkdownPlugin;

impl Plugin for BevyMarkdownPlugin {
    fn build(&self, app: &mut App) {
        blocks::register(app);
        #[cfg(feature = "picking")]
        app.add_observer(links::click_links);
        app.register_type::<Markdown>()
            .register_type::<MarkdownSource>()
            .register_type::<MarkdownDocument>()
            .register_type::<MarkdownStale>()
            .register_type::<MarkdownColors>()
            .register_type::<LinkTarget>()
            .register_type::<Block>()
            .register_type::<Inline>()
            .register_type::<InlineStyle>()
            .register_type::<ListEntry>()
            .register_type::<ColumnAlignment>()
            .add_observer(parse_source)
            .add_observer(mark_stale::<MarkdownDocument>)
            .add_observer(mark_stale::<Markdown>)
            // `CodeColors` is optional: removing it switches to a preset.
            .add_observer(mark_stale_on_remove::<CodeColors>)
            .configure_sets(
                PostUpdate,
                (MarkdownSystems::Rebuild, MarkdownSystems::Highlight)
                    .chain()
                    .before(bevy::ui::UiSystems::Prepare),
            )
            .add_systems(
                PostUpdate,
                (
                    rebuild_views.in_set(MarkdownSystems::Rebuild),
                    highlight::highlight_pending.in_set(MarkdownSystems::Highlight),
                ),
            );
    }
}

type ThemeChanged = Or<(
    Changed<TextFont>,
    Changed<TextColor>,
    Changed<LineHeight>,
    Changed<MarkdownFonts>,
    Changed<MarkdownColors>,
    Changed<CodeColors>,
    Changed<MarkdownHighlighter>,
)>;

/// Marked stale, or re-themed.
type NeedsRebuild = Or<(With<MarkdownStale>, ThemeChanged)>;

fn parse_source(
    inserted: On<Insert<MarkdownSource>>,
    sources: Query<&MarkdownSource>,
    mut commands: Commands,
) {
    let entity = inserted.event().entity;
    if let Ok(source) = sources.get(entity) {
        commands
            .entity(entity)
            .insert(MarkdownDocument::parse(&source.0));
    }
}

/// A new view or document: rebuild the view this frame.
fn mark_stale<C: Component>(
    inserted: On<Insert<C>>,
    views: Query<(), With<Markdown>>,
    mut commands: Commands,
) {
    let entity = inserted.event().entity;
    if views.contains(entity) {
        commands.entity(entity).try_insert(MarkdownStale);
    }
}

/// An optional theme component removed: rebuild with the derived colours.
fn mark_stale_on_remove<C: Component>(
    removed: On<Remove<C>>,
    views: Query<(), With<Markdown>>,
    mut commands: Commands,
) {
    let entity = removed.event().entity;
    if views.contains(entity) {
        commands.entity(entity).try_insert(MarkdownStale);
    }
}

/// Rebuilds each stale or re-themed view once, however many times it was
/// marked this frame.
fn rebuild_views(views: Query<Entity, (With<Markdown>, NeedsRebuild)>, mut commands: Commands) {
    for entity in &views {
        commands
            .entity(entity)
            .queue_silenced(rebuild_view)
            .try_remove::<MarkdownStale>();
    }
}

/// Replaces a view's children with a fresh build of its document, read when
/// the command applies (so of several queued rebuilds the last one draws
/// what is current). Queued per entity: a view despawned before it applies
/// is skipped, and no orphan children are spawned.
fn rebuild_view(mut view: bevy::ecs::world::EntityWorldMut) {
    let (
        Some(document),
        Some(text),
        Some(text_color),
        Some(fonts),
        Some(colors),
        Some(highlighter),
    ) = (
        view.get::<MarkdownDocument>().cloned(),
        view.get::<TextFont>().cloned(),
        view.get::<TextColor>().map(|c| c.0),
        view.get::<MarkdownFonts>().cloned(),
        view.get::<MarkdownColors>().cloned(),
        view.get::<MarkdownHighlighter>().cloned(),
    )
    else {
        return;
    };
    let code = view
        .get::<CodeColors>()
        .cloned()
        .unwrap_or_else(|| CodeColors::for_text(text_color));
    let line_height = view
        .get::<LineHeight>()
        .copied()
        .unwrap_or(theme::DEFAULT_LINE_HEIGHT);
    view.despawn_related::<Children>();
    let parent = view.id();
    let theme = MarkdownTheme {
        text: &text,
        line_height,
        fonts: &fonts,
        colors: colors.resolve(text_color),
        code: &code,
    };
    view.world_scope(|world| {
        world.commands().entity(parent).with_children(|p| {
            spawn::spawn_markdown(p, &document.0, &theme, &highlighter);
        });
        world.flush();
    });
}

pub mod prelude {
    pub use crate::{
        BevyMarkdownPlugin, CodeColors, CodeHighlighter, CodeSpan, LinkClicked, LinkTarget,
        Markdown, MarkdownColors, MarkdownDocument, MarkdownFonts, MarkdownHighlighter,
        MarkdownSource, MarkdownSystems, NoHighlight,
    };
}
