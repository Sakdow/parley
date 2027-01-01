//! What Claude and its agents tell each other: a few squares that go from a face to another one.

use super::{Painter, mix, ring, smooth, toss};
use gpui_kit::{App, Bounds, Hsla, Pixels, Window};

/// The first square and the ones behind it: their side and their light.
const TAIL: [(f32, f32); 6] = [(6., 1.), (5., 0.85), (4., 0.6), (3., 0.4), (2., 0.25), (2., 0.14)];
const APART: f32 = 7.;
const SHORTEST: f32 = 0.42;
const LONGEST: f32 = 0.9;
/// A word between two lanes, from its first square to its last one.
const WORD: [(f32, f32); 5] = [(8., 1.), (6., 0.7), (5., 0.45), (4., 0.28), (3., 0.15)];
const WORD_APART: f32 = 0.07;
const WORD_LASTS: f32 = 0.6;
/// The middle of a word, from the corner of the face of a lane.
const WORD_RIGHT: f32 = 4.;
const WORD_LOW: f32 = 8.;

/// A place at this length of a way. A letter to Claude goes across then up, and one to an agent goes down then across.
fn at((x, y): (f32, f32), to: (f32, f32), far: f32) -> (f32, f32) {
    let (across, down) = ((to.0 - x).abs(), (to.1 - y).max(0.));
    if down > 0. {
        return match far <= down {
            true => (x, y + far),
            false => (x + (to.0 - x).signum() * (far - down).min(across), to.1),
        };
    }
    match far <= across {
        true => (x + (to.0 - x).signum() * far, y),
        false => (to.0, y + (to.1 - y).signum() * (far - across).min((to.1 - y).abs())),
    }
}

/// Sends a letter from the middle of a part to the middle of another one, where a ring opens.
pub fn letter(from: Bounds<Pixels>, to: Bounds<Pixels>, color: Hsla, window: &mut Window, cx: &mut App) {
    let middle = |bounds: Bounds<Pixels>| (f32::from(bounds.center().x), f32::from(bounds.center().y));
    let (from, to) = (middle(from), middle(to));
    let long = (to.0 - from.0).abs() + (to.1 - from.1).abs();
    let draw = move |painter: &mut Painter, _: f32, part: f32| {
        let head = smooth(0., 1., part) * long;
        let strong = painter.colors().text_strong;
        for (index, (side, light)) in TAIL.into_iter().enumerate().rev() {
            let far = head - index as f32 * APART;
            if far < 0. {
                continue;
            }
            let (x, y) = at(from, to, far);
            painter.square(x - side / 2., y - side / 2., side, if index == 0 { strong } else { color }, light);
        }
    };
    let lands = move |window: &mut Window, cx: &mut App| ring(to, 22., color, window, cx);
    toss((long * 0.0026).clamp(SHORTEST, LONGEST), draw, lands, window, cx);
}

/// A word goes along the right edge, from a lane to another one.
pub fn word(from: Bounds<Pixels>, to: Bounds<Pixels>, color: Hsla, window: &mut Window, cx: &mut App) {
    let (x, from, to) = (f32::from(from.right()) - WORD_RIGHT, f32::from(from.bottom()), f32::from(to.bottom()));
    let draw = move |painter: &mut Painter, _: f32, part: f32| {
        let (head, strong) = (smooth(0., 1., part), painter.colors().text_strong);
        for (index, (side, light)) in WORD.into_iter().enumerate().rev() {
            let y = mix(from, to, (head - index as f32 * WORD_APART).max(0.)) - WORD_LOW;
            painter.square(x - side / 2., y - side / 2., side, if index == 0 { strong } else { color }, light);
        }
    };
    toss(WORD_LASTS, draw, |_, _| {}, window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_letter_goes_across_then_up_and_comes_back_by_the_other_corner() {
        let way = |far| at((50., 100.), (20., 40.), far);
        assert_eq!([way(0.), way(30.), way(50.), way(90.)], [(50., 100.), (20., 100.), (20., 80.), (20., 40.)]);
        assert_eq!(way(500.), (20., 40.));
        let back = |far| at((20., 40.), (50., 100.), far);
        assert_eq!([back(0.), back(60.), back(75.), back(500.)], [(20., 40.), (20., 100.), (35., 100.), (50., 100.)]);
    }
}
