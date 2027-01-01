//! The squares of an emblem. A name gives the same squares on each start and in each window.

/// The squares on a side of an emblem. Four parts of half this side make it.
pub const SIDE: usize = 8;
const PART: usize = SIDE / 2;
/// An emblem with fewer squares looks empty beside the others.
const LEAST: usize = 34;
/// Enough to find the next full emblem of each name.
const TRIES: u32 = 4000;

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

/// A square of an emblem. A strong one has the full hue, and the others have half of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Square {
    pub x: usize,
    pub y: usize,
    pub strong: bool,
}

/// The emblem of a name: up to four shapes, one in each part. `shuffle` gives another emblem of the same name.
pub fn emblem(name: &str, shuffle: u32) -> Vec<Square> {
    let full = (0..TRIES).map(|try_| shapes(name, try_)).filter(|squares| squares.len() >= LEAST);
    full.into_iter().nth(shuffle as usize % 64).unwrap_or_else(|| shapes(name, 0))
}

fn shapes(name: &str, number: u32) -> Vec<Square> {
    let key = if number == 0 { format!("{name}e") } else { format!("{name}e{number}") };
    let mut series = Series::new(seed(&key));
    let mut parts: Vec<(usize, f32, usize, bool)> = Vec::new();
    for part in 0..4 {
        let (kind, turn) = (series.next(), (series.next() * 4.) as usize);
        if kind >= 0.85 {
            continue;
        }
        let strong = parts.iter().filter(|(.., strong)| *strong).count();
        parts.push((part, kind, turn, series.next() < 0.6 || (part == 3 && strong < 2)));
    }
    // An emblem with no strong shape is too faint to see.
    if parts.iter().all(|(.., strong)| !strong)
        && let Some((.., strong)) = parts.first_mut()
    {
        *strong = true;
    }
    let squares = |(part, kind, turn, strong): (usize, f32, usize, bool)| {
        let (left, top) = (part % 2 * PART, part / 2 * PART);
        (0..PART * PART)
            .map(|at| (at % PART, at / PART))
            .filter(move |(x, y)| covers(kind, turn, (*x as f32 + 0.5, *y as f32 + 0.5)))
            .map(move |(x, y)| Square { x: left + x, y: top + y, strong })
    };
    parts.into_iter().flat_map(squares).collect()
}

/// True if the shape of a part covers this place: a quarter of a disc from a corner, half a disc on a side, a disc, or
/// the whole part.
fn covers(kind: f32, turn: usize, (x, y): (f32, f32)) -> bool {
    const FULL: f32 = PART as f32;
    const HALF: f32 = FULL / 2.;
    match kind {
        k if k < 0.4 => {
            let corner = [(0., 0.), (FULL, 0.), (FULL, FULL), (0., FULL)][turn % 4];
            (x - corner.0).hypot(y - corner.1) < 4.13
        }
        k if k < 0.6 => {
            let (cx, cy, dx, dy) =
                [(HALF, 0., 0., 1.), (0., HALF, 1., 0.), (HALF, FULL, 0., -1.), (FULL, HALF, -1., 0.)][turn % 4];
            (x - cx).hypot(y - cy) < 2.13 && (x - cx) * dx + (y - cy) * dy >= 0.
        }
        k if k < 0.75 => (x - HALF).hypot(y - HALF) < 1.53,
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_gives_the_same_emblem_each_time_and_another_name_another_one() {
        assert_eq!(emblem("Atlas", 0), emblem("Atlas", 0));
        assert_ne!(emblem("Atlas", 0), emblem("Lab", 0));
        assert_ne!(emblem("Atlas", 0), emblem("Atlas", 1));
    }

    #[test]
    fn an_emblem_fills_its_square_and_has_a_strong_shape() {
        for name in ["Orbit", "Atlas", "Lab", "Infra", "Design", "Mobile", "Docs", "Data", "a", ""] {
            for shuffle in 0..20 {
                let squares = emblem(name, shuffle);
                assert!(squares.len() >= LEAST, "{name} {shuffle}");
                assert!(squares.iter().all(|square| square.x < SIDE && square.y < SIDE), "{name} {shuffle}");
                assert!(squares.iter().any(|square| square.strong), "{name} {shuffle}");
            }
        }
    }

    #[test]
    fn a_series_stays_between_0_and_1() {
        let mut series = Series::new(seed("Atlas"));
        assert!((0..1000).map(|_| series.next()).all(|value| (0. ..1.).contains(&value)));
    }
}
