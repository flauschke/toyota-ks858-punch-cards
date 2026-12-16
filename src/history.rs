//! Undo/redo of pattern changes, as full snapshots.

use crate::pattern::Pattern;

/// Most undo steps kept; older ones are dropped.
pub const HISTORY_LIMIT: usize = 200;

#[derive(Default)]
pub struct History {
    undo: Vec<Pattern>,
    redo: Vec<Pattern>,
}

impl History {
    /// Stores the state before a change. Clears the redo steps.
    pub fn record(&mut self, before: Pattern) {
        self.undo.push(before);
        if self.undo.len() > HISTORY_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// The state to restore, if any. `current` becomes a redo step.
    pub fn undo(&mut self, current: &Pattern) -> Option<Pattern> {
        let previous = self.undo.pop()?;
        self.redo.push(current.clone());
        Some(previous)
    }

    /// The state to restore, if any. `current` becomes an undo step.
    pub fn redo(&mut self, current: &Pattern) -> Option<Pattern> {
        let next = self.redo.pop()?;
        self.undo.push(current.clone());
        Some(next)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_redo_sequence() {
        let a = Pattern::new(12);
        let mut b = a.clone();
        b.set(0, 0, true);
        let mut h = History::default();
        h.record(a.clone());
        assert_eq!(h.undo(&b), Some(a.clone()));
        assert_eq!(h.redo(&a), Some(b.clone()));
        assert_eq!(h.redo(&b), None);
    }

    #[test]
    fn new_record_clears_redo() {
        let a = Pattern::new(12);
        let mut h = History::default();
        h.record(a.clone());
        h.undo(&a);
        assert!(h.can_redo());
        h.record(a.clone());
        assert!(!h.can_redo());
    }

    #[test]
    fn limit_drops_oldest() {
        let mut h = History::default();
        for _ in 0..(HISTORY_LIMIT + 10) {
            h.record(Pattern::new(12));
        }
        let p = Pattern::new(12);
        let mut n = 0;
        while h.undo(&p).is_some() {
            n += 1;
        }
        assert_eq!(n, HISTORY_LIMIT);
    }
}
