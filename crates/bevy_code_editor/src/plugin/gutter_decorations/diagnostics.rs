//! Diagnostics in the gutter, when [`RenderSettings`] asks for them: each
//! editor's [`Diagnostics`] become, per line, one [`GlyphMarkers`] icon
//! (`diagnostic_glyphs`) and one [`GutterDecorations`] bar
//! (`diagnostic_bars`) for its worst severity, tinted by
//! [`DiagnosticColors`].

use std::collections::BTreeMap;

use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;

use crate::diagnostics::{DiagnosticColors, Diagnostics, Severity};
use crate::plugin::diagnostic_underlines::diagnostics_shown;
use crate::settings::{Misc, RenderSettings};
use crate::text_view::InstancedText;
use crate::types::CodeEditor;

use super::bars::{DecorationKind, GutterDecorations, LineDecoration};
use super::markers::{GlyphKind, GlyphMarker, GlyphMarkers};

type DiagnosticGlyphEditors<'w, 's> = Query<
    'w,
    's,
    (
        Ref<'static, InstancedText<RopeBuffer>>,
        Ref<'static, Diagnostics>,
        Ref<'static, DiagnosticColors>,
        Ref<'static, RenderSettings>,
        Ref<'static, Misc>,
        &'static mut GlyphMarkers,
        &'static mut GutterDecorations,
    ),
    With<CodeEditor>,
>;

/// Rebuild an editor's diagnostic icons and bars when its diagnostics, text,
/// colours or settings changed.
pub(crate) fn sync_diagnostic_glyphs(mut editors: DiagnosticGlyphEditors) {
    for (buffer, diagnostics, colors, render, misc, mut markers, mut bars) in &mut editors {
        if !diagnostics.is_changed()
            && !buffer.is_changed()
            && !colors.is_changed()
            && !render.is_changed()
            && !misc.is_changed()
        {
            continue;
        }
        // The worst severity per line, in line order.
        let mut per_line = BTreeMap::<usize, Severity>::new();
        if diagnostics_shown(&render, &misc) {
            let len = buffer.len_chars();
            // Like the squiggles, nothing for a range past the text.
            for d in diagnostics.iter().filter(|d| d.range.start <= len) {
                let line = buffer.char_to_line(d.range.start);
                let worst = per_line.entry(line).or_insert(d.severity);
                *worst = (*worst).max(d.severity);
            }
        }
        let new_markers: Vec<GlyphMarker> = per_line
            .iter()
            .filter(|_| render.diagnostic_glyphs)
            .map(|(&line, &severity)| GlyphMarker {
                line,
                kind: glyph_for(severity),
                color: colors.of(severity),
            })
            .collect();
        let new_bars: Vec<LineDecoration> = per_line
            .iter()
            .filter(|_| render.diagnostic_bars)
            .map(|(&line, &severity)| LineDecoration {
                line,
                kind: DecorationKind::DiagnosticBar,
                color: colors.of(severity),
            })
            .collect();
        // Touch the gutter's lists only when the diagnostic entries differ,
        // so typing with unchanged diagnostics rebuilds nothing.
        let old_markers: Vec<&GlyphMarker> = markers
            .0
            .iter()
            .filter(|m| is_diagnostic_glyph(m.kind))
            .collect();
        if !old_markers.iter().copied().eq(new_markers.iter()) {
            markers.0.retain(|m| !is_diagnostic_glyph(m.kind));
            markers.0.extend(new_markers);
        }
        let old_bars: Vec<&LineDecoration> = bars
            .0
            .iter()
            .filter(|d| matches!(d.kind, DecorationKind::DiagnosticBar))
            .collect();
        if !old_bars.iter().copied().eq(new_bars.iter()) {
            bars.0
                .retain(|d| !matches!(d.kind, DecorationKind::DiagnosticBar));
            bars.0.extend(new_bars);
        }
    }
}

fn glyph_for(severity: Severity) -> GlyphKind {
    match severity {
        Severity::Error => GlyphKind::DiagnosticError,
        Severity::Warning => GlyphKind::DiagnosticWarning,
        Severity::Information => GlyphKind::DiagnosticInfo,
        Severity::Hint => GlyphKind::DiagnosticHint,
    }
}

