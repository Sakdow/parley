//! The owl of the app on a grid of points. Its eyes are two voices: a point is the pupil, and its waves go to the other
//! eye. The user is at the left, Claude is at the right.

use super::{Bitmap, Drawn, Ink, Next, Now, ink, mix};
use crate::Edition;
use std::sync::atomic::{AtomicI32, Ordering};

/// The left half. `p` is the pupil, `e` the ear, `1` and `2` the waves from the pupil out. The right half mirrors it.
const HALF: [&str; 10] = [
    "e.........",
    ".ee.......",
    "...ee..2..",
    ".....1..2.",
    ".pp...1..2",
    "pppp..1..2",
    "pppp..1..2",
    ".pp...1..2",
    ".....1..2.",
    "...11..2..",
];
const BEAK: [(i32, i32); 4] = [(9, 10), (10, 10), (11, 10), (10, 11)];
/// The cells of the owl, from edge to edge.
pub const WIDE: i32 = 21;
pub const HIGH: i32 = 12;
/// The lines of the pupils, and the one that stays when the eyes are closed.
const EYES: (i32, i32, i32) = (4, 7, 6);

/// The seconds before an owl with nothing to look at sleeps.
const TIRED: f32 = 6.;
/// The seconds that an owl takes to form.
const FORMS: f32 = 0.7;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Pupil,
    Ear,
    /// The wave next to the pupil, then the one next to the other eye.
    Near,
    Far,
    Beak,
}

/// A cell of the owl.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cell {
    pub x: i32,
    pub y: i32,
    /// On the side of Claude.
    pub claude: bool,
    pub part: Part,
}

/// The cells of the whole owl.
pub fn cells() -> impl Iterator<Item = Cell> {
    let half = HALF.iter().enumerate().flat_map(|(y, row)| {
        row.bytes().enumerate().filter_map(move |(x, letter)| {
            let part = match letter {
                b'p' => Part::Pupil,
                b'e' => Part::Ear,
                b'1' => Part::Near,
                b'2' => Part::Far,
                _ => return None,
            };
            Some((x as i32, y as i32, part))
        })
    });
    let both = half
        .flat_map(|(x, y, part)| [Cell { x, y, claude: false, part }, Cell { x: WIDE - 1 - x, y, claude: true, part }]);
    both.chain(BEAK.into_iter().map(|(x, y)| Cell { x, y, claude: true, part: Part::Beak }))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mood {
    /// Awake. It blinks from time to time.
    #[default]
    Awake,
    /// Its waves leave the pupils, one eye after the other.
    Talks,
    /// Its eyes are closed and its waves are low.
    Sleeps,
}

/// How far the eyes are closed at this time, from 0 to 1.
fn blink(t: f32) -> f32 {
    match t % 5.4 {
        b if b < 0.07 => b / 0.07,
        b if b < 0.11 => 1.,
        b if b < 0.22 => 1. - (b - 0.11) / 0.11,
        _ => 0.,
    }
}

/// How many lines a cell of a pupil is from the one that stays when the eyes are closed. Another cell gives nothing.
pub(super) fn is_lid(cell: Cell) -> Option<i32> {
    (cell.part == Part::Pupil).then_some((cell.y - EYES.2).abs())
}

/// The light of a cell, or nothing when a closed eye hides it.
pub fn light(cell: Cell, mood: Mood, t: f32) -> Option<f32> {
    let shut = if mood == Mood::Sleeps { 1. } else { blink(t) };
    if cell.part == Part::Pupil {
        let (top, low, line) = EYES;
        let hidden = if shut > 0.5 { cell.y != line } else { shut > 0.1 && (cell.y == top || cell.y == low) };
        return (!hidden).then_some(1.);
    }
    let rest = if cell.part == Part::Far { 0.6 } else { 1. };
    Some(match (mood, cell.part) {
        (_, Part::Beak) | (Mood::Awake, _) => rest,
        (Mood::Sleeps, Part::Far) => 0.16,
        (Mood::Sleeps, _) => 0.55,
        (Mood::Talks, part) => {
            let layer = if part == Part::Far { 2. } else { 1. };
            let own = if cell.claude { 0. } else { 0.5 };
            let gone = (t * 1.15 - layer * 0.2 - own).rem_euclid(1.);
            let low = if part == Part::Ear { 0.5 } else { 0.22 };
            low + (1. - low) * (1. - gone).powi(2)
        }
    })
}

/// The two voices of the owl in the colors of the page.
pub fn voices(now: &Now) -> [Ink; 2] {
    let claude = if now.edition == Edition::Dev { now.colors.dev_build } else { now.colors.claude };
    [ink(now.colors.text_strong), ink(claude)]
}

/// How the owl sits on its surface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    /// The points from a cell to the next one, and the side of the square in it.
    pub cell: i32,
    pub dot: i32,
    /// The empty cells at each side, for eyes that move.
    pub room: i32,
}

