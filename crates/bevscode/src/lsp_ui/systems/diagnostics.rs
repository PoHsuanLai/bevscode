//! Diagnostics adapter: a server's published diagnostics fill the editor's
//! provider-agnostic [`Diagnostics`], converted to char ranges and the
//! editor's own [`Severity`]; the server's originals are kept in
//! [`LspDiagnostics`] for code-action requests.

use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;
use bevy_lsp::{LspDiagnosticsUpdated, LspDocument, LspServerCapabilities};
use lsp_types::{DiagnosticSeverity, NumberOrString};

use crate::diagnostics::{Diagnostic, Diagnostics, Severity};
use crate::text_view::InstancedText;
use crate::types::CodeEditor;

/// The diagnostics the server last published for an editor's document, as
/// it sent them (ranges in the negotiated encoding). Code-action requests
/// send back the ones at the selection. Cleared with [`Diagnostics`] on an
/// edit.
#[derive(Component, Clone, Debug, Default, Deref)]
pub struct LspDiagnostics(pub Vec<lsp_types::Diagnostic>);

type DiagnosticTargets<'w, 's> = Query<
    'w,
    's,
    (
        &'static InstancedText<RopeBuffer>,
        Option<&'static LspServerCapabilities>,
        Option<&'static LspDocument>,
        &'static mut Diagnostics,
        Option<&'static mut LspDiagnostics>,
    ),
    With<CodeEditor>,
>;

/// Fill an editor's [`Diagnostics`] from each batch its server publishes
/// for its document (dropping batches for an older version).
pub fn handle_lsp_diagnostics(
    mut events: MessageReader<LspDiagnosticsUpdated>,
    mut editors: DiagnosticTargets,
) {
    for ev in events.read() {
        let Ok((buffer, caps, document, mut diagnostics, lsp)) = editors.get_mut(ev.entity) else {
            debug!(
                "[LSP] diagnostics for {} dropped: not a CodeEditor ({} diagnostics)",
                ev.entity,
                ev.diagnostics.len(),
            );
            continue;
        };
        if let Some(doc) = document {
            if doc.uri != ev.uri {
                debug!(
                    "[LSP] diagnostics for {} skipped: for {}, not {}",
                    ev.entity, ev.uri, doc.uri,
                );
                continue;
            }
            if ev.version.is_some_and(|v| v < doc.version()) {
                debug!("[LSP] stale diagnostics for {} dropped", ev.entity);
                continue;
            }
        }
        let rope = buffer.rope();
        diagnostics.0 = ev
            .diagnostics
            .iter()
            .map(|d| to_diagnostic(rope, caps, d))
            .collect();
        if let Some(mut lsp) = lsp {
            lsp.0 = ev.diagnostics.clone();
        }
    }
}

/// The editor's form of a server diagnostic.
pub fn to_diagnostic(
    rope: &ropey::Rope,
    caps: Option<&LspServerCapabilities>,
    d: &lsp_types::Diagnostic,
) -> Diagnostic {
    let start = position_to_char(rope, caps, d.range.start);
    let end = position_to_char(rope, caps, d.range.end).max(start);
    Diagnostic {
        range: start..end,
        severity: match d.severity {
            Some(DiagnosticSeverity::ERROR) => Severity::Error,
            Some(DiagnosticSeverity::WARNING) => Severity::Warning,
            Some(DiagnosticSeverity::INFORMATION) => Severity::Information,
            _ => Severity::Hint,
        },
        message: d.message.clone(),
        source: d.source.clone(),
        code: d.code.as_ref().map(|code| match code {
            NumberOrString::Number(n) => n.to_string(),
            NumberOrString::String(s) => s.clone(),
        }),
    }
}

/// A position in the server's negotiated encoding as a char offset (as
/// UTF-32, a char index in its line, before the server's capabilities are
/// known), clamped to the text.
fn position_to_char(
    rope: &ropey::Rope,
    caps: Option<&LspServerCapabilities>,
    position: lsp_types::Position,
) -> usize {
    let line = position.line as usize;
    if line >= rope.len_lines() {
        return rope.len_chars();
    }
    match caps {
        Some(caps) => {
            let byte =
                bevy_lsp::lsp_position_to_rope_byte(rope, position, caps.position_encoding()).get();
            rope.byte_to_char(byte.min(rope.len_bytes()))
        }
        None => {
            let line_chars = rope.line(line).len_chars();
            rope.line_to_char(line) + (position.character as usize).min(line_chars)
        }
    }
}

type EditedDocumentsQuery<'w, 's> = Query<
    'w,
    's,
    (
        Ref<'static, InstancedText<RopeBuffer>>,
        &'static mut Diagnostics,
        &'static mut LspDiagnostics,
    ),
    (With<CodeEditor>, With<LspDocument>),
>;

/// An edit makes a server's diagnostics stale: clear them until it
/// publishes again.
pub fn clear_stale_diagnostics_on_edit(mut editors: EditedDocumentsQuery) {
    for (buffer, mut diagnostics, mut lsp) in &mut editors {
        if !buffer.is_changed() {
            continue;
        }
        if !diagnostics.is_empty() {
            diagnostics.clear();
        }
        if !lsp.0.is_empty() {
            lsp.0.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_lsp::messages::LspDiagnosticsUpdated;
    use lsp_types::{Position, Range, Url};

    fn lsp_diag(
        range: Range,
        severity: DiagnosticSeverity,
        code: NumberOrString,
    ) -> lsp_types::Diagnostic {
        lsp_types::Diagnostic {
            range,
            severity: Some(severity),
            code: Some(code),
            source: Some("rustc".into()),
            message: "mismatched types".into(),
            ..Default::default()
        }
    }

    #[test]
    fn a_published_batch_fills_the_editors_diagnostics() {
        let mut app = App::new();
        app.add_message::<LspDiagnosticsUpdated>()
            .add_systems(Update, handle_lsp_diagnostics);
        let editor = app
            .world_mut()
            .spawn((
                CodeEditor,
                InstancedText::<RopeBuffer>::new(RopeBuffer::new("éa\nlet x = 1;\n")),
                LspDiagnostics::default(),
            ))
            .id();
        let range = Range::new(Position::new(1, 4), Position::new(1, 5));
        app.world_mut().write_message(LspDiagnosticsUpdated {
            entity: editor,
            uri: Url::parse("file:///a.rs").unwrap(),
            version: None,
            diagnostics: vec![lsp_diag(
                range,
                DiagnosticSeverity::ERROR,
                NumberOrString::String("E0308".into()),
            )],
        });
        app.update();
        let diagnostics = app.world().get::<Diagnostics>(editor).unwrap();
        assert_eq!(
            diagnostics.0,
            [Diagnostic {
                // Line 1 starts at char 3 (`é`, `a`, newline).
                range: 7..8,
                severity: Severity::Error,
                message: "mismatched types".into(),
                source: Some("rustc".into()),
                code: Some("E0308".into()),
            }]
        );
        let lsp = app.world().get::<LspDiagnostics>(editor).unwrap();
        assert_eq!(lsp.0[0].range, range, "the original kept for code actions");
    }

    #[test]
    fn positions_past_the_text_are_clamped() {
        let rope = ropey::Rope::from_str("ab\n");
        let d = lsp_diag(
            Range::new(Position::new(0, 1), Position::new(9, 0)),
            DiagnosticSeverity::HINT,
            NumberOrString::Number(7),
        );
        let d = to_diagnostic(&rope, None, &d);
        assert_eq!(d.range, 1..3);
        assert_eq!(d.code.as_deref(), Some("7"));
    }
}
