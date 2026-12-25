//! Sparse positions for view state that follows logical lines through edits.

use super::{Lines, Pt};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Anchor {
    id: u64,
    line: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Anchors {
    next_id: u64,
    anchors: Vec<Anchor>,
}

impl Anchors {
    pub(crate) fn track(&mut self, line: usize) {
        self.anchors.push(Anchor {
            id: self.next_id,
            line,
        });
        self.next_id += 1;
    }

    pub(crate) fn retain(&mut self, keep: impl FnMut(usize) -> bool) {
        let mut keep = keep;
        self.anchors.retain(|anchor| keep(anchor.line));
    }

    pub(crate) fn lines(&self) -> impl Iterator<Item = usize> + '_ {
        self.anchors.iter().map(|anchor| anchor.line)
    }

    pub(super) fn snapshot(&self) -> Vec<Anchor> {
        self.anchors.clone()
    }

    pub(super) fn restore(&mut self, snapshot: &[Anchor], before: &Lines, after: &Lines) {
        self.anchors.retain_mut(|anchor| {
            if let Ok(index) = snapshot.binary_search_by_key(&anchor.id, |old| old.id) {
                anchor.line = snapshot[index].line;
                return true;
            }
            // A fold opened after the undo snapshot can follow a shared row.
            let Some(text) = before.get(anchor.line) else {
                return false;
            };
            if after
                .get(anchor.line)
                .is_some_and(|row| super::Row::ptr_eq(row, text))
            {
                return true;
            }
            let mut matches = after
                .iter()
                .enumerate()
                .filter(|(_, row)| super::Row::ptr_eq(row, text));
            if let (Some((line, _)), None) = (matches.next(), matches.next()) {
                anchor.line = line;
                return true;
            }
            false
        });
    }

    pub(super) fn splice(&mut self, removed: Range<usize>, added: usize) {
        self.anchors.retain_mut(|anchor| {
            if anchor.line >= removed.end {
                anchor.line = anchor.line - removed.len() + added;
            } else if removed.contains(&anchor.line) {
                return false;
            }
            true
        });
    }

    pub(super) fn replace(&mut self, range: &Range<Pt>, new_breaks: usize) {
        let (start, end) = (range.start, range.end);
        let old_breaks = end.line - start.line;
        if old_breaks == 0 && new_breaks == 0 {
            return;
        }
        self.anchors.retain_mut(|anchor| {
            if anchor.line > end.line {
                anchor.line = anchor.line - old_breaks + new_breaks;
            } else if anchor.line == start.line && start.col > 0 {
                return true;
            } else if anchor.line == end.line && (end.col == 0 || start.line == end.line) {
                anchor.line = start.line + new_breaks;
            } else if anchor.line >= start.line {
                return false;
            }
            true
        });
    }

    pub(super) fn move_line(&mut self, from: usize, to: usize) {
        for anchor in &mut self.anchors {
            if anchor.line == from {
                anchor.line = to;
            } else if from < anchor.line && anchor.line <= to {
                anchor.line -= 1;
            } else if to <= anchor.line && anchor.line < from {
                anchor.line += 1;
            }
        }
    }
}
