//! Span decorations: attributes laid over byte ranges of the text, and
//! virtual text spliced between its bytes, composed with the syntax styles
//! into the one `LineStyles` the text view draws.
//!
//! Producers (links, bracket match, and with `bevy_code_editor_lsp` diagnostics
//! and inlay hints) each own a [`DecorationLayer`] of an editor's
//! [`LineDecorations`] and replace it when what they show changes
//! ([`set_layer_spans`], [`set_layer_virtual_text`]). They run in
//! [`DecorationSystems`], before [`compose_line_styles`] merges, in layer
//! order, the syntax styles, every layer's spans and every layer's virtual
//! text into `LineStyles` (D24: layering is the editor's job, upstream draws
//! one style per run).
//!
//! Backgrounds are not span attributes here: `bevy_instanced_text` 0.1.2
//! turns a run's `bg` into a background for the whole line, so bracket and
//! occurrence backgrounds stay row rects.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use bevy::prelude::*;
use bevy_instanced_text::{BufferLine, FormattedSpan, LineStyles, TextDecoration, TextStyle};
use bevy_instanced_text_editor::RopeBuffer;

use crate::text_view::InstancedText;
use crate::types::CodeEditor;

type LineMap<V> = bevy::platform::collections::HashMap<BufferLine, V>;

/// A producer's slot in [`LineDecorations`]. Layers compose in this order:
/// a later layer's attribute wins where two overlap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Reflect)]
pub enum DecorationLayer {
    /// Detected URLs (`Misc::links`).
    Links,
    /// The bracket pair at the caret (`BracketConfig`, underline style).
    BracketMatch,
    /// LSP diagnostics.
    Diagnostics,
    /// LSP inlay hints (virtual text).
    InlayHints,
    /// An app's own layer; composes after the built-in ones, in number order.
    Custom(u16),
}

/// An underline drawn under a span.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct SpanUnderline {
    pub color: Color,
    /// A wavy line (diagnostics) rather than a straight one.
    pub squiggle: bool,
}

/// What a decoration does to the text it covers. `None` fields leave the
/// text's own style alone.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct SpanStyle {
    pub underline: Option<SpanUnderline>,
    pub strikethrough: Option<Color>,
    /// Text colour override.
    pub color: Option<Color>,
    /// The run is a link to this target.
    #[reflect(ignore)]
    pub link: Option<Arc<str>>,
}

impl SpanStyle {
    /// A straight underline.
    pub fn underline(color: Color) -> Self {
        Self {
            underline: Some(SpanUnderline {
                color,
                squiggle: false,
            }),
            ..default()
        }
    }

    /// A wavy underline.
    pub fn squiggle(color: Color) -> Self {
        Self {
            underline: Some(SpanUnderline {
                color,
                squiggle: true,
            }),
            ..default()
        }
    }

    fn apply(&self, style: &mut TextStyle) {
        if let Some(underline) = self.underline {
            let kind = if underline.squiggle {
                TextDecoration::SQUIGGLE
            } else {
                TextDecoration::UNDERLINE
            };
            style
                .decoration
                .remove(TextDecoration::UNDERLINE | TextDecoration::SQUIGGLE);
            style.decoration |= kind;
            style.underline_color = Some(underline.color);
        }
        if let Some(color) = self.strikethrough {
            style.decoration |= TextDecoration::STRIKETHROUGH;
            style.strikethrough_color = Some(color);
        }
        if let Some(color) = self.color {
            style.fg = color;
        }
        if let Some(link) = &self.link {
            style.link = Some(link.clone());
        }
    }
}

/// A decoration over bytes `bytes` of buffer line `line` (byte offsets
/// within the line).
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct DecorationSpan {
    pub line: u32,
    pub bytes: Range<usize>,
    pub style: SpanStyle,
}

/// Text drawn at byte `byte` of buffer line `line` that isn't in the buffer
/// (an inlay hint, ghost text). `span` should be
/// [`FormattedSpan::virtual_inline`].
#[derive(Clone, Debug, PartialEq)]
pub struct VirtualText {
    pub line: u32,
    pub byte: usize,
    pub span: FormattedSpan,
}

