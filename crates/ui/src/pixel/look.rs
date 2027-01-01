//! A small picture of the app, for the choice of the theme.

use super::{Bitmap, Drawn, Ink, Next, Now, blend, coarse, ink};
use crate::Palette;

const WIDE: usize = 88;
const HIGH: usize = 56;
/// The banner in the picture: a night, or a sky by day, and what swims in it.
const NIGHT: (Ink, Ink) = ([0, 0, 0], [0xe0, 0xa4, 0x58]);
const DAY: (Ink, Ink) = ([0xcf, 0xdc, 0xec], [0xb4, 0x55, 0x1c]);
const FISH: [(i32, i32); 14] = [
    (14, 12),
    (16, 10),
    (18, 10),
    (20, 10),
    (16, 12),
    (18, 12),
    (20, 12),
    (22, 12),
    (16, 14),
    (18, 14),
    (20, 14),
    (12, 16),
    (22, 8),
    (10, 16),
];
/// The rows of the sidebar and the lines of the page: from the top, their length.
const ROWS: [(i32, i32); 4] = [(26, 14), (32, 10), (38, 16), (44, 12)];
const LINES: [(i32, i32); 4] = [(24, 46), (30, 38), (36, 44), (46, 30)];

/// The light of the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lit {
    Dark,
    Light,
    /// Dark at the left, light at the right.
    System,
}

pub struct Miniature;

impl Drawn for Miniature {
    type Facts = Lit;

    fn new(_: &Lit) -> Self {
        Self
    }

    fn size(_: &Lit) -> (usize, usize) {
        (WIDE, HIGH)
    }

    fn draw(&mut self, lit: &Lit, _: &Now, out: &mut Bitmap) -> Next {
        app(&Palette::dark(), NIGHT, out);
        if *lit != Lit::Dark {
            let mut day = Bitmap::new(WIDE, HIGH);
            app(&Palette::light(), DAY, &mut day);
            let points = out.data_mut().as_chunks_mut::<4>().0.iter_mut().zip(day.data().as_chunks::<4>().0);
            for (at, (point, day)) in points.enumerate() {
                let (x, y) = ((at % WIDE) as i32, (at / WIDE) as i32);
                if *lit == Lit::Light || by_day(x, y) {
                    *point = *day;
                }
            }
        }
        Next::Still
    }
}

/// The day takes the picture along a slope, and the points mix there.
fn by_day(x: i32, y: i32) -> bool {
    (x as f32 + y as f32 * 0.9 - 69.) / 16. + 0.5 > coarse(x / 2, y / 2)
}

fn app(colors: &Palette, (sky, fish): (Ink, Ink), out: &mut Bitmap) {
    let (pane, text) = (ink(colors.pane), ink(colors.text));
    let line = blend(pane, text, 0.32);
    out.fill(0, 0, WIDE as i32, HIGH as i32, ink(colors.window), 1.);
    out.fill(26, 8, 62, 48, pane, 1.);
    out.fill(0, 8, 26, 12, sky, 1.);
    out.fill(4, 2, 6, 4, text, 1.);
    out.fill(32, 14, 22, 4, text, 1.);
    FISH.into_iter().for_each(|(x, y)| out.square(x, y, 2, fish, 1.));
    ROWS.into_iter().for_each(|(y, width)| out.fill(4, y, width, 2, line, 1.));
    LINES.into_iter().for_each(|(y, width)| out.fill(32, y, width, 2, line, 1.));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_picture_goes_from_the_dark_one_to_the_light_one() {
        assert!(!by_day(0, 0) && by_day(87, 55));
        assert!((0..HIGH as i32).all(|y| (0..60).any(|x| !by_day(x, y))), "each line starts dark");
    }
}
