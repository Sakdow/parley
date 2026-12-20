//! The texts of a thread that the mouse can select. Each one holds a parser, a list and a task, so a thread keeps only
//! those near the turn that the log draws, and parses again a text that comes back on the screen.

use std::{collections::HashMap, hash::Hash};

/// The texts that a thread keeps before it drops those of the far turns.
const KEEP: usize = 200;
/// The turns before and after the drawn one whose texts stay. A window shows fewer turns than this.
const NEAR: u32 = 20;

pub(super) struct Texts<K, V> {
    kept: HashMap<K, (u32, V)>,
}

impl<K, V> Default for Texts<K, V> {
    fn default() -> Self {
        Self { kept: HashMap::new() }
    }
}

impl<K: Eq + Hash, V: Clone> Texts<K, V> {
    pub(super) fn get(&self, key: &K) -> Option<&V> {
        self.kept.get(key).map(|(_, text)| text)
    }

    /// The text of `key` in the turn `turn`. `make` gives it when the thread does not keep it.
    pub(super) fn take(&mut self, key: K, turn: u32, make: impl FnOnce() -> V) -> V {
        if !self.kept.contains_key(&key) {
            self.forget_far(turn);
        }
        self.kept.entry(key).or_insert_with(|| (turn, make())).1.clone()
    }

    /// Keeps a text that exists already, unless the thread has one for `key`.
    pub(super) fn keep(&mut self, key: K, turn: u32, text: V) {
        if !self.kept.contains_key(&key) {
            self.forget_far(turn);
        }
        self.kept.entry(key).or_insert((turn, text));
    }

    fn forget_far(&mut self, turn: u32) {
        if self.kept.len() >= KEEP {
            self.kept.retain(|_, (at, _)| at.abs_diff(turn) <= NEAR);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_made_once_while_it_is_kept() {
        let mut texts = Texts::default();
        assert_eq!(texts.take("a", 3, || "made"), "made");
        assert_eq!(texts.take("a", 3, || "again"), "made");
        texts.keep("a", 3, "other");
        assert_eq!(texts.get(&"a"), Some(&"made"));
    }

    #[test]
    fn the_texts_of_far_turns_go_when_the_thread_keeps_too_many() {
        let mut texts = Texts::default();
        for turn in 0..KEEP as u32 {
            texts.take(turn, turn, || turn);
        }
        assert_eq!(texts.kept.len(), KEEP, "nothing goes below the limit");
        let last = KEEP as u32 + 5;
        texts.take(last, last, || last);
        assert_eq!(texts.kept.len(), NEAR as usize - 4, "only the turns near the new one stay, and the new one");
        assert!(texts.get(&(last - NEAR)).is_some() && texts.get(&(last - NEAR - 1)).is_none());
    }
}
