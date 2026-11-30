use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy_instanced_text::MonoCellWidth;
use bevy_instanced_text_editor::RopeBuffer;
use bevy_lsp::{LspDocument, ServerCapabilities};
use lsp_types::DiagnosticSeverity;

use crate::text_view::InstancedText;
use crate::types::CodeEditor;

use super::super::components::HoverPopupData;
use super::super::state::LspHoverPopup;
use super::super::systems::DiagnosticMarker;
use super::{buffer_position, despawn_all, upsert_popup};

/// Hard cap on the hover popup's outer height. Markdown content longer
/// than this is reachable via vertical scroll inside the popup chrome
/// — see [`crate::lsp_ui_tempera::hover::update_hover_popup`].
const MAX_HOVER_HEIGHT: f32 = 320.0;

type HoverSyncQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static LspHoverPopup,
        &'static InstancedText<RopeBuffer>,
        &'static TextFont,
        &'static MonoCellWidth,
        &'static ServerCapabilities,
        Option<&'static LspDocument>,
    ),
    With<CodeEditor>,
>;

/// Sync hover state to marker entity.
///
/// Renders the popup from two sources, merged: any [`DiagnosticMarker`]
/// whose range covers the trigger position is prepended (severity-tagged)
/// to the LSP `textDocument/hover` content. This makes hovering a squiggle
/// surface the error/warning message even when the server has no hover
/// content for that token (matches VSCode behavior).
pub fn sync_hover_popup(
    mut commands: Commands,
    query: HoverSyncQuery,
    existing: Query<Entity, With<HoverPopupData>>,
    diagnostics: Query<&DiagnosticMarker>,
    input_focus: Res<InputFocus>,
) {
    let Some(focused) = input_focus.get() else {
        return;
    };
    let Ok((editor, hover_state, buffer, font, mono, caps, doc)) = query.get(focused) else {
        return;
    };

    if !hover_state.visible {
        despawn_all(&mut commands, existing.iter());
        return;
    }

    let (line, character) = buffer_position(buffer, hover_state.trigger_char_index);
    let trigger_lsp_pos = bevy_lsp::rope_char_to_lsp_position(
        buffer.rope(),
        hover_state.trigger_char_index.min(buffer.len_chars()),
        caps.position_encoding(),
    );

    let diagnostic_md = collect_diagnostics_md(&diagnostics, doc, trigger_lsp_pos);

    let content = match (diagnostic_md.is_empty(), hover_state.content.is_empty()) {
        (true, true) => {
            despawn_all(&mut commands, existing.iter());
            return;
        }
        (true, false) => hover_state.content.clone(),
        (false, true) => diagnostic_md,
        (false, false) => format!("{diagnostic_md}\n\n---\n\n{}", hover_state.content),
    };

    let font_size = bevy_instanced_text::font_size_px(font.font_size) * 0.9;
    let padding = 10.0;

    let max_line_chars = content
        .lines()
        .map(|l| l.chars().count())
        .max()
        .unwrap_or(0);
    let hover_char_width = mono.px * 0.9;

    let calculated_width = (max_line_chars as f32 * hover_char_width) + padding * 2.0;
    let box_width = calculated_width.clamp(100.0, 600.0);

    let line_count = content.lines().count().max(1);
    // Plain-text-equivalent height — markdown adds block gaps, code-
    // block padding, etc., so this underestimates. The renderer caps
    // and scrolls instead of trying to measure markdown ahead of time.
    let raw_height = (line_count as f32 * font_size * 1.2) + padding * 2.0;
    let box_height = raw_height.min(MAX_HOVER_HEIGHT);

    let popup_data = HoverPopupData {
        editor,
        line,
        character,
        content,
        width: box_width,
        height: box_height,
    };

    upsert_popup(&mut commands, &existing, popup_data, "HoverPopup");
}

/// Build the markdown block for any diagnostics whose range contains
/// `position`. Empty when no diagnostic covers the position.
///
/// Scope is restricted to diagnostics whose URI matches the current
/// document so multi-editor setups don't bleed messages across files.
fn collect_diagnostics_md(
    diagnostics: &Query<&DiagnosticMarker>,
    doc: Option<&LspDocument>,
    position: lsp_types::Position,
) -> String {
    let mut hits: Vec<&DiagnosticMarker> = diagnostics
        .iter()
        .filter(|d| doc.is_none_or(|doc| doc.uri == d.uri))
        .filter(|d| range_contains(d.range, position))
        .collect();
    if hits.is_empty() {
        return String::new();
    }
    // Most-severe first (Error < Warning < Information < Hint by LSP's
    // numeric ordering — `DiagnosticSeverity` implements `Ord` on the
    // wrapped i32).
    hits.sort_by_key(|d| d.severity);

    hits.iter()
        .map(|d| {
            let label = severity_label(d.severity);
            // Trim trailing newlines from the server-supplied message
            // so the joined block has consistent spacing.
            format!("**{label}:** {}", d.message.trim_end())
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Does `range` cover position `p` for the purposes of diagnostic
/// hover-hit-testing?
///
/// Mirrors the widening in
/// [`crate::plugin::diagnostic_underlines::update_diagnostic_underlines`]
/// for zero-width ranges (start == end, e.g. rust-analyzer's
/// `expected SEMICOLON` at col 15..15): without widening, the user
/// would have to land the pointer *exactly* on the empty cell. Treat
/// zero-width ranges as covering the entire line the diagnostic is on
/// so hovering anywhere on the line surfaces the message.
///
/// LSP ranges are half-open (end-exclusive). The standard branch
/// rejects `p == end`.
fn range_contains(range: lsp_types::Range, p: lsp_types::Position) -> bool {
    if range.start == range.end {
        return p.line == range.start.line;
    }
    let after_start = (p.line, p.character) >= (range.start.line, range.start.character);
    let before_end = (p.line, p.character) < (range.end.line, range.end.character);
    after_start && before_end
}

fn severity_label(severity: DiagnosticSeverity) -> &'static str {
    match severity {
        DiagnosticSeverity::ERROR => "Error",
        DiagnosticSeverity::WARNING => "Warning",
        DiagnosticSeverity::INFORMATION => "Info",
        DiagnosticSeverity::HINT => "Hint",
        _ => "Diagnostic",
    }
}
