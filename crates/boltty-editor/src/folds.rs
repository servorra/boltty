//! Code folding as the editor keeps it: the file's fold ranges (from its syntax tree), which of them are folded, and
//! the counting between buffer lines and the lines drawn. Lines here count from 0; a range is `first..=last`, and
//! folding it hides `first + 1..=last` while `first` stays drawn.

use std::collections::BTreeSet;

/// The fold ranges of one file and which are folded.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Folding {
    /// Every range, as (first, last), sorted by first line and then last.
    ranges: Vec<(usize, usize)>,
    /// The first lines of the folded ranges; a folded line folds the innermost range starting on it.
    folded: BTreeSet<usize>,
}

impl Folding {
    /// The ranges, after a parse; a fold whose first line no longer starts a range is dropped.
    pub fn set_ranges(&mut self, mut ranges: Vec<(usize, usize)>) {
        ranges.sort_unstable();
        ranges.dedup();
        self.ranges = ranges;
        let starts: BTreeSet<usize> = self.ranges.iter().map(|r| r.0).collect();
        self.folded.retain(|first| starts.contains(first));
    }

    pub fn ranges(&self) -> &[(usize, usize)] {
        &self.ranges
    }

    /// The folded ranges, in line order.
    pub fn folded(&self) -> Vec<(usize, usize)> {
        self.folded.iter().filter_map(|&first| self.starting_at(first)).collect()
    }

    /// Whether a range starts on `line`, and whether it is folded.
    pub fn marker(&self, line: usize) -> Option<bool> {
        self.starting_at(line).map(|_| self.folded.contains(&line))
    }

    /// The innermost range that starts on `line`.
    fn starting_at(&self, line: usize) -> Option<(usize, usize)> {
        self.ranges.iter().filter(|r| r.0 == line).min_by_key(|r| r.1).copied()
    }

    /// The innermost range that starts on `line`, or else holds it.
    fn innermost(&self, line: usize) -> Option<(usize, usize)> {
        self.starting_at(line).or_else(|| {
            self.ranges.iter().filter(|r| r.0 < line && line <= r.1).min_by_key(|r| r.1 - r.0).copied()
        })
    }

    /// Folds the innermost range starting on or holding `line`; its first line, when one was folded.
    pub fn fold(&mut self, line: usize) -> Option<usize> {
        let (first, _) = self.innermost(line)?;
        self.folded.insert(first);
        Some(first)
    }

    /// Unfolds the folded range starting on `line`, or else the innermost folded one holding it. True when one opened.
    pub fn unfold(&mut self, line: usize) -> bool {
        if self.folded.remove(&line) {
            return true;
        }
        let holding = self.folded().into_iter().filter(|r| r.0 < line && line <= r.1).min_by_key(|r| r.1 - r.0);
        holding.is_some_and(|(first, _)| self.folded.remove(&first))
    }

    /// Folds or unfolds the range starting on `line` (a click on its marker).
    pub fn toggle(&mut self, line: usize) {
        if !self.folded.remove(&line) && self.starting_at(line).is_some() {
            self.folded.insert(line);
        }
    }

    pub fn fold_all(&mut self) {
        self.folded = self.ranges.iter().map(|r| r.0).collect();
    }

    pub fn unfold_all(&mut self) {
        self.folded.clear();
    }

    /// Opens every folded range that hides `line`. True when something opened.
    pub fn reveal(&mut self, line: usize) -> bool {
        let hiding: Vec<usize> = self.folded().into_iter().filter(|r| r.0 < line && line <= r.1).map(|r| r.0).collect();
        for first in &hiding {
            self.folded.remove(first);
        }
        !hiding.is_empty()
    }

    /// Whether `line` is hidden by a folded range.
    pub fn hidden(&self, line: usize) -> bool {
        self.folded().iter().any(|r| r.0 < line && line <= r.1)
    }

    /// The folded range drawn on `line` (its first line), if any.
    pub fn folded_at(&self, line: usize) -> Option<(usize, usize)> {
        self.folded.contains(&line).then(|| self.starting_at(line)).flatten()
    }

