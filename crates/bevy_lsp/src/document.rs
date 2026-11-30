//! LSP document identifier — protocol-level state per open document.

use bevy_ecs::prelude::*;
use lsp_types::{TextDocumentContentChangeEvent, Url};

/// Relationship pointing a document/editor entity at the entity carrying its
/// [`crate::LspClient`].
///
/// Bevy automatically maintains the inverse [`LspAttachedDocuments`]
/// component on the service entity. When absent, [`crate::LspPlugin`] falls
/// back to assuming the [`crate::LspClient`] lives on the same entity.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
#[relationship(relationship_target = LspAttachedDocuments)]
pub struct LspServiceRef(pub Entity);

/// Automatically maintained list of document/editor entities pointing to a
/// [`crate::LspClient`] service entity via [`LspServiceRef`].
#[derive(Component, Debug, Default)]
#[relationship_target(relationship = LspServiceRef)]
pub struct LspAttachedDocuments(Vec<Entity>);

impl LspAttachedDocuments {
    pub fn iter(&self) -> impl Iterator<Item = Entity> + '_ {
        self.0.iter().copied()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }
}

/// One open LSP document. [`crate::LspPlugin`] auto-sends
/// `textDocument/didChange` on mutation via Bevy change detection.
#[derive(Component, Debug, Clone)]
pub struct LspDocument {
    pub uri: Url,
    pub language_id: String,
    version: i32,
    pub(crate) pending_changes: Vec<TextDocumentContentChangeEvent>,
}

impl LspDocument {
    pub fn new(uri: Url, language_id: impl Into<String>) -> Self {
        Self {
            uri,
            version: 1,
            language_id: language_id.into(),
            pending_changes: Vec::new(),
        }
    }

    pub fn push_change(&mut self, change: TextDocumentContentChangeEvent) {
        self.pending_changes.push(change);
    }

    pub fn push_full_sync(&mut self, text: String) {
        self.pending_changes.clear();
        self.pending_changes.push(TextDocumentContentChangeEvent {
            range: None,
            range_length: None,
            text,
        });
    }

    pub fn version(&self) -> i32 {
        self.version
    }

    pub(crate) fn take_changes(&mut self) -> Option<(i32, Vec<TextDocumentContentChangeEvent>)> {
        if self.pending_changes.is_empty() {
            return None;
        }
        self.version += 1;
        Some((self.version, std::mem::take(&mut self.pending_changes)))
    }
}
