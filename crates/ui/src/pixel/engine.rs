//! The sign of the engine: a small ring of squares. A light turns in it while the engine starts again.

use super::{Bitmap, Drawn, Next, Now, ink};
use gpui_kit::Hsla;
use std::time::Duration;

/// The squares in the order of the light, on a grid of 6 by 4.
const RING: [(i32, i32); 8] = [(2, 0), (3, 0), (4, 1), (4, 2), (3, 3), (2, 3), (1, 2), (1, 1)];
const TAIL: [f32; 8] = [1., 0.7, 0.45, 0.25, 0.2, 0.2, 0.2, 0.2];
const CELL: i32 = 3;
const STEP: Duration = Duration::from_millis(140);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EngineFacts {
    pub color: Hsla,
    pub turns: bool,
}

pub struct EngineRing;

impl Drawn for EngineRing {
    type Facts = EngineFacts;
    const ALWAYS: bool = true;

    fn new(_: &EngineFacts) -> Self {
        Self
    }

    fn size(_: &EngineFacts) -> (usize, usize) {
        (16, 16)
    }

    fn draw(&mut self, facts: &EngineFacts, now: &Now, out: &mut Bitmap) -> Next {
        let turns = facts.turns && !now.still;
        let head = (now.t / STEP.as_secs_f32()) as usize;
        for (at, (x, y)) in RING.into_iter().enumerate() {
            let light = if turns { TAIL[(head + RING.len() - at % RING.len()) % RING.len()] } else { 1. };
            out.square(x * CELL - 1, y * CELL + 2, CELL, ink(facts.color), light);
        }
        if turns { Next::After(STEP) } else { Next::Still }
    }
}
