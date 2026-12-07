use bevy_app::{App, Plugin, Update};
use bevy_ecs::prelude::*;

use crate::pipeline::{
    abandon_parse_on_remove, parse_dirty, ParseSourceComp, Parsing, SyntaxTree, SyntaxTreeUpdated,
};
use crate::TreeSitterGrammar;

/// Where parses start and land, in [`Update`]. Order a system that edits a
/// source `.before(SyntaxParseSystems)` so the parse sees the edit that
/// frame.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SyntaxParseSystems;

/// Parses every entity with a [`TreeSitterGrammar`](crate::TreeSitterGrammar),
/// a [`ParseSourceComp`](crate::ParseSourceComp) and a
/// [`SyntaxTree`](crate::SyntaxTree) off the main thread. Adds no other
/// plugin; it needs Bevy's `TaskPoolPlugin`.
#[derive(Default)]
pub struct TreeSitterPlugin;

impl Plugin for TreeSitterPlugin {
    fn build(&self, app: &mut App) {
        app.register_type::<Parsing>()
            .register_type::<SyntaxTreeUpdated>()
            .add_observer(abandon_parse_on_remove::<TreeSitterGrammar>)
            .add_observer(abandon_parse_on_remove::<ParseSourceComp>)
            .add_observer(abandon_parse_on_remove::<SyntaxTree>)
            .add_systems(Update, parse_dirty.in_set(SyntaxParseSystems));
    }
}
