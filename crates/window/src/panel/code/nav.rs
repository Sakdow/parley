//! Where the user was, as in a browser.

use super::tree::{Key, moved};
use protocol::RepoId;

#[derive(Debug, Clone, PartialEq)]
pub enum Spot {
    Diff(Option<Key>),
    /// The line and the column start at 1. `None` leaves the file where it was.
    File(Key, Option<(u32, u32)>),
    Folder(Key),
}

impl Spot {
    /// The same page, at any line.
    fn is_near(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Diff(None), Self::Diff(_)) | (Self::Diff(_), Self::Diff(None)) => true,
            (Self::File(a, Some((here, _))), Self::File(b, Some((there, _)))) => a == b && here.abs_diff(*there) < 10,
            (Self::File(a, _), Self::File(b, _)) => a == b,
            (a, b) => a == b,
        }
    }
}

/// More steps than a user goes back.
const MOST: usize = 100;

pub struct Nav {
    spots: Vec<Spot>,
    at: usize,
}

impl Nav {
    pub fn new(first: Spot) -> Self {
        Self { spots: vec![first], at: 0 }
    }

    /// Writes the place that the user leaves, with its line of now.
    pub fn leave(&mut self, now: Spot) {
        self.spots[self.at] = now;
    }

    pub fn go(&mut self, next: Spot) {
        self.spots.truncate(self.at + 1);
        if self.spots[self.at].is_near(&next) {
            if !matches!(next, Spot::File(_, None)) {
                self.spots[self.at] = next;
            }
            return;
        }
        self.spots.push(next);
        if self.spots.len() > MOST {
            self.spots.remove(0);
        }
        self.at = self.spots.len() - 1;
    }

    pub fn now(&self) -> &Spot {
        &self.spots[self.at]
    }

    /// The history follows a file or a folder that has a new name.
    pub fn rename(&mut self, repo: &RepoId, from: &str, to: &str) {
        for spot in &mut self.spots {
            let (Spot::File(key, _) | Spot::Folder(key) | Spot::Diff(Some(key))) = spot else { continue };
            if key.0 == *repo
                && let Some(path) = moved(&key.1, from, to)
            {
                key.1 = path;
            }
        }
    }

    pub fn can_step(&self, back: bool) -> bool {
        if back { self.at > 0 } else { self.at + 1 < self.spots.len() }
    }

    pub fn step(&mut self, back: bool) -> Option<Spot> {
        let next = if back { self.at.checked_sub(1)? } else { self.at + 1 };
        let spot = self.spots.get(next)?.clone();
        self.at = next;
        Some(spot)
    }

    /// The files, the last one first.
    pub fn files(&self) -> Vec<Key> {
        let mut files: Vec<Key> = Vec::new();
        let (past, next) = self.spots.split_at(self.at + 1);
        for spot in past.iter().rev().chain(next) {
            if let Spot::File(key, _) = spot
                && !files.contains(key)
            {
                files.push(key.clone());
            }
        }
        files
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, line: u32) -> Spot {
        Spot::File(("repo".into(), path.into()), Some((line, 1)))
    }

    #[test]
    fn goes_back_to_the_line_that_the_user_left() {
        let mut nav = Nav::new(Spot::Diff(None));
        nav.go(file("a.ts", 1));
        nav.leave(file("a.ts", 40));
        nav.go(file("b.ts", 7));
        assert_eq!(nav.step(true), Some(file("a.ts", 40)));
        assert_eq!(nav.step(true), Some(Spot::Diff(None)));
        assert_eq!(nav.step(true), None);
        assert_eq!(nav.step(false), Some(file("a.ts", 40)));
    }

    #[test]
    fn a_small_move_in_a_file_is_not_a_step() {
        let mut nav = Nav::new(file("a.ts", 1));
        nav.go(file("a.ts", 6));
        assert_eq!(nav.step(true), None);
        nav.go(file("a.ts", 90));
        assert_eq!(nav.step(true), Some(file("a.ts", 6)));
    }

    #[test]
    fn each_changed_file_is_a_step() {
        let diff = |path: &str| Spot::Diff(Some(("repo".into(), path.into())));
        let mut nav = Nav::new(Spot::Diff(None));
        nav.go(diff("a.ts"));
        nav.go(diff("b.ts"));
        nav.go(diff("b.ts"));
        assert_eq!(nav.step(true), Some(diff("a.ts")));
        assert_eq!(nav.step(true), None);
    }

    #[test]
    fn a_new_step_forgets_those_after_it() {
        let mut nav = Nav::new(file("a.ts", 1));
        nav.go(file("b.ts", 1));
        nav.step(true);
        nav.go(file("c.ts", 1));
        assert_eq!(nav.step(false), None);
        assert_eq!(nav.files(), vec![("repo".into(), "c.ts".into()), ("repo".into(), "a.ts".into())]);
    }
}