    /// The hidden lines before `line`, counted once however many folds hide them.
    fn hidden_before(&self, line: usize) -> usize {
        let mut count = 0;
        let mut covered = 0;
        for (first, last) in self.folded() {
            let from = (first + 1).max(covered);
            let to = last.min(line.saturating_sub(1));
            if to >= from && from < line {
                count += to - from + 1;
            }
            covered = covered.max(last + 1);
        }
        count
    }

    /// The drawn row a line has counting from the top of the file (hidden lines take none).
    pub fn visible_index(&self, line: usize) -> usize {
        line - self.hidden_before(line)
    }

    /// The line drawn at row `index` from the top of the file, among `count` lines.
    pub fn line_at(&self, index: usize, count: usize) -> usize {
        let mut line = index.min(count.saturating_sub(1));
        // Each step forward skips the hidden lines before it; a few passes settle it.
        while line + 1 < count && self.visible_index(line) < index {
            line += 1;
        }
        while self.hidden(line) && line + 1 < count {
            line += 1;
        }
        line
    }

    /// The nearest drawn line from `line` going `down` (or up), `line` itself when it is drawn.
    pub fn drawn_from(&self, line: usize, down: bool, count: usize) -> usize {
        let mut line = line;
        while self.hidden(line) {
            if down {
                if line + 1 >= count {
                    break;
                }
                line += 1;
            } else {
                if line == 0 {
                    break;
                }
                line -= 1;
            }
        }
        line
    }

    /// An edit replaced lines `start..=old_end` with `start..=new_end`: folds below move with their lines, a fold
    /// whose first line the edit touched is dropped (the planted `moved` false leaves them where they were).
    pub fn edited(&mut self, start: usize, old_end: usize, new_end: usize, moved: bool) {
        let delta = new_end as isize - old_end as isize;
        self.folded = std::mem::take(&mut self.folded)
            .into_iter()
            .filter(|first| !(start <= *first && *first <= old_end))
            .map(|first| if moved && first > old_end { (first as isize + delta) as usize } else { first })
            .collect();
        if moved {
            self.ranges = std::mem::take(&mut self.ranges)
                .into_iter()
                .filter(|r| !(start <= r.0 && r.0 <= old_end))
                .map(|(first, last)| {
                    let shift = |l: usize| if l > old_end { (l as isize + delta) as usize } else { l };
                    (shift(first), shift(last).max(shift(first)))
                })
                .collect();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// proj/src/lib.rs's ranges, lines from 0 (the plan's S6: 2-5, 7-9, 10-15, 11-14 from 1).
    fn lib() -> Folding {
        let mut f = Folding::default();
        f.set_ranges(vec![(1, 4), (6, 8), (9, 14), (10, 13)]);
        f
    }

    #[test]
    fn folding_hides_and_counts() {
        let mut f = lib();
        assert_eq!(f.fold(1), Some(1));
        assert!(f.hidden(2) && f.hidden(4) && !f.hidden(5) && !f.hidden(1));
        assert_eq!(f.visible_index(5), 2);
        assert_eq!(f.line_at(2, 16), 5);
        assert_eq!(f.drawn_from(2, true, 16), 5);
        assert_eq!(f.drawn_from(4, false, 16), 1);
        f.fold_all();
        assert_eq!(f.folded(), vec![(1, 4), (6, 8), (9, 14), (10, 13)]);
        // Drawn: 0, 1, 5, 6, 9, 15 (lines from 0).
        assert_eq!(f.visible_index(15), 5);
        assert!(f.reveal(11));
        assert_eq!(f.folded(), vec![(1, 4), (6, 8)]);
        f.unfold_all();
        assert!(f.folded().is_empty());
    }

    #[test]
    fn edits_move_and_drop_folds() {
        let mut f = lib();
        f.fold(1);
        // Enter at the end of line 0: lines 0..=0 become 0..=1.
        f.edited(0, 0, 1, true);
        assert_eq!(f.folded(), vec![(2, 5)]);
        // An edit on the fold's first line drops it.
        f.edited(2, 2, 2, true);
        assert!(f.folded().is_empty());
    }

    #[test]
    fn unfold_from_inside_and_toggle() {
        let mut f = lib();
        f.fold(11);
        assert_eq!(f.folded(), vec![(10, 13)]);
        assert!(f.unfold(12));
        f.toggle(9);
        assert_eq!(f.folded(), vec![(9, 14)]);
        f.toggle(9);
        assert!(f.folded().is_empty());
    }
}
