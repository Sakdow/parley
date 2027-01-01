//! The minute that is not over: a bar that goes up and down while its agent works.

use super::{Bitmap, Drawn, Next, Now, ink};
use gpui_kit::Hsla;
use std::time::Duration;

const WIDE: i32 = 4;
const HIGH: i32 = 16;
/// The heights that the bar takes, one after the other.
const HEIGHTS: [i32; 6] = [6, 8, 12, 16, 12, 8];
const EACH: Duration = Duration::from_millis(120);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BeatFacts {
    pub color: Hsla,
}

pub struct Beat;

impl Drawn for Beat {
    type Facts = BeatFacts;
    const ALWAYS: bool = true;

    fn new(_: &BeatFacts) -> Self {
        Self
    }

    fn size(_: &BeatFacts) -> (usize, usize) {
        (WIDE as usize, HIGH as usize)
    }

    fn draw(&mut self, facts: &BeatFacts, now: &Now, out: &mut Bitmap) -> Next {
        let step = if now.still { 2 } else { (now.t / EACH.as_secs_f32()) as usize % HEIGHTS.len() };
        let high = HEIGHTS[step];
        out.fill(0, HIGH - high, WIDE, high, ink(facts.color), 1.);
        if now.still { Next::Still } else { Next::After(EACH) }
    }
}
