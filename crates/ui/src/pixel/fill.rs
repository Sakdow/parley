//! The owl while a new version of the app comes. It is empty, then points fill it as the download goes. A line of light
//! reads it while the archive is checked, and its two voices come back from its feet while the version is installed.

use super::{
    Bitmap, Drawn, Next, Now, coarse, hash, ink, mix,
    owl::{HIGH, Part, Shape, WIDE, cells, voices},
};

/// The seconds that the line of light takes to read the owl, and that the voices take to come back. The window shows a
/// step for at least this time.
pub const READS: f32 = 0.8;
pub const COLORS: f32 = 1.;
/// The points that fall while the download runs.
const FALLING: i32 = 7;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FillStep {
    /// The part of the download that is here, from 0 to 1.
    Fills(f32),
    Reads,
    Colors,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FillFacts {
    pub shape: Shape,
    pub step: FillStep,
}

pub struct Filling {
    part: f32,
    step: FillStep,
    since: f32,
}

impl Drawn for Filling {
    type Facts = FillFacts;
    const ALWAYS: bool = true;

    fn new(facts: &FillFacts) -> Self {
        Self { part: 0., step: facts.step, since: 0. }
    }

    fn size(facts: &FillFacts) -> (usize, usize) {
        facts.shape.size()
    }

    fn draw(&mut self, facts: &FillFacts, now: &Now, out: &mut Bitmap) -> Next {
        if std::mem::discriminant(&self.step) != std::mem::discriminant(&facts.step) {
            self.since = now.t;
        }
        self.step = facts.step;
        let goal = if let FillStep::Fills(part) = facts.step { part.clamp(0., 1.) } else { 1. };
        // The parts of a download come a few times a second, and the points rise between two of them.
        self.part = if now.still { goal } else { mix(self.part, goal, 1. - 0.88_f32.powf(now.dt * 60.)) };
        let (cell, dot, high) = (facts.shape.cell, facts.shape.dot, HIGH as f32);
        let line = high * (1. - self.part);
        let gone = now.t - self.since;
        let (scan, front) = match facts.step {
            FillStep::Reads if !now.still => (Some(gone / READS % 1. * (high + 3.) - 1.), None),
            FillStep::Colors if !now.still => (None, Some(gone / COLORS * (WIDE as f32 + 2.))),
            FillStep::Colors => (None, Some(f32::MAX)),
            _ => (None, None),
        };
        let wave = front.map(|front| front % (WIDE as f32 + 8.));
        let (empty, full, bright) = (ink(now.colors.text_soft), ink(now.colors.text), ink(now.colors.text_strong));
        let voices = voices(now);
        for one in cells() {
            let (x, y) = (one.x as f32, one.y as f32);
            let is_here = self.part * (high + 1.5) > high - y + coarse(one.x, one.y) * 1.5 - 0.5;
            if !is_here {
                out.square(one.x * cell, one.y * cell, dot, empty, 0.34);
                continue;
            }
            let far = (x - WIDE as f32 / 2.).hypot(y - high * 0.8);
            let is_read = scan.is_some_and(|scan| (scan - y).abs() < 0.8);
            let is_wave = wave.is_some_and(|wave| wave > 0. && (wave - far).abs() < 1.4);
            let rest = if one.part == Part::Far { 0.6 } else { 1. };
            let (color, light) = match () {
                () if is_read || is_wave => (bright, 1.),
                () if front.is_some_and(|front| far < front) => (voices[usize::from(one.claude)], rest),
                () => (full, 0.8),
            };
            let (dx, dy) = if is_wave { ((x - WIDE as f32 / 2.).signum() as i32, -1) } else { (0, 0) };
            out.square(one.x * cell + dx, one.y * cell + dy, dot, color, light);
        }
        if matches!(facts.step, FillStep::Fills(_)) && !now.still {
            for at in 0..FALLING {
                let beat = now.t * 1.5 + hash(at, 5);
                let part = beat % 1.;
                let x = (hash(at, beat.floor() as i32 + 3) * WIDE as f32).floor() as i32;
                let y = (part * part * line * cell as f32).round() as i32;
                if y < (line * cell as f32) as i32 - dot {
                    out.square(x * cell, y, dot, voices[usize::from(at % 3 == 0)], 0.9 * (part * 5.).min(1.));
                }
            }
        }
        if now.still { Next::Still } else { Next::SMOOTH }
    }
}

#[cfg(test)]
mod tests {
    use super::super::owl::Cell;
    use super::*;
    use crate::{Edition, Palette};

    fn draw(step: FillStep) -> usize {
        let facts = FillFacts { shape: Shape::SMALL, step };
        let (width, height) = Filling::size(&facts);
        let mut picture = Bitmap::default();
        picture.reset(width, height);
        let colors = Palette::dark();
        let edition = Edition::Release;
        let now =
            Now { t: 0., dt: 0., still: true, away: false, dark: true, colors, edition, mouse: None, hover: false };
        assert_eq!(Filling::new(&facts).draw(&facts, &now, &mut picture), Next::Still);
        let empty = ink(colors.text_soft);
        let at = |cell: Cell| (cell.y * 2) as usize * width * 4 + (cell.x * 2) as usize * 4;
        cells().filter(|cell| picture.data()[at(*cell)..][..3] == empty).count()
    }

    #[test]
    fn the_owl_fills_from_its_feet_with_the_download() {
        let left: Vec<usize> = [0., 0.25, 0.5, 0.75, 1.].map(|part| draw(FillStep::Fills(part))).into();
        assert_eq!((left[0], left[4]), (cells().count(), 0), "empty at the start and full at the end");
        assert!(left.windows(2).all(|two| two[1] < two[0]), "{left:?}");
        assert_eq!(draw(FillStep::Reads) + draw(FillStep::Colors), 0);
    }
}