/// An editor's span decorations and virtual text, by layer.
#[derive(Component, Default, Debug)]
pub struct LineDecorations {
    spans: BTreeMap<DecorationLayer, Vec<DecorationSpan>>,
    virtual_text: BTreeMap<DecorationLayer, Vec<VirtualText>>,
}

impl LineDecorations {
    /// The spans of `layer`.
    pub fn spans(&self, layer: DecorationLayer) -> &[DecorationSpan] {
        self.spans.get(&layer).map_or(&[], Vec::as_slice)
    }

    /// The virtual text of `layer`.
    pub fn virtual_text(&self, layer: DecorationLayer) -> &[VirtualText] {
        self.virtual_text.get(&layer).map_or(&[], Vec::as_slice)
    }

    fn is_empty(&self) -> bool {
        self.spans.values().all(Vec::is_empty) && self.virtual_text.values().all(Vec::is_empty)
    }
}

/// Replace `layer`'s spans, touching the component only when they differ.
pub fn set_layer_spans(
    decorations: &mut Mut<LineDecorations>,
    layer: DecorationLayer,
    spans: Vec<DecorationSpan>,
) {
    if decorations.spans(layer) != spans.as_slice() {
        decorations.spans.insert(layer, spans);
    }
}

/// Replace `layer`'s virtual text, touching the component only when it
/// differs.
pub fn set_layer_virtual_text(
    decorations: &mut Mut<LineDecorations>,
    layer: DecorationLayer,
    text: Vec<VirtualText>,
) {
    if decorations.virtual_text(layer) != text.as_slice() {
        decorations.virtual_text.insert(layer, text);
    }
}

/// The syntax highlighter's styles for the lines it covers, before
/// decorations ([`compose_line_styles`] turns them into `LineStyles`).
#[derive(Component, Default, Debug, Clone, PartialEq)]
pub struct SyntaxLineStyles {
    /// Runs per buffer line.
    pub by_line: LineMap<Vec<FormattedSpan>>,
    /// The buffer lines the highlighter keeps styled (the visible window
    /// plus a margin), `None` without a highlighter. Decorations outside it
    /// aren't composed: those lines aren't drawn, and composing every
    /// diagnostic of a large file on each change would be the cost.
    pub covered: Option<Range<u32>>,
}

/// Span producers run here, after the frame's edits and before
/// [`compose_line_styles`].
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct DecorationSystems;

type ComposeQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        Ref<'static, InstancedText<RopeBuffer>>,
        Ref<'static, SyntaxLineStyles>,
        Ref<'static, LineDecorations>,
        Ref<'static, bevy::text::TextColor>,
        &'static LineStyles,
    ),
    With<CodeEditor>,
>;

/// Write each editor's `LineStyles`: its syntax styles, then every layer's
/// spans, then every layer's virtual text. Runs when any of them (or the
/// default text colour, which undecorated runs use) changed, or the text
/// did while there are decorations (an undecorated-by-syntax line's run is
/// a copy of its text).
pub fn compose_line_styles(mut commands: Commands, editors: ComposeQuery) {
    for (entity, buffer, syntax, decorations, text_color, current) in &editors {
        let text_changed = buffer.is_changed() && !decorations.is_empty();
        if !syntax.is_changed()
            && !decorations.is_changed()
            && !text_color.is_changed()
            && !text_changed
        {
            continue;
        }
        let next = if decorations.is_empty() {
            syntax.by_line.clone()
        } else {
            compose(buffer.rope(), &syntax, &decorations, text_color.0)
        };
        if *current.by_line != next {
            commands.entity(entity).insert(LineStyles::new(next));
        }
    }
}

