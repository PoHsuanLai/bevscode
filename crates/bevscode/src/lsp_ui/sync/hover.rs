use crate::text_view::CellPx;
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy_instanced_text::MonoCellWidth;
use bevy_instanced_text_editor::RopeBuffer;
use bevy_lsp::{CharOffset, LspDocument, LspServerCapabilities};
use lsp_types::DiagnosticSeverity;

use crate::text_view::InstancedText;
use crate::types::CodeEditor;

use super::super::components::HoverPopupData;
use super::super::state::LspHoverPopup;
use super::super::systems::DiagnosticMarker;
use super::{
    buffer_position, despawn_popups_except, despawn_popups_for_editor, has_popup_for_editor,
    upsert_popup,
};

/// Hard cap on the hover popup's outer height.
const MAX_HOVER_HEIGHT: f32 = 320.0;

type HoverSyncQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        Ref<'static, LspHoverPopup>,
        Ref<'static, InstancedText<RopeBuffer>>,
        Ref<'static, TextFont>,
        Ref<'static, MonoCellWidth>,
        Ref<'static, LspServerCapabilities>,
        Option<&'static LspDocument>,
    ),
    With<CodeEditor>,
>;

/// Sync hover state + covering diagnostics to semantic popup data.
pub fn sync_hover_popup(
    mut commands: Commands,
    query: HoverSyncQuery,
    existing: Query<(Entity, &HoverPopupData)>,
    diagnostics: Query<Ref<DiagnosticMarker>>,
    mut removed_diagnostics: RemovedComponents<DiagnosticMarker>,
    input_focus: Res<InputFocus>,
) {
    let focused = input_focus.get();
    despawn_popups_except(&mut commands, &existing, focused);

    let Some(focused) = focused else {
        return;
    };
    let Ok((editor, hover_state, buffer, font, mono, caps, doc)) = query.get(focused) else {
        return;
    };

    let Some(display) = &hover_state.display else {
        let _ = removed_diagnostics.read().count();
        despawn_popups_for_editor(&mut commands, &existing, editor);
        return;
    };

    let diags_changed =
        removed_diagnostics.read().next().is_some() || diagnostics.iter().any(|d| d.is_changed());
    let already_exists = has_popup_for_editor(&existing, editor);

    if already_exists
        && !hover_state.is_changed()
        && !buffer.is_changed()
        && !font.is_changed()
        && !mono.is_changed()
        && !caps.is_changed()
        && !diags_changed
    {
        return;
    }

    let clamped_offset = CharOffset(hover_state.trigger_char_index.get().min(buffer.len_chars()));
    let (line, character) = buffer_position(&buffer, clamped_offset);
    let trigger_lsp_pos = bevy_lsp::rope_char_to_lsp_position(
        buffer.rope(),
        clamped_offset,
        caps.position_encoding(),
    );

    let diagnostic_md = collect_diagnostics_md(&diagnostics, editor, doc, trigger_lsp_pos);

    let content = match (diagnostic_md.is_empty(), display.content.is_empty()) {
        (true, true) => {
            despawn_popups_for_editor(&mut commands, &existing, editor);
            return;
        }
        (true, false) => display.content.clone(),
        (false, true) => diagnostic_md,
        (false, false) => format!("{diagnostic_md}\n\n---\n\n{}", display.content),
    };

    let font_size = crate::text_view::font_size_px(font.font_size) * 0.9;
    let padding = 10.0;

    let max_line_chars = content
        .lines()
        .map(|l| l.chars().count())
        .max()
        .unwrap_or(0);
    let hover_char_width = mono.px() * 0.9;

    let calculated_width = (max_line_chars as f32 * hover_char_width) + padding * 2.0;
    let box_width = calculated_width.clamp(100.0, 600.0);

    let line_count = content.lines().count().max(1);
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

fn collect_diagnostics_md(
    diagnostics: &Query<Ref<DiagnosticMarker>>,
    editor: Entity,
    doc: Option<&LspDocument>,
    position: lsp_types::Position,
) -> String {
    let mut hits: Vec<DiagnosticMarker> = diagnostics
        .iter()
        .filter(|d| d.editor == editor && doc.is_none_or(|doc| doc.uri == d.uri))
        .filter(|d| range_contains(d.range, position))
        .map(|d| (*d).clone())
        .collect();
    if hits.is_empty() {
        return String::new();
    }
    hits.sort_by_key(|d| d.severity);

    hits.iter()
        .map(|d| {
            let label = severity_label(d.severity);
            format!("**{label}:** {}", d.message.trim_end())
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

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
