//! Row decorations: the rectangles drawn behind or over an editor's text
//! (the current-line band, selection, indent guides, rulers, the fold band,
//! document highlights, carets, the bracket box, whitespace marks), each a
//! layer of [`RowRect`]s in the editor's [`RowDecorations`].
//! [`compose_row_decorations`] concatenates the layers, in [`RowLayer`]
//! order, into the text view's `TextUnderlays` and `TextOverlays`.
//!
//! Text attributes (underlines, squiggles, links, virtual text) are spans,
//! not rectangles: see [`super::decorations`].

use std::collections::BTreeMap;

use bevy::prelude::*;
use bevy_instanced_text::{RowRect, TextOverlays, TextUnderlays};

use crate::types::CodeEditor;

/// Whether a layer's rectangles are drawn behind the text or over it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Reflect)]
pub enum RowPlacement {
    /// Behind the text (`TextUnderlays`).
    Under,
    /// Over the text (`TextOverlays`).
    Over,
}

/// A producer's slot in [`RowDecorations`]. Within a placement, layers draw
/// in this order (a later layer on top).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Reflect)]
pub enum RowLayer {
    /// The caret line's band (under), and its border and the caret word's
    /// highlight (over), `CursorLine`.
    CurrentLine,
    /// Indentation guides.
    IndentGuides,
    /// Vertical rulers.
    Rulers,
    /// The band behind a folded line.
    FoldBand,
    /// Selections.
    Selection,
    /// Occurrences of the symbol at the caret (document highlights).
    DocumentHighlights,
    /// Carets.
    Carets,
    /// The box around the matched bracket pair.
    BracketBox,
    /// Rendered whitespace marks.
    Whitespace,
    /// An app's own layer; draws after the built-in ones, in number order.
    Custom(u16),
}

/// An editor's row decorations, by placement and layer.
#[derive(Component, Default, Debug, Clone, PartialEq, Reflect)]
#[reflect(Component, Default, Debug)]
pub struct RowDecorations {
    under: BTreeMap<RowLayer, Vec<RowRect>>,
    over: BTreeMap<RowLayer, Vec<RowRect>>,
}

impl RowDecorations {
    /// The rectangles of `layer` at `placement`.
    pub fn rects(&self, placement: RowPlacement, layer: RowLayer) -> &[RowRect] {
        self.map(placement).get(&layer).map_or(&[], Vec::as_slice)
    }

    fn map(&self, placement: RowPlacement) -> &BTreeMap<RowLayer, Vec<RowRect>> {
        match placement {
            RowPlacement::Under => &self.under,
            RowPlacement::Over => &self.over,
        }
    }

    fn map_mut(&mut self, placement: RowPlacement) -> &mut BTreeMap<RowLayer, Vec<RowRect>> {
        match placement {
            RowPlacement::Under => &mut self.under,
            RowPlacement::Over => &mut self.over,
        }
    }

    fn concat(&self, placement: RowPlacement) -> Vec<RowRect> {
        self.map(placement).values().flatten().cloned().collect()
    }
}

/// Replace `layer`'s rectangles at `placement`, touching the component only
/// when they differ.
pub fn set_row_layer(
    decorations: &mut Mut<RowDecorations>,
    placement: RowPlacement,
    layer: RowLayer,
    rects: Vec<RowRect>,
) {
    if decorations.rects(placement, layer) == rects.as_slice() {
        return;
    }
    let map = decorations.map_mut(placement);
    if rects.is_empty() {
        map.remove(&layer);
    } else {
        map.insert(layer, rects);
    }
}

/// Write each editor's `TextUnderlays` and `TextOverlays` from its
/// [`RowDecorations`] when they changed.
pub fn compose_row_decorations(
    mut editors: Query<
        (Ref<RowDecorations>, &mut TextUnderlays, &mut TextOverlays),
        With<CodeEditor>,
    >,
) {
    for (decorations, mut underlays, mut overlays) in &mut editors {
        if !decorations.is_changed() {
            continue;
        }
        let under = decorations.concat(RowPlacement::Under);
        if underlays.0 != under {
            underlays.0 = under;
        }
        let over = decorations.concat(RowPlacement::Over);
        if overlays.0 != over {
            overlays.0 = over;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_instanced_text::{CornerRadii, DisplayRow, RowVertical};

    fn rect(row: u32) -> RowRect {
        RowRect {
            display_row: DisplayRow(row),
            horizontal: (0.0..1.0).into(),
            vertical: RowVertical::FullRow,
            color: Color::WHITE,
            corners: CornerRadii::ZERO,
        }
    }

    #[test]
    fn layers_draw_in_order_and_unchanged_layers_leave_the_component_alone() {
        let mut app = App::new();
        app.add_systems(Update, compose_row_decorations);
        let editor = app
            .world_mut()
            .spawn((
                CodeEditor,
                RowDecorations::default(),
                TextUnderlays::default(),
                TextOverlays::default(),
            ))
            .id();
        {
            let mut entity = app.world_mut().entity_mut(editor);
            let mut rows = entity.get_mut::<RowDecorations>().unwrap();
            set_row_layer(
                &mut rows,
                RowPlacement::Under,
                RowLayer::Selection,
                vec![rect(2)],
            );
            set_row_layer(
                &mut rows,
                RowPlacement::Under,
                RowLayer::CurrentLine,
                vec![rect(1)],
            );
            set_row_layer(
                &mut rows,
                RowPlacement::Over,
                RowLayer::Custom(0),
                vec![rect(4)],
            );
            set_row_layer(
                &mut rows,
                RowPlacement::Over,
                RowLayer::Carets,
                vec![rect(3)],
            );
        }
        app.update();
        let rows = |w: &World, under: bool| -> Vec<u32> {
            let rects = if under {
                &w.get::<TextUnderlays>(editor).unwrap().0
            } else {
                &w.get::<TextOverlays>(editor).unwrap().0
            };
            rects.iter().map(|r| r.display_row.0).collect()
        };
        assert_eq!(rows(app.world(), true), [1, 2]);
        assert_eq!(rows(app.world(), false), [3, 4]);

        let mut entity = app.world_mut().entity_mut(editor);
        let mut decorations = entity.get_mut::<RowDecorations>().unwrap();
        let before = decorations.last_changed();
        set_row_layer(
            &mut decorations,
            RowPlacement::Over,
            RowLayer::Carets,
            vec![rect(3)],
        );
        assert_eq!(decorations.last_changed(), before);
    }
}
