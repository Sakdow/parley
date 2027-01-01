//! The small creature of an error, made from its title: the same title always gives the same one. It walks while Claude
//! corrects the error, and it bursts when the correction is in.

use super::{Bitmap, Drawn, Next, Now, hash, ink, toss};
use crate::motion::ease_out;
use gpui_kit::{App, SharedString, Window};
use std::time::Duration;

const WIDE: i32 = 9;
const HIGH: i32 = 8;
/// How often a cell is lit, from the side to the middle. The other half is its mirror.
const BODY: [[f32; 5]; HIGH as usize] = [
    [0., 0.5, 0., 0.45, 0.],
    [0.1, 0.3, 0.7, 0.8, 0.9],
    [0.3, 0.75, 1., 1., 1.],
    [0.5, 1., 0., 1., 1.],
    [0.75, 1., 1., 1., 1.],
    [0.6, 0.55, 1., 0.8, 1.],
    [0.35, 0.6, 0.6, 0.45, 0.35],
    [0.5, 0.45, 0.3, 0.5, 0.],
];
/// The first row of the legs.
const LEGS: i32 = 6;
const STEP: Duration = Duration::from_millis(250);
/// The seconds that the cells of a large one take to come.
const BUILDS: f32 = 0.4;
const BURSTS: f32 = 0.56;
/// The place stays empty for a moment after the burst.
const GONE: f32 = 0.7;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CreatureMood {
    /// Nobody works on the error.
    #[default]
    Waits,
    /// A correction waits for the user.
    Asks,
    /// Claude works on it.
    Works,
    /// The error is over.
    Closed,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CreatureFacts {
    pub title: SharedString,
    pub mood: CreatureMood,
    /// Over the open error, not in the list.
    pub large: bool,
}

impl CreatureFacts {
    /// The side of a cell and the side of its square.
    fn cell(&self) -> (i32, i32) {
        if self.large { (5, 3) } else { (3, 2) }
    }

    /// The points over the first row, so that a small one can hop.
    fn top(&self) -> i32 {
        if self.large { 0 } else { 2 }
    }
}

/// The cells of the creature, line after line. On a step its legs change.
fn cells(title: &str, is_step: bool) -> impl Iterator<Item = (i32, i32)> {
    let seed = title.chars().fold(7_u32, |seed, letter| (seed ^ letter as u32).wrapping_mul(0x0100_0193));
    let (across, down) = ((seed % 9973) as i32, ((seed >> 9) % 7919) as i32);
    let is_on = move |x: i32, y: i32| hash(x + across, y + down) < BODY[y as usize][x as usize];
    let half = move |x: i32| if x > 4 { WIDE - 1 - x } else { x };
    (0..HIGH).flat_map(move |y| (0..WIDE).map(move |x| (x, y))).filter(move |(x, y)| {
        let x = half(*x);
        is_on(if is_step && *y >= LEGS { (x + 1) % 5 } else { x }, *y)
    })
}

/// How far a cell is from its place, in cells, and how much of it is left. `part` goes from 0 to 1.
fn thrown((x, y): (i32, i32), part: f32) -> (f32, f32, f32) {
    let own = x + y * WIDE;
    let away = |at: i32, middle: f32, key| at as f32 - middle + (hash(own, key) - 0.5) * 1.5;
    let (dx, dy) = (away(x, 4., 1), away(y, 4.4, 2));
    let far = (1. + hash(own, 5) * 1.3) * ease_out(part);
    (dx * far * 1.15, dy * far + part * part * 5., 1. - part.powf(1.6))
}

pub struct Creature {
    title: SharedString,
    mood: CreatureMood,
    /// When it came or changed. A page that opens shows it complete.
    came: f32,
}

impl Drawn for Creature {
    type Facts = CreatureFacts;
    const ALWAYS: bool = true;

    fn new(facts: &CreatureFacts) -> Self {
        Self { title: facts.title.clone(), mood: facts.mood, came: -BUILDS }
    }

    fn size(facts: &CreatureFacts) -> (usize, usize) {
        let (cell, _) = facts.cell();
        ((WIDE * cell) as usize, (HIGH * cell + facts.top() + i32::from(!facts.large)) as usize)
    }

    fn draw(&mut self, facts: &CreatureFacts, now: &Now, out: &mut Bitmap) -> Next {
        if self.title != facts.title {
            (self.title, self.mood, self.came) = (facts.title.clone(), facts.mood, now.t);
        } else if self.mood != facts.mood {
            if facts.mood == CreatureMood::Closed {
                self.came = now.t + GONE;
            }
            self.mood = facts.mood;
        }
        let ((cell, dot), c) = (facts.cell(), now.colors);
        let build = if now.still { 1. } else { ((now.t - self.came) / BUILDS).min(1.) };
        let (color, light) = match facts.mood {
            CreatureMood::Waits => (c.text_soft, 1.),
            CreatureMood::Asks => (c.signal, 1.),
            CreatureMood::Works => (c.claude, 1.),
            CreatureMood::Closed => (c.text_faint, 0.45),
        };
        let works = facts.mood == CreatureMood::Works && !now.still;
        let is_step = works && (now.t / STEP.as_secs_f32()) as i32 % 2 == 1;
        let hop = i32::from(is_step && !facts.large);
        for (x, y) in cells(&facts.title, is_step) {
            let part = (build * 1.6 - hash(x + y * WIDE, 3) * 0.6).clamp(0., 1.);
            if part > 0. {
                out.square(x * cell, facts.top() - hop + y * cell, dot, ink(color), light * part);
            }
        }
        match (build < 1., works) {
            (true, _) => Next::SMOOTH,
            (_, true) => Next::After(STEP),
            _ => Next::Still,
        }
    }
}

/// The creature that is drawn at `at` flies apart. `done` runs when nothing is left of it.
pub fn burst(
    facts: &CreatureFacts,
    at: (f32, f32),
    done: impl FnOnce(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let ((cell, dot), top) = (facts.cell(), facts.top() as f32);
    let body: Vec<_> = cells(&facts.title, false).collect();
    let draw = move |painter: &mut super::Painter, _: f32, part: f32| {
        let colors = painter.colors();
        let color = if part < 0.1 { colors.text_strong } else { colors.added };
        for (x, y) in &body {
            let (dx, dy, left) = thrown((*x, *y), part);
            let place = |at: i32, by: f32| (at as f32 + by) * cell as f32;
            painter.square(at.0 + place(*x, dx), at.1 + top + place(*y, dy), dot as f32, color, left);
        }
    };
    toss(BURSTS, draw, done, window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_always_gives_the_same_creature_and_it_is_even() {
        let one: Vec<_> = cells("The measure took too long", false).collect();
        assert_eq!(one, cells("The measure took too long", false).collect::<Vec<_>>());
        assert_ne!(one, cells("The store is full", false).collect::<Vec<_>>());
        assert!(one.iter().all(|(x, y)| one.contains(&(WIDE - 1 - x, *y))));
        for title in ["", "x", "A very long title ".repeat(40).as_str()] {
            assert!(cells(title, true).count() > 20, "{title:?} has a body");
        }
    }

    #[test]
    fn a_burst_starts_at_the_place_of_the_cell_and_ends_with_nothing() {
        assert_eq!(thrown((2, 3), 0.), (0., 0., 1.));
        let (_, _, left) = thrown((2, 3), 1.);
        assert!(left.abs() < 0.001);
    }
}