impl Shape {
    /// In the top bar.
    pub const SMALL: Self = Self { cell: 2, dot: 2, room: 0 };
    /// On a page with nothing else.
    pub const LARGE: Self = Self { cell: 6, dot: 5, room: 1 };

    pub const fn cells_of(cell: i32) -> Self {
        Self { cell, dot: cell, room: 0 }
    }

    /// Of about this height. A large square leaves a space around it, so the points show.
    pub fn of_height(height: f32) -> Self {
        let cell = (height / HIGH as f32).round().max(1.) as i32;
        Self { dot: if cell > 3 { cell - 1 } else { cell }, ..Self::cells_of(cell) }
    }

    pub fn size(self) -> (usize, usize) {
        (((WIDE + self.room * 2) * self.cell) as usize, (HIGH * self.cell) as usize)
    }
}

/// Draws the owl with its corner at `at`. `part` gives the light of each cell over its own, for an entrance.
pub fn paint(
    out: &mut Bitmap,
    at: (i32, i32),
    shape: Shape,
    (mood, t): (Mood, f32),
    look: (f32, f32),
    voices: [Ink; 2],
    part: impl Fn(Cell) -> f32,
) {
    let Shape { cell, dot, room } = shape;
    let step = |move_of: f32, reach: f32| (move_of * cell as f32 * reach).round() as i32;
    let eyes = if mood == Mood::Sleeps { (0, 0) } else { (step(look.0, 1.), step(look.1, 0.8)) };
    for one in cells() {
        let Some(own) = light(one, mood, t) else { continue };
        let shown = own * part(one);
        if shown < 0.03 {
            continue;
        }
        let (dx, dy) = if one.part == Part::Pupil { eyes } else { (0, 0) };
        let (x, y) = (at.0 + (room + one.x) * cell + dx, at.1 + one.y * cell + dy);
        out.square(x, y, dot, voices[usize::from(one.claude)], shown);
    }
}

/// The light of a cell while the owl forms, from its beak out. `part` goes from 0 to 1.
pub fn forms(cell: Cell, part: f32) -> f32 {
    let far = ((cell.x - WIDE / 2) as f32).hypot((cell.y - 7) as f32) / 11.;
    ((part * 1.7 - far) * 3.).clamp(0., 1.)
}

/// The mark of the app.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MarkFacts {
    pub shape: Shape,
    pub mood: Mood,
    /// The engine does not answer: the half of Claude is gone.
    pub alone: bool,
    pub edition: Option<Edition>,
}

pub struct MarkDrawing {
    gone: f32,
}

impl Drawn for MarkDrawing {
    type Facts = MarkFacts;

    fn new(facts: &MarkFacts) -> Self {
        Self { gone: f32::from(facts.alone) }
    }

    fn size(facts: &MarkFacts) -> (usize, usize) {
        facts.shape.size()
    }

