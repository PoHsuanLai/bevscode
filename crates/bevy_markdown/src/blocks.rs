//! Marker components on the nodes a [`Markdown`](crate::Markdown) view
//! spawns, one per block, so hosts can query, style or replace them:
//! `Query<&Heading>` finds every heading, an `On<Add<ImageBlock>>` observer
//! loads images.
//!
//! Not in the prelude: names like `Heading` and `List` are common.

use bevy::prelude::*;

/// A heading's `Text` node.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Component, Debug, PartialEq, Clone)]
pub struct Heading {
    /// 1 to 6.
    pub level: u8,
}

/// A paragraph's `Text` node.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Component, Default, Debug, PartialEq, Clone)]
pub struct Paragraph;

/// A fenced or indented code block's outer node (its `Text` is the child).
#[derive(Component, Clone, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Component, Default, Debug, PartialEq, Clone)]
pub struct CodeBlock {
    /// The fence's info string.
    pub lang: Option<String>,
}

/// A blockquote's node.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Component, Default, Debug, PartialEq, Clone)]
pub struct Quote;

/// A list's node; its children are [`ListItem`] rows.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Component, Default, Debug, PartialEq, Clone)]
pub struct List {
    /// The first number of an ordered list, `None` for bullets.
    pub start: Option<u64>,
}

/// A list item's row: the bullet, number or checkbox, then the content.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Component, Default, Debug, PartialEq, Clone)]
pub struct ListItem {
    /// `Some` for a task-list item: whether it is ticked.
    pub checked: Option<bool>,
}

/// A task-list item's checkbox node. Ticked ones also have Bevy's
/// [`Checked`](bevy::ui::Checked). Display only: clicking changes nothing.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Component, Default, Debug, PartialEq, Clone)]
pub struct TaskCheckbox;

/// A horizontal rule's node.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Component, Default, Debug, PartialEq, Clone)]
pub struct Rule;

/// A table's node: a CSS grid whose children are its [`TableCell`]s, row
/// by row.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Component, Default, Debug, PartialEq, Clone)]
pub struct Table {
    pub columns: usize,
}

/// A table cell's node (its `Text` is the child).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Component, Default, Debug, PartialEq, Clone)]
pub struct TableCell {
    /// 0 is the header row.
    pub row: usize,
    pub column: usize,
    pub header: bool,
}

/// An image on its own line (a paragraph of only images): a `Text` node
/// showing the alt text; the crate loads nothing. To show the image,
/// observe `On<Add<ImageBlock>>`, remove its `Text` and insert an
/// `ImageNode`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Component, Default, Debug, PartialEq, Clone)]
pub struct ImageBlock {
    pub src: String,
    pub title: String,
    pub alt: String,
}

/// Registers the markers' types.
pub(crate) fn register(app: &mut App) {
    app.register_type::<Heading>()
        .register_type::<Paragraph>()
        .register_type::<CodeBlock>()
        .register_type::<Quote>()
        .register_type::<List>()
        .register_type::<ListItem>()
        .register_type::<TaskCheckbox>()
        .register_type::<Rule>()
        .register_type::<Table>()
        .register_type::<TableCell>()
        .register_type::<ImageBlock>();
}
