//! Inline annotations as a provider-agnostic model (design D15): short
//! labels drawn inside a line between its characters, like inlay hints
//! (`: i32`, `name:`). The text after one shifts right; the buffer doesn't
//! change.
//!
//! Any provider fills an editor's [`InlineAnnotations`]: the LSP adapter
//! from a server's inlay hints, an AI assistant, or a host. Offsets are
//! char offsets into the buffer; edits move them with the text they're on
//! ([`crate::char_offsets`]) until the provider replaces them.

use bevy::prelude::*;
use bevy_instanced_text_editor::RopeBuffer;

use crate::display_map::{set_layer_virtual_text, DecorationLayer, LineDecorations, VirtualText};
use crate::text_view::InstancedText;
use crate::types::CodeEditor;

/// What an [`InlineAnnotation`] says, for styling.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Reflect)]
#[reflect(Debug, Default, PartialEq, Hash)]
pub enum AnnotationKind {
    /// A type (`: i32`).
    Type,
    /// A parameter name (`name:`).
    Parameter,
    #[default]
    Other,
}

/// One label drawn before the char at `offset`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Reflect)]
#[reflect(Debug, Default, PartialEq)]
pub struct InlineAnnotation {
    /// Char offset into the buffer; the label goes before this char.
    pub offset: usize,
    pub label: String,
    pub kind: AnnotationKind,
}

/// An editor's inline annotations. Replace the list to update them.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq, Deref, DerefMut, Reflect)]
#[reflect(Component, Debug, Default, PartialEq)]
pub struct InlineAnnotations(pub Vec<InlineAnnotation>);

/// How inline annotations look: a colour per kind and their size relative
/// to the editor's text.
#[derive(Component, Clone, Debug, PartialEq, Reflect)]
#[reflect(Component, Default, Debug, PartialEq)]
pub struct InlineAnnotationStyle {
    pub type_color: Color,
    pub parameter_color: Color,
    pub other_color: Color,
    pub font_scale: f32,
}

impl Default for InlineAnnotationStyle {
    fn default() -> Self {
        Self {
            type_color: Color::srgba(0.5, 0.7, 0.9, 0.7),
            parameter_color: Color::srgba(0.7, 0.6, 0.9, 0.7),
            other_color: Color::srgba(0.6, 0.6, 0.6, 0.7),
            font_scale: 0.85,
        }
    }
}

impl InlineAnnotationStyle {
    /// The colour for `kind`.
    pub fn color(&self, kind: AnnotationKind) -> Color {
        match kind {
            AnnotationKind::Type => self.type_color,
            AnnotationKind::Parameter => self.parameter_color,
            AnnotationKind::Other => self.other_color,
        }
    }
}

type AnnotatedEditors<'w, 's> = Query<
    'w,
    's,
    (
        Ref<'static, InstancedText<RopeBuffer>>,
        Ref<'static, InlineAnnotations>,
        Ref<'static, InlineAnnotationStyle>,
        &'static mut LineDecorations,
    ),
    With<CodeEditor>,
>;

/// Turn each editor's annotations into its inlay virtual-text layer when
/// they, the text or the style changed.
pub(crate) fn annotations_to_virtual_text(mut editors: AnnotatedEditors) {
    for (buffer, annotations, style, mut decorations) in &mut editors {
        if !annotations.is_changed() && !buffer.is_changed() && !style.is_changed() {
            continue;
        }
        let rope = buffer.rope();
        let len = rope.len_chars();
        let mut text: Vec<VirtualText> = annotations
            .iter()
            .filter(|a| a.offset <= len)
            .map(|a| {
                let line = rope.char_to_line(a.offset);
                let byte = rope.char_to_byte(a.offset) - rope.line_to_byte(line);
                VirtualText {
                    line: line as u32,
                    byte,
                    span: annotation_span(a, &style),
                }
            })
            .collect();
        // In text order; several at one place keep the provider's order.
        text.sort_by_key(|v| (v.line, v.byte));
        set_layer_virtual_text(&mut decorations, DecorationLayer::InlayHints, text);
    }
}

fn annotation_span(
    annotation: &InlineAnnotation,
    style: &InlineAnnotationStyle,
) -> bevy_instanced_text::FormattedSpan {
    let mut text_style = bevy_instanced_text::TextStyle::fg(style.color(annotation.kind));
    if style.font_scale != 1.0 {
        text_style = text_style.with_scale(style.font_scale);
    }
    bevy_instanced_text::FormattedSpan::virtual_inline(annotation.label.clone(), text_style)
}

/// Registers the model and draws it.
pub struct InlineAnnotationsPlugin;

impl Plugin for InlineAnnotationsPlugin {
    fn build(&self, app: &mut App) {
        app.register_type::<AnnotationKind>()
            .register_type::<InlineAnnotation>()
            .register_type::<InlineAnnotations>()
            .register_type::<InlineAnnotationStyle>()
            .add_systems(
                PostUpdate,
                annotations_to_virtual_text.in_set(crate::display_map::DecorationSystems),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_annotation_lands_before_its_char_in_bytes() {
        let mut app = App::new();
        app.add_systems(Update, annotations_to_virtual_text);
        // `é` is two bytes: char 6 of line 1 (`x`) is byte 7 of the line.
        let text = "ab\nlet é x\n";
        let editor = app
            .world_mut()
            .spawn((
                CodeEditor,
                InstancedText::<RopeBuffer>::new(RopeBuffer::new(text)),
                InlineAnnotations(vec![
                    InlineAnnotation {
                        offset: 3 + 6,
                        label: ": i32".into(),
                        kind: AnnotationKind::Type,
                    },
                    InlineAnnotation {
                        offset: 999,
                        label: "gone".into(),
                        kind: AnnotationKind::Other,
                    },
                ]),
            ))
            .id();
        app.update();
        let decorations = app.world().get::<LineDecorations>(editor).unwrap();
        let placed: Vec<(u32, usize, String)> = decorations
            .virtual_text(DecorationLayer::InlayHints)
            .iter()
            .map(|v| (v.line, v.byte, v.span.text.to_string()))
            .collect();
        assert_eq!(placed, [(1, 7, ": i32".to_string())]);
    }
}
