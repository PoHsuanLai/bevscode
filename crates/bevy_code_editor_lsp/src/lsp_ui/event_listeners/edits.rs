use bevy::prelude::*;
use bevy_instanced_text_editor::{OnEdit, RopeBuffer};
use bevy_lsp::{rope_byte_to_lsp_position, ByteOffset, LspServerCapabilities};
use lsp_types::{Range, TextDocumentContentChangeEvent};

use crate::settings::LspConfig;
use bevy_code_editor::text_view::InstancedText;
use bevy_code_editor::types::CodeEditor;

use super::super::state::LspDidChangeBatcher;

/// Queue the edited document's changes into its [`LspDidChangeBatcher`] and
/// arm the debounce timer.
///
/// LSP applies a change list in order, each against the text the previous
/// one left, which is exactly how [`OnEdit::edits`] replays: positions are
/// taken from the text before each edit, rebuilt from the edits themselves.
///
/// An edit that replaces the whole text (opening a file into the editor)
/// goes out as the whole document instead. That's the same change, but it
/// doesn't depend on what the server had: a host that queues the file's
/// text and attaches the document with that text in one frame (as opening
/// a file does) sends `didOpen` with the text, then this edit. As an
/// insertion it would put the text in twice.
pub fn listen_text_edit_events(
    trigger: On<OnEdit>,
    mut query: Query<
        (
            &InstancedText<RopeBuffer>,
            &LspServerCapabilities,
            &mut LspDidChangeBatcher,
            &LspConfig,
        ),
        With<CodeEditor>,
    >,
) {
    let event = trigger.event();
    let Ok((buffer, caps, mut batcher, settings)) = query.get_mut(event.entity) else {
        return;
    };
    let delay_ms = settings.did_change_delay_ms;
    if settings.full_document_sync {
        batcher.promote_full_document(delay_ms);
        return;
    }
    let enc = caps.position_encoding();
    let mut text = event.text_before(buffer.rope());
    for edit in &event.edits {
        if edit.start_char == 0 && edit.old_end_char == text.len_chars() {
            batcher.promote_full_document(delay_ms);
            return;
        }
        let start = rope_byte_to_lsp_position(&text, ByteOffset(edit.start_byte), enc);
        let end = rope_byte_to_lsp_position(&text, ByteOffset(edit.old_end_byte), enc);
        batcher.queue_incremental(
            delay_ms,
            TextDocumentContentChangeEvent {
                range: Some(Range { start, end }),
                range_length: None,
                text: edit.inserted.clone(),
            },
        );
        text.remove(edit.start_char..edit.old_end_char);
        text.insert(edit.start_char, &edit.inserted);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lsp_ui::state::DidChangeBatch;

    /// The batch after `edit` on a document of `before`, as the editor
    /// reports it.
    fn batch_after(before: &str, edit: impl FnOnce(&mut RopeBuffer)) -> DidChangeBatch {
        let mut buffer = RopeBuffer::new(before);
        let revision = buffer.revision();
        edit(&mut buffer);
        let edits = buffer.edits_since(revision).unwrap().to_vec();
        let mut app = App::new();
        app.add_observer(listen_text_edit_events);
        let editor = app
            .world_mut()
            .spawn((
                CodeEditor,
                InstancedText::<RopeBuffer>::new(buffer),
                LspServerCapabilities::default(),
                LspDidChangeBatcher::default(),
                LspConfig::default(),
            ))
            .id();
        app.world_mut().trigger(OnEdit {
            entity: editor,
            edits,
        });
        std::mem::take(
            &mut app
                .world_mut()
                .get_mut::<LspDidChangeBatcher>(editor)
                .unwrap()
                .batch,
        )
    }

    /// Setting the text of an attached document sends it whole, so a
    /// `didOpen` that already had it doesn't get it twice.
    #[test]
    fn replacing_the_whole_text_sends_the_document() {
        for before in ["", "old text\n"] {
            let batch = batch_after(before, |b| {
                let all = b.len_chars();
                b.replace(0..all, "fn main() {}\n");
            });
            assert!(
                matches!(batch, DidChangeBatch::FullDocument { .. }),
                "{before:?}: {batch:?}"
            );
        }
    }

    #[test]
    fn typing_sends_the_change() {
        match batch_after("ab", |b| b.insert(2, "x")) {
            DidChangeBatch::Incremental { pending, .. } => {
                assert_eq!(pending.len(), 1);
                assert_eq!(pending[0].text, "x");
            }
            other => panic!("{other:?}"),
        }
    }
}
