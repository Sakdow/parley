//! The glyph of the button that pauses Claude: two bars that become the arrow of the way back.

use super::{Bitmap, Drawn, Next, Now, ink, mix, smooth};

const SIDE: usize = 10;
/// The seconds from one form to the other.
const TURNS: f32 = 0.16;
/// The height of each column: two bars, then the arrow.
const COLUMNS: [[f32; 2]; SIDE] =
    [[0., 0.], [10., 10.], [10., 10.], [10., 8.], [0., 8.], [0., 6.], [10., 4.], [10., 4.], [0., 2.], [0., 0.]];

/// The fact is true when Claude is paused, so the glyph is the arrow.
pub struct Play {
    paused: bool,
    part: f32,
}

impl Drawn for Play {
    type Facts = bool;
    const ALWAYS: bool = true;

    fn new(paused: &bool) -> Self {
        Self { paused: *paused, part: f32::from(u8::from(*paused)) }
    }

    fn size(_: &bool) -> (usize, usize) {
        (SIDE, SIDE)
    }

    fn draw(&mut self, paused: &bool, now: &Now, out: &mut Bitmap) -> Next {
        // The time before the click does not count.
        let dt = if std::mem::replace(&mut self.paused, *paused) == *paused { now.dt } else { 0. };
        let goal = f32::from(u8::from(*paused));
        let step = if now.still { 1. } else { dt / TURNS };
        self.part = if self.part < goal { (self.part + step).min(goal) } else { (self.part - step).max(goal) };
        let (part, color) = (smooth(0., 1., self.part), ink(now.colors.text_soft));
        for (x, [bars, arrow]) in COLUMNS.into_iter().enumerate() {
            let half = (mix(bars, arrow, part) / 2.).round() as i32;
            out.fill(x as i32, SIDE as i32 / 2 - half, 1, half * 2, color, 1.);
        }
        if (self.part - goal).abs() > f32::EPSILON { Next::Frame } else { Next::Still }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Edition, Palette};

    fn picture(play: &mut Play, paused: bool, dt: f32) -> (Bitmap, Next) {
        let mut out = Bitmap::new(SIDE, SIDE);
        let colors = Palette::dark();
        let edition = Edition::Release;
        let now = Now { t: 0., dt, still: false, away: false, dark: true, colors, edition, mouse: None, hover: false };
        let next = play.draw(&paused, &now, &mut out);
        (out, next)
    }

    #[test]
    fn the_glyph_goes_from_the_bars_to_the_arrow_and_rests() {
        let mut play = Play::new(&false);
        let (bars, next) = picture(&mut play, false, 1.);
        assert_eq!((bars.opacity(1, 0), bars.opacity(4, 5), next), (1., 0., Next::Still));
        assert_eq!(picture(&mut play, true, 1.).1, Next::Frame, "the wait before the click does not count");
        let (arrow, next) = picture(&mut play, true, 1.);
        assert_eq!((arrow.opacity(4, 5), arrow.opacity(6, 0), next), (1., 0., Next::Still));
    }
}
