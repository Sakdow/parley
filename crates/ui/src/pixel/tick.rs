//! The box of a todo. It fills with points from its bottom left corner, then the check opens in it.

use super::{Bitmap, Drawn, Next, Now, coarse, ink};

const SIDE: i32 = 8;
/// The points of one cell of the drawing.
const CELL: i32 = 2;
/// The seconds that the box takes to fill, and to empty.
const FILL: f32 = 0.26;
const EMPTY: f32 = 0.16;
/// The cells of the check, in the order that a hand draws them.
const CHECK: [(i32, i32); 5] = [(2, 4), (3, 5), (4, 4), (5, 3), (5, 2)];

/// The drawing. The fact says if the todo is done.
pub struct Tick {
    done: bool,
    /// 0 is empty and 1 is full.
    part: f32,
}

fn is_corner(x: i32, y: i32) -> bool {
    [0, SIDE - 1].contains(&x) && [0, SIDE - 1].contains(&y)
}

/// The points reached this cell.
fn is_full(x: i32, y: i32, part: f32) -> bool {
    let far = (x + SIDE - 1 - y) as f32 / 14.;
    part >= 1. || (part * 1.7 - far * 0.7).clamp(0., 1.) > coarse(x, y) * 0.96
}

/// The cells of the check that show.
fn checked(part: f32) -> usize {
    (((part - 0.55) / 0.45).clamp(0., 1.) * CHECK.len() as f32).round() as usize
}

impl Drawn for Tick {
    type Facts = bool;

    fn new(done: &bool) -> Self {
        Self { done: *done, part: f32::from(u8::from(*done)) }
    }

    fn size(_: &bool) -> (usize, usize) {
        ((SIDE * CELL) as usize, (SIDE * CELL) as usize)
    }

    fn draw(&mut self, done: &bool, now: &Now, out: &mut Bitmap) -> Next {
        // The time before the click is not a part of the motion.
        let dt = if std::mem::replace(&mut self.done, *done) == *done { now.dt } else { 0. };
        self.part = match (now.still, *done) {
            (true, done) => f32::from(u8::from(done)),
            (false, true) => (self.part + dt / FILL).min(1.),
            (false, false) => (self.part - dt / EMPTY).max(0.),
        };
        let (rim, full) = (ink(now.colors.text_faint), ink(now.colors.text_soft));
        let check = CHECK.get(..checked(self.part)).unwrap_or(&CHECK);
        for (y, x) in (0..SIDE).flat_map(|y| (0..SIDE).map(move |x| (y, x))) {
            let on_rim = [0, SIDE - 1].contains(&x) || [0, SIDE - 1].contains(&y);
            if is_corner(x, y) || check.contains(&(x, y)) {
                continue;
            }
            if is_full(x, y, self.part) {
                out.square(x * CELL, y * CELL, CELL, full, 1.);
            } else if on_rim {
                out.square(x * CELL, y * CELL, CELL, rim, 0.75);
            }
        }
        let ends = if *done { self.part >= 1. } else { self.part <= 0. };
        if ends { Next::Still } else { Next::Frame }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_box_fills_to_its_end() {
        let full = |part: f32| (0..SIDE * SIDE).filter(|at| is_full(at % SIDE, at / SIDE, part)).count();
        assert_eq!((full(0.), full(1.)), (0, 64));
        assert!(full(0.3) < full(0.6), "the points come one after the other");
        let near = |x: i32, y: i32| x + SIDE - 1 - y < SIDE - 1;
        let half = |is_near: bool| {
            let cells = (0..SIDE * SIDE).map(|at| (at % SIDE, at / SIDE));
            cells.filter(|(x, y)| near(*x, *y) == is_near && is_full(*x, *y, 0.3)).count()
        };
        assert!(half(true) > half(false), "from the bottom left corner");
        assert_eq!((checked(0.), checked(0.5), checked(1.)), (0, 0, CHECK.len()));
    }
}
