//! Code folding types

use bevy::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq, Reflect)]
#[reflect(Debug, PartialEq)]
pub struct FoldRegion {
    /// 0-indexed, inclusive.
    pub start_line: usize,
    /// 0-indexed, inclusive.
    pub end_line: usize,
    pub is_folded: bool,
    pub kind: FoldKind,
    pub indent_level: usize,
}

impl FoldRegion {
    pub fn new(start_line: usize, end_line: usize, kind: FoldKind) -> Self {
        Self {
            start_line,
            end_line,
            is_folded: false,
            kind,
            indent_level: 0,
        }
    }

    pub fn contains_line(&self, line: usize) -> bool {
        line >= self.start_line && line <= self.end_line
    }

    /// `true` when folded and `line` is inside but not the first row.
    pub fn hides_line(&self, line: usize) -> bool {
        self.is_folded && line > self.start_line && line <= self.end_line
    }

    pub fn line_count(&self) -> usize {
        self.end_line.saturating_sub(self.start_line) + 1
    }

    pub fn hidden_line_count(&self) -> usize {
        if self.is_folded {
            self.end_line.saturating_sub(self.start_line)
        } else {
            0
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Reflect)]
#[reflect(Debug, PartialEq, Hash)]
pub enum FoldKind {
    Function,
    Class,
    Block,
    Imports,
    Comment,
    /// Manual fold marker (`#region`).
    Region,
    Literal,
    Other,
}

impl FoldKind {
    /// Gutter indicator character.
    pub fn indicator(&self) -> char {
        match self {
            FoldKind::Function => '\u{0192}',
            FoldKind::Class => '\u{25C6}',
            FoldKind::Comment => '/',
            _ => '\u{25B6}',
        }
    }
}

/// A range of lines that can fold, as a provider found it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Debug, PartialEq)]
pub struct FoldRange {
    /// 0-indexed; the line that stays visible when folded.
    pub start_line: usize,
    /// 0-indexed, inclusive.
    pub end_line: usize,
    pub kind: FoldKind,
}

/// What can fold in an editor (design D15): a provider's output, separate
/// from which regions are folded ([`FoldState`]). Built-in providers fill it
/// per [`crate::settings::Folding::strategy`] (tree-sitter for an editor
/// with a grammar, else indentation); with `FoldingStrategy::Provided` a
/// host or language-server adapter fills it. The editor merges each new
/// list into `FoldState`, keeping regions folded that still exist.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq, Deref, DerefMut, Reflect)]
#[reflect(Component, Debug, Default, PartialEq)]
pub struct FoldRanges(pub Vec<FoldRange>);

/// Per-editor fold-region state: the regions from [`FoldRanges`] and which
/// are folded. Folding commands change it; write `FoldRanges` to change
/// what can fold.
#[derive(Component, Clone, Debug, Default, Reflect)]
#[reflect(Component, Default, Debug)]
pub struct FoldState {
    /// Sorted by start line.
    pub regions: Vec<FoldRegion>,
    /// Whether ranges have been merged in yet (imports fold by default
    /// only the first time, `Folding::imports_by_default`).
    pub(crate) filled: bool,
}

impl FoldState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.regions.clear();
    }

    pub fn add_region(&mut self, region: FoldRegion) {
        let pos = self
            .regions
            .iter()
            .position(|r| r.start_line > region.start_line)
            .unwrap_or(self.regions.len());
        self.regions.insert(pos, region);
    }

    pub fn region_at_line(&self, line: usize) -> Option<&FoldRegion> {
        self.regions.iter().find(|r| r.start_line == line)
    }

    pub fn region_at_line_mut(&mut self, line: usize) -> Option<&mut FoldRegion> {
        self.regions.iter_mut().find(|r| r.start_line == line)
    }

    pub fn toggle_fold_at_line(&mut self, line: usize) -> bool {
        if let Some(region) = self.region_at_line_mut(line) {
            region.is_folded = !region.is_folded;
            true
        } else {
            false
        }
    }

    pub fn fold_at_line(&mut self, line: usize) -> bool {
        if let Some(region) = self.region_at_line_mut(line) {
            if !region.is_folded {
                region.is_folded = true;
                return true;
            }
        }
        false
    }

    pub fn unfold_at_line(&mut self, line: usize) -> bool {
        if let Some(region) = self.region_at_line_mut(line) {
            if region.is_folded {
                region.is_folded = false;
                return true;
            }
        }
        false
    }

    pub fn is_line_hidden(&self, line: usize) -> bool {
        self.regions.iter().any(|r| r.hides_line(line))
    }

    pub fn is_foldable_line(&self, line: usize) -> bool {
        self.regions.iter().any(|r| r.start_line == line)
    }

    pub fn is_folded_line(&self, line: usize) -> bool {
        self.regions
            .iter()
            .any(|r| r.start_line == line && r.is_folded)
    }

    pub fn fold_all(&mut self) {
        for region in &mut self.regions {
            region.is_folded = true;
        }
    }

    pub fn unfold_all(&mut self) {
        for region in &mut self.regions {
            region.is_folded = false;
        }
    }

    /// `level` 0 = top-level functions/classes.
    pub fn fold_level(&mut self, level: usize) {
        for region in &mut self.regions {
            if region.indent_level == level {
                region.is_folded = true;
            }
        }
    }

    pub fn total_hidden_lines(&self) -> usize {
        self.regions
            .iter()
            .filter(|r| r.is_folded)
            .map(|r| r.hidden_line_count())
            .sum()
    }

    pub fn innermost_region_containing(&self, line: usize) -> Option<&FoldRegion> {
        self.regions
            .iter()
            .filter(|r| r.contains_line(line))
            .max_by_key(|r| r.start_line) // The one starting latest is the innermost
    }

    pub fn reveal_line(&mut self, line: usize) {
        for region in &mut self.regions {
            if region.hides_line(line) {
                region.is_folded = false;
            }
        }
    }
}
