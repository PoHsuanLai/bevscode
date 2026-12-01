//! Document sync: flush debounced `didChange` batches across all attached editors.

use bevy::ecs::query::QueryData;
use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;

use crate::text_view::InstancedText;
use crate::types::CodeEditor;

use super::super::state::{DidChangeBatch, LspDidChangeBatcher};
use bevy_lsp::LspDocument;

#[derive(QueryData)]
#[query_data(mutable)]
pub struct LspDocumentSyncRow {
    buffer: &'static InstancedText<RopeBuffer>,
    lsp_document: Option<&'static mut LspDocument>,
    batcher: &'static mut LspDidChangeBatcher,
}

/// Flush expired [`LspDidChangeBatcher`] batches for all editors so unfocused
/// editors do not strand pending edits.
pub fn sync_lsp_document(time: Res<Time>, mut query: Query<LspDocumentSyncRow, With<CodeEditor>>) {
    let dt = time.delta();
    for LspDocumentSyncRowItem {
        buffer,
        lsp_document,
        mut batcher,
    } in &mut query
    {
        if batcher.is_clean() {
            continue;
        }
        let Some(mut lsp_document) = lsp_document else {
            batcher.clear();
            continue;
        };

        let expired = match &mut batcher.batch {
            DidChangeBatch::Clean => false,
            DidChangeBatch::Incremental { timer, .. }
            | DidChangeBatch::FullDocument { timer } => {
                timer.tick(dt);
                timer.is_finished()
            }
        };
        if !expired {
            continue;
        }

        match std::mem::take(&mut batcher.batch) {
            DidChangeBatch::Clean => {}
            DidChangeBatch::Incremental { pending, .. } => {
                for change in pending {
                    lsp_document.push_change(change);
                }
            }
            DidChangeBatch::FullDocument { .. } => {
                lsp_document.push_full_sync(buffer.chunks().collect());
            }
        }
    }
}
