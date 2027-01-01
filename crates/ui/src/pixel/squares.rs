//! The tests of a run, one square for each. A run that just ended gives its colors one square after the other.

use super::{Bitmap, Drawn, Next, Now, ink};
use std::rc::Rc;

/// The side of a square and the place between two of them, for a run of few tests and for a run of many.
const FEW: (usize, usize) = (9, 2);
const MANY: (usize, usize) = (4, 1);
/// The squares of a line, and the lines of a run of many tests.
const LINE: usize = 30;
const SMALL_LINE: usize = 66;
const LINES: usize = 4;
/// The seconds until the last square has its color.
const COMES: f32 = 0.44;
const FLASH: f32 = 0.1;

#[derive(Debug, Clone, PartialEq)]
pub struct TestFacts {
    /// In the order of the run.
    pub passed: Rc<[bool]>,
    /// The run just ended.
    pub fresh: bool,
}

impl TestFacts {
    fn is_small(&self) -> bool {
        self.passed.len() > LINE
    }

    /// The tests that one square stands for. More than one only in a very long run.
    fn share(&self) -> usize {
        self.passed.len().div_ceil(SMALL_LINE * LINES).max(1)
    }

    fn squares(&self) -> usize {
        self.passed.len().div_ceil(self.share())
    }
}

pub struct TestSquares {
    fresh: bool,
}

impl Drawn for TestSquares {
    type Facts = TestFacts;

    fn new(facts: &TestFacts) -> Self {
        Self { fresh: facts.fresh }
    }

    fn size(facts: &TestFacts) -> (usize, usize) {
        let ((side, gap), line) = if facts.is_small() { (MANY, SMALL_LINE) } else { (FEW, LINE) };
        let count = facts.squares();
        let long = |count: usize| (count * (side + gap)).saturating_sub(gap).max(1);
        (long(count.min(line)), long(count.div_ceil(line)))
    }

    fn draw(&mut self, facts: &TestFacts, now: &Now, out: &mut Bitmap) -> Next {
        let ((side, gap), line) = if facts.is_small() { (MANY, SMALL_LINE) } else { (FEW, LINE) };
        let (c, count) = (now.colors, facts.squares());
        let t = if self.fresh && !now.still { now.t } else { f32::INFINITY };
        let step = COMES / count.max(1) as f32;
        for (at, tests) in facts.passed.chunks(facts.share()).enumerate() {
            let own = t - at as f32 * step;
            let color = match own {
                _ if own < 0. => c.line_strong,
                _ if own < step.max(0.03) => c.claude,
                _ if own < FLASH => c.text_strong,
                _ if tests.iter().all(|passed| *passed) => c.added,
                _ => c.removed,
            };
            let place = |at: usize| (at * (side + gap)) as i32;
            out.square(place(at % line), place(at / line), side as i32, ink(color), 1.);
        }
        if t < COMES + FLASH { Next::SMOOTH } else { Next::Still }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(passed: usize, failed: usize) -> TestFacts {
        TestFacts { passed: (0..passed + failed).map(|at| at < passed).collect(), fresh: false }
    }

    #[test]
    fn a_run_has_one_square_for_each_test_and_stays_in_its_line() {
        assert_eq!(TestSquares::size(&run(4, 0)), (42, 9));
        assert_eq!(run(200, 3).squares(), 203);
        for facts in [run(0, 0), run(30, 0), run(31, 0), run(5_000, 1)] {
            let (width, height) = TestSquares::size(&facts);
            assert!(width <= 330 && height <= 20, "{width} by {height}");
        }
    }
}