fn is_diagnostic_glyph(kind: GlyphKind) -> bool {
    matches!(
        kind,
        GlyphKind::DiagnosticError
            | GlyphKind::DiagnosticWarning
            | GlyphKind::DiagnosticInfo
            | GlyphKind::DiagnosticHint
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostics::Diagnostic;
    use crate::settings::RenderValidationDecorations;

    const TEXT: &str = "zero\none\ntwo\nthree\n";

    fn app_with_editor() -> (App, Entity) {
        let mut app = App::new();
        app.add_systems(Update, sync_diagnostic_glyphs);
        let editor = app
            .world_mut()
            .spawn((
                CodeEditor,
                InstancedText::<RopeBuffer>::new(RopeBuffer::new(TEXT)),
                RenderSettings {
                    diagnostic_glyphs: true,
                    diagnostic_bars: true,
                    ..default()
                },
            ))
            .id();
        (app, editor)
    }

    /// A diagnostic on `line`, from its first char.
    fn on_line(line: usize, severity: Severity) -> Diagnostic {
        let start = ropey::Rope::from_str(TEXT).line_to_char(line);
        Diagnostic {
            range: start..start + 2,
            severity,
            ..default()
        }
    }

    fn set(app: &mut App, editor: Entity, diagnostics: Vec<Diagnostic>) {
        app.world_mut()
            .entity_mut(editor)
            .insert(Diagnostics(diagnostics));
        app.update();
    }

    fn glyphs(app: &App, editor: Entity) -> Vec<(usize, GlyphKind)> {
        let markers = app.world().get::<GlyphMarkers>(editor).unwrap();
        markers.0.iter().map(|m| (m.line, m.kind)).collect()
    }

    fn bar_lines(app: &App, editor: Entity) -> Vec<usize> {
        let bars = app.world().get::<GutterDecorations>(editor).unwrap();
        bars.0
            .iter()
            .filter(|d| matches!(d.kind, DecorationKind::DiagnosticBar))
            .map(|d| d.line)
            .collect()
    }

    /// By default the gutter shows no diagnostics, as Monaco's doesn't:
    /// the squiggle marks them.
    #[test]
    fn by_default_diagnostics_stay_out_of_the_gutter() {
        let (mut app, editor) = app_with_editor();
        app.world_mut()
            .entity_mut(editor)
            .insert(RenderSettings::default());
        set(&mut app, editor, vec![on_line(3, Severity::Error)]);
        assert_eq!(glyphs(&app, editor), []);
        assert_eq!(bar_lines(&app, editor), Vec::<usize>::new());
    }

    #[test]
    fn a_warning_becomes_an_icon_and_a_bar_on_its_line() {
        let (mut app, editor) = app_with_editor();
        set(&mut app, editor, vec![on_line(3, Severity::Warning)]);
        assert_eq!(glyphs(&app, editor), [(3, GlyphKind::DiagnosticWarning)]);
        assert_eq!(bar_lines(&app, editor), [3]);
    }

    #[test]
    fn the_worst_severity_on_a_line_wins() {
        let (mut app, editor) = app_with_editor();
        set(
            &mut app,
            editor,
            vec![
                on_line(2, Severity::Warning),
                on_line(2, Severity::Error),
                on_line(2, Severity::Hint),
            ],
        );
        assert_eq!(glyphs(&app, editor), [(2, GlyphKind::DiagnosticError)]);
    }

    #[test]
    fn clearing_the_diagnostics_clears_the_gutter_and_keeps_other_glyphs() {
        let (mut app, editor) = app_with_editor();
        app.world_mut()
            .get_mut::<GlyphMarkers>(editor)
            .unwrap()
            .0
            .push(GlyphMarker {
                line: 0,
                kind: GlyphKind::Breakpoint,
                color: Color::WHITE,
            });
        set(&mut app, editor, vec![on_line(1, Severity::Error)]);
        set(&mut app, editor, vec![]);
        assert_eq!(glyphs(&app, editor), [(0, GlyphKind::Breakpoint)]);
        assert!(bar_lines(&app, editor).is_empty());
    }

    #[test]
    fn typing_with_unchanged_diagnostics_leaves_the_gutter_untouched() {
        let (mut app, editor) = app_with_editor();
        set(&mut app, editor, vec![on_line(1, Severity::Error)]);
        let tick = app.world().read_change_tick();
        app.world_mut()
            .get_mut::<InstancedText<RopeBuffer>>(editor)
            .unwrap()
            .set_changed();
        app.update();
        let markers = app
            .world()
            .entity(editor)
            .get_ref::<GlyphMarkers>()
            .unwrap();
        assert!(!markers
            .last_changed()
            .is_newer_than(tick, app.world().read_change_tick()));
    }

    #[test]
    fn a_range_past_the_text_draws_no_icon() {
        let (mut app, editor) = app_with_editor();
        let past = TEXT.chars().count() + 5;
        set(
            &mut app,
            editor,
            vec![Diagnostic {
                range: past..past,
                ..default()
            }],
        );
        assert!(glyphs(&app, editor).is_empty());
    }

    #[test]
    fn hidden_validation_decorations_draw_nothing() {
        let (mut app, editor) = app_with_editor();
        app.world_mut()
            .get_mut::<RenderSettings>(editor)
            .unwrap()
            .render_validation_decorations = RenderValidationDecorations::Off;
        set(&mut app, editor, vec![on_line(0, Severity::Error)]);
        assert!(glyphs(&app, editor).is_empty());

        // `Editable` hides them in a read-only editor.
        app.world_mut()
            .get_mut::<RenderSettings>(editor)
            .unwrap()
            .render_validation_decorations = RenderValidationDecorations::Editable;
        app.world_mut().get_mut::<Misc>(editor).unwrap().read_only = true;
        app.update();
        assert!(glyphs(&app, editor).is_empty());
    }
}
