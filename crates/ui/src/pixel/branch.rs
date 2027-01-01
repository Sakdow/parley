//! The branch of a pull request in the margin of its commits. At the merge its light goes down along it and joins the
//! base.

use super::{Bitmap, Drawn, Next, Now, ink, mix};

/// The width of the margin.
pub const BRANCH: usize = 26;
/// The seconds from the first commit to the base.
pub const JOINS: f32 = 0.6;
/// The middle of the branch, and the points that bend it to a row.
pub(super) const LINE: i32 = 5;
pub(super) const BEND: [(i32, i32); 5] = [(24, 0), (19, 0), (14, 1), (10, 4), (7, 8)];
pub(super) const APART: usize = 5;
/// An open branch goes on under its last commit and fades.
const TAIL: i32 = 22;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BranchFacts {
    pub commits: usize,
    /// The height of a row.
    pub row: usize,
    /// The row after the last commit is the base.
    pub merged: bool,
}

pub struct Branch {
    merged: bool,
    joined_at: f32,
}

impl Drawn for Branch {
    type Facts = BranchFacts;

    fn new(facts: &BranchFacts) -> Self {
        Self { merged: facts.merged, joined_at: f32::NEG_INFINITY }
    }

    fn size(facts: &BranchFacts) -> (usize, usize) {
        let rows = facts.commits + usize::from(facts.merged);
        (BRANCH, rows * facts.row + if facts.merged { 0 } else { TAIL as usize / 2 })
    }

    fn draw(&mut self, facts: &BranchFacts, now: &Now, out: &mut Bitmap) -> Next {
        if facts.merged != self.merged {
            self.merged = facts.merged;
            self.joined_at = if facts.merged { now.t } else { f32::NEG_INFINITY };
        }
        if facts.commits == 0 {
            return Next::Still;
        }
        let t = if now.still { f32::INFINITY } else { now.t - self.joined_at };
        let middle = |row: usize| (row * facts.row + facts.row / 2) as i32;
        let (top, last) = (middle(0), middle(facts.commits - 1));
        let end = if facts.merged { middle(facts.commits) } else { last + TAIL };
        let head = mix(top as f32, end as f32, (t / JOINS).min(1.));
        let (violet, strong) = (ink(now.colors.hues.violet), ink(now.colors.text_strong));
        let mut dot = |x: i32, y: i32, side: i32, light: f32| {
            let near = if t < JOINS { 1. - (y as f32 - head).abs() / 24. } else { 0. };
            let color = if near > 0.3 { strong } else { violet };
            out.square(x - side / 2, y - side / 2, side, color, light.max(near));
        };
        // The part that the light did not reach is still quiet.
        let quiet = |y: i32| if t < JOINS && y as f32 > head { 0.45 } else { 1. };
        for (x, down) in BEND {
            dot(x, top + down, 3, quiet(top));
            if facts.merged {
                dot(x, end - down, 3, quiet(end - down));
            }
        }
        let until = if facts.merged { end - 12 } else { end };
        for y in (top + 13..until).step_by(APART) {
            let fade = if facts.merged { 1. } else { ((end - y) as f32 / (TAIL - 4) as f32).min(1.) };
            dot(LINE, y, 3, quiet(y) * fade);
        }
        for row in 1..facts.commits {
            dot(LINE, middle(row), 7, 1.);
        }
        if t < JOINS { Next::SMOOTH } else { Next::Still }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Edition, Palette};

    fn now(t: f32) -> Now {
        Now {
            t,
            dt: 0.1,
            still: false,
            away: false,
            dark: true,
            colors: Palette::dark(),
            edition: Edition::Release,
            mouse: None,
            hover: false,
        }
    }

    #[test]
    fn only_a_merge_that_comes_on_the_page_moves() {
        let open = BranchFacts { commits: 3, row: 30, merged: false };
        let merged = BranchFacts { merged: true, ..open };
        let draw = |branch: &mut Branch, facts: &BranchFacts, t: f32| {
            let (width, height) = Branch::size(facts);
            branch.draw(facts, &now(t), &mut Bitmap::new(width, height))
        };
        assert_eq!(draw(&mut Branch::new(&merged), &merged, 0.), Next::Still);
        let mut branch = Branch::new(&open);
        assert_eq!(draw(&mut branch, &open, 4.), Next::Still);
        assert_eq!(draw(&mut branch, &merged, 5.), Next::SMOOTH);
        assert_eq!(draw(&mut branch, &merged, 5.1 + JOINS), Next::Still);
        assert_eq!(draw(&mut Branch::new(&open), &BranchFacts { commits: 0, ..open }, 0.), Next::Still);
    }
}
