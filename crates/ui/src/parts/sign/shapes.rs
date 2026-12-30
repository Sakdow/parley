//! The shapes of a sign. A name gives the same shapes on each start and in each window.

use std::f32::consts::{PI, TAU};

/// A point in the space of its drawing.
pub type At = (f32, f32);

/// The side of the square of an emblem. Four cells of half this side make it.
pub const EMBLEM_SIDE: f32 = 24.;
const CELL: f32 = EMBLEM_SIDE / 2.;

/// A text as a number, so that each name starts its own series.
pub fn seed(text: &str) -> u32 {
    text.chars().fold(0x811c_9dc5_u32, |hash, letter| (hash ^ u32::from(letter)).wrapping_mul(0x0100_0193))
}

/// A short series of numbers from 0 to 1. It is the same for the same seed.
pub struct Series(u32);

impl Series {
    pub fn new(seed: u32) -> Self {
        Self(seed)
    }

    pub fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        let a = self.0;
        let mut t = (a ^ (a >> 15)).wrapping_mul(1 | a);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        ((f64::from(t ^ (t >> 14))) / 4_294_967_296.) as f32
    }
}

/// A filled shape of an emblem, and whether it has the full hue. The others have half of it.
pub struct Part {
    pub points: Vec<At>,
    pub strong: bool,
}

/// The emblem of a name: up to four shapes, one in each cell. `shuffle` gives another emblem of the same name.
pub fn emblem(name: &str, shuffle: u32) -> Vec<Part> {
    let key = if shuffle == 0 { format!("{name}e") } else { format!("{name}e{shuffle}") };
    let mut series = Series::new(seed(&key));
    let mut parts = Vec::new();
    let mut strong = 0;
    for cell in 0..4 {
        let corner = ((cell % 2) as f32 * CELL, (cell / 2) as f32 * CELL);
        let (kind, turn) = (series.next(), (series.next() * 4.) as usize);
        let points = match kind {
            k if k < 0.4 => quarter(corner, turn),
            k if k < 0.6 => half(corner, turn),
            k if k < 0.75 => arc((corner.0 + CELL / 2., corner.1 + CELL / 2.), 4., 0., TAU, 24),
            k if k < 0.85 => square(corner),
            _ => continue,
        };
        let hard = series.next() < 0.6 || (cell == 3 && strong < 2);
        strong += usize::from(hard);
        parts.push(Part { points, strong: hard });
    }
    // An emblem with no strong shape is too faint to see.
    if strong == 0
        && let Some(first) = parts.first_mut()
    {
        first.strong = true;
    }
    parts
}

/// A quarter of a disc that fills the cell from one of its corners.
fn quarter((x, y): At, turn: usize) -> Vec<At> {
    let (center, from) = match turn {
        0 => ((x, y), 0.),
        1 => ((x + CELL, y), PI / 2.),
        2 => ((x + CELL, y + CELL), PI),
        _ => ((x, y + CELL), 1.5 * PI),
    };
    let mut points = vec![center];
    points.extend(arc(center, CELL, from, from + PI / 2., 12));
    points
}

/// Half of a disc on one side of the cell, turned to its middle.
fn half((x, y): At, turn: usize) -> Vec<At> {
    let (center, from) = match turn {
        0 => ((x + CELL / 2., y), 0.),
        1 => ((x, y + CELL / 2.), 1.5 * PI),
        2 => ((x + CELL / 2., y + CELL), PI),
        _ => ((x + CELL, y + CELL / 2.), PI / 2.),
    };
    arc(center, CELL / 2., from, from + PI, 12)
}

fn square((x, y): At) -> Vec<At> {
    vec![(x, y), (x + CELL, y), (x + CELL, y + CELL), (x, y + CELL)]
}

/// The points of an arc, with both ends. An angle grows from the right towards the bottom.
fn arc((x, y): At, radius: f32, from: f32, to: f32, steps: usize) -> Vec<At> {
    (0..=steps)
        .map(|step| {
            let angle = from + (to - from) * step as f32 / steps as f32;
            (x + radius * angle.cos(), y + radius * angle.sin())
        })
        .collect()
}

/// The lines of a drawing in three layers, from the faintest.
pub type Layers = [Vec<Vec<At>>; 3];

fn layer(index: usize, count: usize) -> usize {
    match index as f32 / count as f32 {
        part if part < 0.34 => 0,
        part if part < 0.67 => 1,
        _ => 2,
    }
}

/// Lines that wave across the drawing, each one a little stronger than the one above it. They keep their distance: the
/// step from one to the next is small, so they never cross.
pub fn waves(name: &str, width: f32, height: f32) -> Layers {
    const LINES: usize = 9;
    let mut series = Series::new(seed(&format!("{name}waves")));
    let amplitude = height * (0.1 + series.next() * 0.12);
    let frequency = (1.2 + series.next() * 1.6) * TAU / width;
    let phase = series.next() * 6.3;
    let tilt = (series.next() - 0.5) * height * 0.8;
    let mut layers = Layers::default();
    for line in 0..LINES {
        let middle = height * (line as f32 + 0.5) / LINES as f32;
        let grow = 0.9 + 0.2 * line as f32 / LINES as f32;
        let points = (0..)
            .map(|step| -8. + 8. * step as f32)
            .take_while(|x| *x <= width + 8.)
            .map(|x| {
                let wave = (x * frequency + phase + line as f32 * 0.22).sin() * amplitude * grow;
                (x, middle + wave + tilt * (x / width - 0.5))
            })
            .collect();
        if let Some(layer) = layers.get_mut(layer(line, LINES)) {
            layer.push(points);
        }
    }
    layers
}