fn compose(
    rope: &ropey::Rope,
    syntax: &SyntaxLineStyles,
    decorations: &LineDecorations,
    text_color: Color,
) -> LineMap<Vec<FormattedSpan>> {
    let mut by_line = syntax.by_line.clone();
    let rope_lines = rope.len_lines() as u32;
    let window = syntax.covered.clone().unwrap_or(0..rope_lines);
    for spans in decorations.spans.values() {
        for span in spans {
            if let Some(runs) = line_runs(&mut by_line, rope, &window, span.line, text_color) {
                apply_span(runs, span.bytes.clone(), &span.style);
            }
        }
    }
    let mut virtual_by_line: LineMap<Vec<&VirtualText>> = LineMap::default();
    for texts in decorations.virtual_text.values() {
        for text in texts {
            virtual_by_line
                .entry(BufferLine(text.line))
                .or_default()
                .push(text);
        }
    }
    for (line, mut texts) in virtual_by_line {
        // Stable: texts at one byte keep their layer, then input, order.
        texts.sort_by_key(|t| t.byte);
        if let Some(runs) = line_runs(&mut by_line, rope, &window, line.0, text_color) {
            *runs = splice_virtual_text(runs, &texts);
        }
    }
    by_line
}

/// The runs of `line`, starting an unhighlighted line inside `window` as one
/// run in the default colour (as the view would draw it). `None` past the
/// end, or for an unhighlighted line outside `window`.
fn line_runs<'a>(
    by_line: &'a mut LineMap<Vec<FormattedSpan>>,
    rope: &ropey::Rope,
    window: &Range<u32>,
    line: u32,
    text_color: Color,
) -> Option<&'a mut Vec<FormattedSpan>> {
    if line as usize >= rope.len_lines() {
        return None;
    }
    let key = BufferLine(line);
    if !by_line.contains_key(&key) && !window.contains(&line) {
        return None;
    }
    Some(by_line.entry(key).or_insert_with(|| {
        let text = rope.line(line as usize).to_string();
        vec![FormattedSpan::new(text, TextStyle::fg(text_color))]
    }))
}

/// Apply `style` to the source bytes `bytes` of `runs`, splitting the runs
/// it starts or ends inside.
pub(crate) fn apply_span(runs: &mut Vec<FormattedSpan>, bytes: Range<usize>, style: &SpanStyle) {
    if bytes.start >= bytes.end {
        return;
    }
    let mut out = Vec::with_capacity(runs.len() + 2);
    let mut cursor = 0usize;
    for run in runs.drain(..) {
        if run.is_virtual {
            out.push(run);
            continue;
        }
        let start = cursor;
        let end = start + run.text.len();
        cursor = end;
        let lo = bytes.start.clamp(start, end);
        let hi = bytes.end.clamp(start, end);
        if lo >= hi
            || !run.text.is_char_boundary(lo - start)
            || !run.text.is_char_boundary(hi - start)
        {
            out.push(run);
            continue;
        }
        let (before, rest) = run.text.split_at(lo - start);
        let (inside, after) = rest.split_at(hi - lo);
        if !before.is_empty() {
            out.push(FormattedSpan::new(before, run.style.clone()));
        }
        let mut styled = run.style.clone();
        style.apply(&mut styled);
        out.push(FormattedSpan::new(inside, styled));
        if !after.is_empty() {
            out.push(FormattedSpan::new(after, run.style.clone()));
        }
    }
    *runs = out;
}