    fn draw(&mut self, facts: &MarkFacts, now: &Now, out: &mut Bitmap) -> Next {
        let goal = f32::from(facts.alone);
        self.gone = if now.still { goal } else { self.gone + (goal - self.gone).clamp(-now.dt / 0.45, now.dt / 0.45) };
        let now = Now { edition: facts.edition.unwrap_or(now.edition), ..*now };
        let gone = self.gone;
        // A blink starts after some seconds, so the first picture has open eyes.
        let t = if now.still || gone > 0. { 1. } else { now.t + 1. };
        paint(out, (0, 0), facts.shape, (facts.mood, t), (0., 0.), voices(&now), |cell| {
            let lost = cell.claude && gone > super::hash(cell.x, cell.y + 12) * 0.9 + 0.02;
            if lost { 0.16 } else { 1. }
        });
        if gone != goal {
            return Next::Frame;
        }
        match facts.mood {
            _ if facts.alone => Next::Still,
            Mood::Sleeps => Next::Still,
            Mood::Talks => Next::SMOOTH,
            // Between two blinks nothing moves.
            Mood::Awake => match 5.4 - t % 5.4 {
                left if left > 5.16 => Next::SMOOTH,
                left => Next::After(std::time::Duration::from_secs_f32(left.max(0.016))),
            },
        }
    }
}

/// The owl of an empty page: it looks at the mouse, then it sleeps.
pub struct Calm {
    look: (f32, f32),
    mouse: Option<(f32, f32)>,
    moved_at: f32,
}

impl Drawn for Calm {
    type Facts = ();
    const FOLLOWS: bool = true;

    fn new((): &()) -> Self {
        Self { look: (0., 0.), mouse: None, moved_at: 0. }
    }

    fn size((): &()) -> (usize, usize) {
        Shape::LARGE.size()
    }

    fn draw(&mut self, (): &(), now: &Now, out: &mut Bitmap) -> Next {
        if now.mouse != self.mouse {
            (self.mouse, self.moved_at) = (now.mouse, now.t);
        }
        let (width, height) = Self::size(&());
        let goal = now.mouse.map_or((0., 0.), |(x, y)| {
            let (dx, dy) = (x - width as f32 / 2., y - height as f32 / 2.);
            let far = dx.hypot(dy).max(1.);
            let pull = (far / 120.).min(1.);
            (dx / far * pull, dy / far * pull)
        });
        let follow = 1. - 0.84_f32.powf(now.dt * 60.);
        self.look = (mix(self.look.0, goal.0, follow), mix(self.look.1, goal.1, follow));
        let idle = now.t - self.moved_at;
        let sleeps = (now.away || !now.still) && idle > TIRED + 0.36;
        let mood = if sleeps { Mood::Sleeps } else { Mood::Awake };
        let look = if now.still { (0., 0.) } else { self.look };
        let part = if now.still { 1. } else { now.t / FORMS };
        // It breathes while it sleeps.
        let breath = if sleeps { 0.72 + 0.18 * ((idle - TIRED) * 3.).cos() } else { 1. };
        let t = if now.still { 1. } else { now.t + 1. };
        paint(out, (0, 0), Shape::LARGE, (mood, t), look, voices(now), |cell| {
            breath * if part < 1. { forms(cell, part) } else { 1. }
        });
        if sleeps { Next::CALM } else { Next::SMOOTH }
    }
}

/// Claude at work: a small grid of squares that never move. A wave of light starts in a corner and crosses it.
pub struct Works {
    held: f32,
    /// Another start of the wave, so that two signs in a list do not beat together.
    lag: f32,
}

/// The signs so far.
static COUNT: AtomicI32 = AtomicI32::new(0);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorksFacts {
    /// The side of a square.
    pub cell: i32,
    /// Claude does not work now: the two bars of a pause.
    pub held: bool,
    /// Claude did this and is not at work: one picture, that never moves.
    pub frozen: bool,
    /// Another color than the one of Claude.
    pub color: Option<gpui_kit::Hsla>,
}

