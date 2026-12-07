use bevy_app::{App, Plugin, Update};
use bevy_ecs::prelude::*;

use crate::pipeline::{
    abandon_parse_on_remove, bump_input_version, parse_dirty, ParseInput, Parsing, SyntaxTree,
    SyntaxTreeUpdated,
};
use crate::TreeSitterGrammar;

/// Where parses start and land, in [`Update`]. Order a system that edits a
/// source `.before(SyntaxParseSystems)` so the parse sees the edit that
/// frame.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SyntaxParseSystems;

/// Parses every entity with a [`TreeSitterGrammar`](crate::TreeSitterGrammar),
/// a [`ParseInput`](crate::ParseInput) (which brings a
/// [`SyntaxTree`](crate::SyntaxTree)) off the main thread, and sets the
/// grammar of entities with a [`GrammarName`](crate::GrammarName). Adds no other
/// plugin; it needs Bevy's `TaskPoolPlugin`.
#[derive(Default)]
pub struct TreeSitterPlugin;

impl Plugin for TreeSitterPlugin {
    fn build(&self, app: &mut App) {
        app.register_type::<Parsing>()
            .register_type::<crate::GrammarName>()
            .add_observer(crate::language::apply_grammar_name)
            .add_observer(crate::language::remove_named_grammar)
            .register_type::<SyntaxTreeUpdated>()
            .add_observer(bump_input_version)
            .add_observer(abandon_parse_on_remove::<TreeSitterGrammar>)
            .add_observer(abandon_parse_on_remove::<ParseInput>)
            .add_observer(abandon_parse_on_remove::<SyntaxTree>)
            .add_systems(Update, parse_dirty.in_set(SyntaxParseSystems));
    }
}