/// Splice `texts` (sorted by byte) between the source bytes of `runs`. Text
/// at a run boundary goes before the next run; text past the end appends.
pub(crate) fn splice_virtual_text(
    runs: &[FormattedSpan],
    texts: &[&VirtualText],
) -> Vec<FormattedSpan> {
    let mut out = Vec::with_capacity(runs.len() + texts.len());
    let mut texts = texts.iter().peekable();
    let mut cursor = 0usize;
    for run in runs {
        if run.is_virtual {
            out.push(run.clone());
            continue;
        }
        let start = cursor;
        let end = start + run.text.len();
        cursor = end;
        let mut cut = 0usize;
        while let Some(text) = texts.peek() {
            if text.byte >= end {
                break;
            }
            let local = text.byte.saturating_sub(start);
            if local > cut && run.text.is_char_boundary(local) {
                out.push(FormattedSpan::new(&run.text[cut..local], run.style.clone()));
                cut = local;
            }
            out.push(texts.next().unwrap().span.clone());
        }
        if cut < run.text.len() {
            out.push(FormattedSpan::new(&run.text[cut..], run.style.clone()));
        }
    }
    out.extend(texts.map(|t| t.span.clone()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str) -> FormattedSpan {
        FormattedSpan::new(text, TextStyle::fg(Color::WHITE))
    }

    fn texts(runs: &[FormattedSpan]) -> Vec<&str> {
        runs.iter().map(|r| r.text.as_str()).collect()
    }

    fn virtual_at(byte: usize, text: &str) -> VirtualText {
        VirtualText {
            line: 0,
            byte,
            span: FormattedSpan::virtual_inline(text, TextStyle::fg(Color::BLACK)),
        }
    }

    #[test]
    fn a_span_splits_the_runs_it_starts_and_ends_in() {
        let red = Color::srgb(1.0, 0.0, 0.0);
        let mut runs = vec![run("let x"), run(" = foo()")];
        apply_span(&mut runs, 4..9, &SpanStyle::squiggle(red));
        assert_eq!(texts(&runs), ["let ", "x", " = f", "oo()"]);
        for styled in [&runs[1], &runs[2]] {
            assert!(styled.style.decoration.contains(TextDecoration::SQUIGGLE));
            assert_eq!(styled.style.underline_color, Some(red));
        }
        assert!(runs[0].style.decoration.is_empty());
        assert!(runs[3].style.decoration.is_empty());
    }

    #[test]
    fn a_later_underline_replaces_an_earlier_one() {
        let mut runs = vec![run("abc")];
        apply_span(&mut runs, 0..3, &SpanStyle::squiggle(Color::WHITE));
        apply_span(&mut runs, 0..3, &SpanStyle::underline(Color::BLACK));
        let style = &runs[0].style;
        assert!(style.decoration.contains(TextDecoration::UNDERLINE));
        assert!(!style.decoration.contains(TextDecoration::SQUIGGLE));
        assert_eq!(style.underline_color, Some(Color::BLACK));
    }

    #[test]
    fn spans_skip_virtual_runs_and_off_boundary_bytes() {
        let mut runs = vec![
            run("ab"),
            FormattedSpan::virtual_inline(": T", TextStyle::fg(Color::BLACK)),
            run("é"),
        ];
        // Byte 3 is inside `é` (bytes 2..4): that run is left alone.
        apply_span(&mut runs, 1..3, &SpanStyle::underline(Color::WHITE));
        assert_eq!(texts(&runs), ["a", "b", ": T", "é"]);
        assert!(runs[2].style.decoration.is_empty());
        assert!(runs[3].style.decoration.is_empty());
    }

    #[test]
    fn virtual_text_goes_between_source_bytes() {
        let runs = vec![run("let x"), run(" = foo()")];
        let at_boundary = virtual_at(5, ": i32");
        let inside = virtual_at(8, "a: ");
        let past_end = virtual_at(40, " // end");
        let out = splice_virtual_text(&runs, &[&at_boundary, &inside, &past_end]);
        assert_eq!(
            texts(&out),
            ["let x", ": i32", " = ", "a: ", "foo()", " // end"]
        );
        let virtuals: Vec<bool> = out.iter().map(|r| r.is_virtual).collect();
        assert_eq!(virtuals, [false, true, false, true, false, true]);
    }

    #[test]
    fn coincident_virtual_text_keeps_its_order() {
        let runs = vec![run("xy")];
        let a = virtual_at(1, "[A]");
        let b = virtual_at(1, "[B]");
        let out = splice_virtual_text(&runs, &[&a, &b]);
        assert_eq!(texts(&out), ["x", "[A]", "[B]", "y"]);
    }

    #[test]
    fn unhighlighted_lines_outside_the_highlight_window_are_left_alone() {
        let rope = ropey::Rope::from_str("a\nb\nc\n");
        let mut decorations = LineDecorations::default();
        let span = |line| DecorationSpan {
            line,
            bytes: 0..1,
            style: SpanStyle::underline(Color::WHITE),
        };
        decorations
            .spans
            .insert(DecorationLayer::Diagnostics, vec![span(0), span(2)]);
        let syntax = SyntaxLineStyles {
            by_line: LineMap::default(),
            covered: Some(0..2),
        };
        let out = compose(&rope, &syntax, &decorations, Color::BLACK);
        assert!(out.contains_key(&BufferLine(0)));
        assert!(!out.contains_key(&BufferLine(2)));
    }

    #[test]
    fn decorations_on_an_unhighlighted_line_style_its_text() {
        let rope = ropey::Rope::from_str("plain\nhttps://x.y\n");
        let mut decorations = LineDecorations::default();
        decorations.spans.insert(
            DecorationLayer::Links,
            vec![DecorationSpan {
                line: 1,
                bytes: 0..11,
                style: SpanStyle::underline(Color::WHITE),
            }],
        );
        let out = compose(
            &rope,
            &SyntaxLineStyles::default(),
            &decorations,
            Color::BLACK,
        );
        let line = &out[&BufferLine(1)];
        assert_eq!(texts(line), ["https://x.y", "\n"]);
        assert!(line[0].style.decoration.contains(TextDecoration::UNDERLINE));
        assert_eq!(line[0].style.fg, Color::BLACK);
        assert!(!out.contains_key(&BufferLine(0)));
    }

    #[test]
    fn layers_compose_in_order() {
        let rope = ropey::Rope::from_str("abc\n");
        let mut decorations = LineDecorations::default();
        let span = |color| DecorationSpan {
            line: 0,
            bytes: 0..3,
            style: SpanStyle::underline(color),
        };
        // Inserted out of order; `Diagnostics` composes after `Links`.
        decorations
            .spans
            .insert(DecorationLayer::Diagnostics, vec![span(Color::BLACK)]);
        decorations
            .spans
            .insert(DecorationLayer::Links, vec![span(Color::WHITE)]);
        let out = compose(
            &rope,
            &SyntaxLineStyles::default(),
            &decorations,
            Color::WHITE,
        );
        assert_eq!(
            out[&BufferLine(0)][0].style.underline_color,
            Some(Color::BLACK)
        );
    }
}

#[cfg(test)]
mod system_tests {
    use super::*;

    fn app_with_editor(text: &str) -> (App, Entity) {
        let mut app = App::new();
        app.add_systems(Update, compose_line_styles);
        let editor = app
            .world_mut()
            .spawn((
                CodeEditor,
                InstancedText::<RopeBuffer>::new(RopeBuffer::new(text)),
            ))
            .id();
        app.update();
        (app, editor)
    }

    fn line_text(app: &App, editor: Entity, line: u32) -> String {
        let styles = app.world().get::<LineStyles>(editor).unwrap();
        styles.by_line[&BufferLine(line)]
            .iter()
            .map(|run| &*run.text)
            .collect()
    }

    /// Without a highlighter a decorated line's run is a copy of its text,
    /// so an edit that leaves the spans alone must still recompose it.
    #[test]
    fn an_edit_recomposes_an_unhighlighted_decorated_line() {
        let (mut app, editor) = app_with_editor("https://x.y\n");
        {
            let mut entity = app.world_mut().entity_mut(editor);
            let mut decorations = entity.get_mut::<LineDecorations>().unwrap();
            set_layer_spans(
                &mut decorations,
                DecorationLayer::Links,
                vec![DecorationSpan {
                    line: 0,
                    bytes: 0..11,
                    style: SpanStyle::underline(Color::WHITE),
                }],
            );
        }
        app.update();
        assert_eq!(line_text(&app, editor, 0), "https://x.y\n");

        app.world_mut()
            .get_mut::<InstancedText<RopeBuffer>>(editor)
            .unwrap()
            .replace(11..11, " ok");
        app.update();
        assert_eq!(line_text(&app, editor, 0), "https://x.y ok\n");
    }
}