/// Closed lines around one point, like the heights of a map. The inner ones are the strongest.
pub fn contours(name: &str, width: f32, height: f32) -> Layers {
    const RINGS: usize = 10;
    const STEPS: usize = 48;
    let mut series = Series::new(seed(&format!("{name}contours")));
    let center = (width * (0.6 + series.next() * 0.3), height * (0.2 + series.next() * 0.6));
    let bend = [series.next() * 0.18, series.next() * 0.12, series.next() * 0.08];
    let turn = [series.next() * 6.3, series.next() * 6.3, series.next() * 6.3];
    let mut layers = Layers::default();
    for ring in 1..=RINGS {
        let radius = ring as f32 * width * 0.05;
        let at = ring as f32;
        let points = (0..=STEPS)
            .map(|step| {
                let angle = step as f32 / STEPS as f32 * TAU;
                let wobble = bend[0] * (2. * angle + turn[0] + at * 0.3).sin()
                    + bend[1] * (3. * angle + turn[1]).sin()
                    + bend[2] * (5. * angle + turn[2] - at * 0.2).sin();
                let reach = radius * (1. + wobble);
                (center.0 + reach * angle.cos(), center.1 + reach * angle.sin() * 0.8)
            })
            .collect();
        if let Some(layer) = layers.get_mut(layer(RINGS - ring, RINGS)) {
            layer.push(points);
        }
    }
    layers
}

/// Dots on a staggered grid. They grow near two hidden centers and vanish far from them.
pub fn dots(name: &str, width: f32, height: f32) -> Vec<(At, f32)> {
    const STEP: f32 = 7.;
    let mut series = Series::new(seed(&format!("{name}dots")));
    let mut center = |from: f32, spread: f32, size: f32, grow: f32| {
        (width * (from + series.next() * spread), series.next() * height, width * (size + series.next() * grow))
    };
    let centers = [center(0.5, 0.5, 0.2, 0.15), center(0.4, 0.6, 0.1, 0.12)];
    let mut dots = Vec::new();
    let mut y = STEP / 2.;
    while y < height {
        let mut x = STEP / 2. + ((y / STEP).round() % 2.) * STEP / 2.;
        while x < width {
            let near: f32 = centers
                .iter()
                .map(|(cx, cy, size)| (-((x - cx).powi(2) + (y - cy).powi(2)) / size.powi(2)).exp())
                .sum();
            let radius = ((near * 2.8).min(2.6) * 10.).round() / 10.;
            if radius >= 0.4 {
                dots.push(((x, y), radius));
            }
            x += STEP;
        }
        y += STEP;
    }
    dots
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inside(points: &[At], side: f32) -> bool {
        points.iter().all(|(x, y)| (-0.01..=side + 0.01).contains(x) && (-0.01..=side + 0.01).contains(y))
    }

    #[test]
    fn a_name_gives_the_same_emblem_each_time_and_another_name_another_one() {
        let first: Vec<_> = emblem("Atlas", 0).into_iter().map(|part| part.points).collect();
        let again: Vec<_> = emblem("Atlas", 0).into_iter().map(|part| part.points).collect();
        let other: Vec<_> = emblem("Lab", 0).into_iter().map(|part| part.points).collect();
        let shuffled: Vec<_> = emblem("Atlas", 1).into_iter().map(|part| part.points).collect();
        assert_eq!(first, again);
        assert_ne!(first, other);
        assert_ne!(first, shuffled);
    }

    #[test]
    fn an_emblem_stays_in_its_square_and_has_a_strong_shape() {
        for name in ["Orbit", "Atlas", "Lab", "Infra", "Design", "Mobile", "Docs", "Data", "a", ""] {
            for shuffle in 0..20 {
                let parts = emblem(name, shuffle);
                assert!(parts.iter().all(|part| inside(&part.points, EMBLEM_SIDE)), "{name} {shuffle}");
                assert!(parts.is_empty() || parts.iter().any(|part| part.strong), "{name} {shuffle}");
            }
        }
    }

    #[test]
    fn each_drawing_has_lines_in_its_three_layers() {
        for layers in [waves("Atlas", 236., 84.), contours("Atlas", 236., 84.)] {
            assert!(layers.iter().all(|layer| !layer.is_empty()));
        }
        let dots = dots("Atlas", 236., 84.);
        assert!(!dots.is_empty() && dots.iter().all(|((x, y), radius)| *x < 236. && *y < 84. && *radius <= 2.6));
    }

    #[test]
    fn a_series_stays_between_0_and_1() {
        let mut series = Series::new(seed("Atlas"));
        assert!((0..1000).map(|_| series.next()).all(|value| (0. ..1.).contains(&value)));
    }
}
