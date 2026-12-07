use crate::tree_sitter::TreeSitterProvider;
use crate::ts;
use bevy_ecs::prelude::*;
use bevy_reflect::prelude::*;

/// Not Reflect: `ts::Language` owns FFI-side state.
#[derive(Component, Clone)]
pub struct TreeSitterGrammar {
    pub grammar: ts::Language,
    pub highlights_query: String,
}

impl TreeSitterGrammar {
    pub fn new(grammar: ts::Language, highlights_query: impl Into<String>) -> Self {
        Self {
            grammar,
            highlights_query: highlights_query.into(),
        }
    }

    /// Returns `None` if the highlight query fails to compile.
    pub fn create_provider(&self) -> Option<TreeSitterProvider> {
        let mut provider = TreeSitterProvider::new();
        provider
            .set_query(&self.highlights_query, self.grammar.clone())
            .ok()?;
        Some(provider)
    }
}

/// A bundled grammar by name, as in [`grammars::NAMES`](crate::grammars::NAMES):
/// each insert sets the entity's [`TreeSitterGrammar`] to it, and removing
/// it removes the grammar it set. An unknown name (or one this build doesn't
/// bundle) takes away the grammar it set, with a warning. A grammar the
/// host inserted itself is replaced by a name's, but never removed by one. The form
/// for scenes, where a [`TreeSitterGrammar`] can't be written:
/// `bsn! { CodeEditor GrammarName("rust") }`.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Component, Default, Debug, PartialEq, Clone)]
#[component(immutable)]
pub struct GrammarName(pub String);

impl<S: Into<String>> From<S> for GrammarName {
    fn from(name: S) -> Self {
        Self(name.into())
    }
}

/// On a grammar a [`GrammarName`] set, so the name only ever removes its
/// own.
#[derive(Component)]
pub(crate) struct NamedGrammar;

pub(crate) fn apply_grammar_name(
    insert: On<Insert<GrammarName>>,
    names: Query<&GrammarName>,
    named: Query<(), With<NamedGrammar>>,
    mut commands: Commands,
) {
    let entity = insert.event_target();
    let Ok(name) = names.get(entity) else {
        return;
    };
    match crate::grammars::by_name(&name.0) {
        Some(grammar) => {
            commands.entity(entity).insert((grammar, NamedGrammar));
        }
        None => {
            bevy_log::warn!(
                "no bundled grammar named {:?} (this build has {:?})",
                name.0,
                crate::grammars::NAMES
            );
            remove_own_grammar(&mut commands, entity, &named);
        }
    }
}

fn remove_own_grammar(
    commands: &mut Commands,
    entity: Entity,
    named: &Query<(), With<NamedGrammar>>,
) {
    if named.contains(entity) {
        commands
            .entity(entity)
            .try_remove::<(TreeSitterGrammar, NamedGrammar)>();
    }
}

pub(crate) fn remove_named_grammar(
    remove: On<Remove<GrammarName>>,
    named: Query<(), With<NamedGrammar>>,
    mut commands: Commands,
) {
    remove_own_grammar(&mut commands, remove.event_target(), &named);
}
