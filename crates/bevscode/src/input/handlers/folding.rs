//! Code-folding command observers — ToggleFold, Fold, Unfold, FoldAll, UnfoldAll,
//! plus the change-detection system that fans `is_folded` transitions
//! as `FoldStateChanged` events on the editor.

use bevy_instanced_text_editor::RopeBuffer;
use std::collections::HashMap;

use crate::input::commands::{Fold, FoldAll, ToggleFold, Unfold, UnfoldAll};
use crate::types::events::FoldStateChanged;
use crate::types::*;
use bevy::prelude::*;

type FoldAtCaretQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static CursorState,
        &'static crate::text_view::InstancedText<RopeBuffer>,
        &'static mut FoldState,
    ),
    With<CodeEditor>,
>;

fn at_caret(entity: Entity, q: &mut FoldAtCaretQuery, f: impl FnOnce(&mut FoldState, usize)) {
    let Ok((cursor, buffer, mut fold_state)) = q.get_mut(entity) else {
        return;
    };
    let line = buffer.char_to_line(cursor.position.0);
    f(&mut fold_state, line);
}

pub fn on_toggle_fold(trigger: On<ToggleFold>, mut q: FoldAtCaretQuery) {
    at_caret(trigger.event().entity, &mut q, |f, line| {
        f.toggle_fold_at_line(line);
    });
}

pub fn on_fold(trigger: On<Fold>, mut q: FoldAtCaretQuery) {
    at_caret(trigger.event().entity, &mut q, |f, line| {
        f.fold_at_line(line);
    });
}

pub fn on_unfold(trigger: On<Unfold>, mut q: FoldAtCaretQuery) {
    at_caret(trigger.event().entity, &mut q, |f, line| {
        f.unfold_at_line(line);
    });
}

pub fn on_fold_all(trigger: On<FoldAll>, mut q: Query<&mut FoldState, With<CodeEditor>>) {
    if let Ok(mut fold_state) = q.get_mut(trigger.event().entity) {
        fold_state.fold_all();
    }
}

pub fn on_unfold_all(trigger: On<UnfoldAll>, mut q: Query<&mut FoldState, With<CodeEditor>>) {
    if let Ok(mut fold_state) = q.get_mut(trigger.event().entity) {
        fold_state.unfold_all();
    }
}

/// Watches `Changed<FoldState>` and triggers one `FoldStateChanged` per
/// region whose `is_folded` flipped since the last frame. The fold-region
/// detector rebuilds `regions` on each re-parse without changing fold flags;
/// without per-region diffing hosts would see a flood of false positives on
/// every keystroke.
///
/// Uses a per-editor fingerprint over the folded-line set ([`FoldTransitions`])
/// as a fast-path:
/// async reparse completions rebuild `regions` but preserve `is_folded`, so
/// the fingerprint stays stable and we skip the per-region diff entirely.
/// Without this fast path, sqlite3.c's thousands of regions cost ~8 ms per
/// reparse just to discover nothing flipped.
type FoldStateChangedQuery<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static FoldState, &'static mut FoldTransitions),
    (With<CodeEditor>, Changed<FoldState>),
>;

/// What [`emit_fold_state_changed`] last saw of an editor's folds: the
/// fingerprint of its folded set, and each region's fold flag by start line.
#[derive(Component, Default, Debug, Reflect)]
#[reflect(Component, Default, Debug)]
pub(crate) struct FoldTransitions {
    fingerprint: Option<u64>,
    known: HashMap<usize, bool>,
}

pub(crate) fn emit_fold_state_changed(mut q: FoldStateChangedQuery, mut commands: Commands) {
    for (entity, state, mut transitions) in &mut q {
        // Cheap fingerprint: XOR-fold of folded regions' start_line. Stable
        // under reordering (XOR is commutative) but flips bit-precisely when
        // any region's is_folded flag toggles.
        let mut fp: u64 = 0;
        let mut folded_count: u64 = 0;
        for r in &state.regions {
            if r.is_folded {
                fp ^= (r.start_line as u64).wrapping_mul(0x9E3779B97F4A7C15);
                folded_count += 1;
            }
        }
        let fp = fp ^ folded_count.wrapping_mul(0xBF58476D1CE4E5B9);
        if transitions.fingerprint == Some(fp) {
            continue;
        }
        transitions.fingerprint = Some(fp);

        // Fingerprint changed — fall back to the per-region diff to find
        // exactly which lines flipped.
        let mut seen: HashMap<usize, bool> = HashMap::with_capacity(state.regions.len());
        for region in &state.regions {
            seen.insert(region.start_line, region.is_folded);
            let prev = transitions.known.get(&region.start_line).copied();
            if prev != Some(region.is_folded) {
                commands.trigger(FoldStateChanged {
                    entity,
                    start_line: region.start_line,
                    is_folded: region.is_folded,
                });
            }
        }
        // Regions that no longer exist (a re-parse merged or split them) are
        // dropped: re-introducing the same start_line counts as a fresh
        // transition, which is the right behavior.
        transitions.known = seen;
    }
}
