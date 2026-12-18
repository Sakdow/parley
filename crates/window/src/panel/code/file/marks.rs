//! What a line shows beside its number: a test, a breakpoint, or the place where a program stopped.

use crate::{client::Ask as _, panel::code::debug};
use gpui_kit::component::input::{LineDecoration, LineDecorationProvider};
use protocol::{RepoId, TestCase, TestState};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    ops::Range,
};
use ui::prelude::*;

pub struct Marks {
    repo: RepoId,
    path: String,
    /// The line of each test in the file that the engine read, and its line now.
    tests: RefCell<Vec<(u32, u32)>>,
    breakpoints: RefCell<BTreeSet<u32>>,
    stopped: Cell<Option<u32>>,
}

impl Marks {
    pub fn new(repo: RepoId, path: String) -> Self {
        Self { repo, path, tests: RefCell::default(), breakpoints: RefCell::default(), stopped: Cell::new(None) }
    }

    pub fn set_tests(&self, tests: &[TestCase]) {
        self.tests.replace(tests.iter().map(|test| (test.line, test.line)).collect());
    }

    /// Reads the breakpoints and the debugger again.
    pub fn refresh(&self, cx: &App) {
        let lines = debug::Breakpoints::lines(&self.repo, &self.path, cx);
        self.breakpoints.replace(lines.cloned().unwrap_or_default());
        self.stopped.set(debug::stopped_at(&self.repo, &self.path, cx));
    }

    /// The line where a program stopped.
    pub fn stopped(&self) -> Option<u32> {
        self.stopped.get()
    }

    pub fn shift(&self, from: u32, by: i64) {
        for (_, line) in self.tests.borrow_mut().iter_mut().filter(|(_, line)| *line > from) {
            *line = (i64::from(*line) + by).max(i64::from(from)) as u32;
        }
    }

    /// The test of a line, as a position in the list of the engine.
    pub fn test_at(&self, line: u32) -> Option<usize> {
        self.tests.borrow().iter().position(|(_, now)| *now == line)
    }

    /// The last test that starts at this line or above it.
    pub fn test_around(&self, line: u32) -> Option<usize> {
        self.tests.borrow().iter().rposition(|(_, now)| *now <= line)
    }

    fn test(&self, line: u32, cx: &App) -> Option<(Icon, Hsla)> {
        let c = cx.colors();
        let known = self.tests.borrow().iter().find(|(_, now)| *now == line)?.0;
        Some(match cx.live().tests.get(&(self.repo.clone(), self.path.clone(), known)) {
            None => (Icon::Play, c.text_faint),
            Some(TestState::Running) => (Icon::Spinner, c.text_soft),
            Some(TestState::Passed { .. }) => (Icon::Check, c.added),
            Some(TestState::Failed { .. }) => (Icon::Close, c.removed),
        })
    }
}

impl LineDecorationProvider for Marks {
    fn line_decorations(&self, rows: Range<usize>, cx: &App) -> Vec<LineDecoration> {
        let c = cx.colors();
        let breakpoints = self.breakpoints.borrow();
        let mark = |row: usize| {
            let line = row as u32 + 1;
            let decoration = LineDecoration::new(row);
            if self.stopped.get() == Some(line) {
                return Some(decoration.with_gutter_icon(Icon::ChevronRight.path(), c.link));
            }
            if breakpoints.contains(&line) {
                return Some(decoration.with_gutter_icon(Icon::Breakpoint.path(), c.removed));
            }
            let (icon, color) = self.test(line, cx)?;
            Some(decoration.with_gutter_icon(icon.path(), color))
        };
        rows.filter_map(mark).collect()
    }

    /// The column takes space only in a file that has something to show.
    fn has_gutter_icons(&self) -> bool {
        self.stopped.get().is_some() || !self.tests.borrow().is_empty() || !self.breakpoints.borrow().is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test(line: u32) -> TestCase {
        TestCase { name: "one".into(), path: "a.test.ts".into(), line, command: Vec::new(), cwd: ".".into() }
    }

    #[test]
    fn a_test_follows_its_line() {
        let marks = Marks::new("r".into(), "a.test.ts".into());
        marks.set_tests(&[test(3), test(8)]);
        marks.shift(5, 2);
        assert_eq!((marks.test_at(3), marks.test_at(8), marks.test_at(10)), (Some(0), None, Some(1)));
        assert_eq!((marks.test_around(2), marks.test_around(9), marks.test_around(40)), (None, Some(0), Some(1)));
        marks.shift(4, -5);
        assert_eq!(marks.test_at(5), Some(1));
    }
}