impl WorksFacts {
    const SIDE: i32 = 3;
}

/// One beat of a square: its light comes fast, stays, then fades.
fn beat(p: f32) -> f32 {
    let p = p.rem_euclid(1.);
    match p {
        p if p < 0.2 => super::smooth(0., 0.2, p),
        p if p < 0.36 => 1.,
        p if p < 0.74 => 1. - super::smooth(0.36, 0.74, p),
        _ => 0.,
    }
}

impl Drawn for Works {
    type Facts = WorksFacts;
    const ALWAYS: bool = true;

    fn new(facts: &WorksFacts) -> Self {
        Self { held: f32::from(facts.held), lag: super::hash(COUNT.fetch_add(1, Ordering::Relaxed), 3) * 5. }
    }

    fn size(facts: &WorksFacts) -> (usize, usize) {
        let side = (WorksFacts::SIDE * (facts.cell + 1) - 1) as usize;
        (side, side)
    }

    fn draw(&mut self, facts: &WorksFacts, now: &Now, out: &mut Bitmap) -> Next {
        let goal = f32::from(facts.held);
        self.held = if now.still { goal } else { self.held + (goal - self.held).clamp(-now.dt / 0.18, now.dt / 0.18) };
        let held = super::smooth(0., 1., self.held);
        let color = ink(facts.color.unwrap_or(now.colors.claude));
        let t = if now.still || facts.frozen { 0.3 } else { now.t + self.lag };
        for x in 0..WorksFacts::SIDE {
            for y in 0..WorksFacts::SIDE {
                let wave = beat(t / 1.05 - (x as f32).hypot((WorksFacts::SIDE - 1 - y) as f32) * 0.15);
                let rest = if x == 1 { 0. } else { 0.62 };
                let light = 0.15 + 0.85 * mix(wave, rest, held);
                out.square(x * (facts.cell + 1), y * (facts.cell + 1), facts.cell, color, light);
            }
        }
        match self.held {
            held if held != goal => Next::Frame,
            1. => Next::Still,
            _ if facts.frozen => Next::Still,
            _ => Next::CALM,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_two_halves_of_the_owl_are_the_same() {
        let all: Vec<_> = cells().filter(|cell| cell.part != Part::Beak).collect();
        assert_eq!(all.iter().filter(|cell| cell.claude).count(), all.len() / 2);
        for cell in all.iter().filter(|cell| !cell.claude) {
            let twin = Cell { x: WIDE - 1 - cell.x, claude: true, ..*cell };
            assert!(all.contains(&twin));
        }
        assert!(cells().all(|cell| cell.x < WIDE && cell.y < HIGH));
    }

    #[test]
    fn the_points_of_a_large_owl_have_a_space_between_them() {
        let of = |height| (Shape::of_height(height).cell, Shape::of_height(height).dot);
        assert_eq!([24., 40., 48., 72.].map(of), [(2, 2), (3, 3), (4, 3), (6, 5)]);
    }

    #[test]
    fn closed_eyes_are_one_line() {
        let lines = |mood, t| {
            let mut lines: Vec<_> = cells()
                .filter(|cell| cell.part == Part::Pupil && light(*cell, mood, t).is_some())
                .map(|cell| cell.y)
                .collect();
            lines.sort_unstable();
            lines.dedup();
            lines
        };
        assert_eq!(lines(Mood::Sleeps, 1.), [6]);
        assert_eq!(lines(Mood::Awake, 0.09), [6]);
        assert_eq!(lines(Mood::Awake, 1.), [4, 5, 6, 7]);
    }

    #[test]
    fn the_light_of_a_square_comes_back() {
        assert_eq!(beat(0.3), 1.);
        assert_eq!(beat(0.9), 0.);
        assert!((beat(0.1) - beat(1.1)).abs() < 1e-3);
    }
}
