//! The walk along the way to a comment: a few squares follow the calls one after the other, and light the number of each
//! part when they reach it.

use super::{MapCamera, MapLine, map::flat};
use crate::Tokens as _;
use gpui_kit::{App, Bounds, Div, canvas, div, fill, point, prelude::*, px, size};

/// The drawing first goes to its place.
const START: f32 = 0.38;
/// The seconds of one call, and of all of them on a long way.
const LEG: f32 = 0.42;
const ALL: f32 = 1.6;
/// The seconds that a number stays lit.
const LIT: f32 = 0.9;
/// The first square and the ones behind it: their side and their light.
const SQUARES: [(f32, f32); 5] = [(8., 1.), (6., 0.8), (5., 0.55), (4., 0.35), (3., 0.2)];
const APART: f32 = 9.;

/// A walk on a way with this number of parts, some seconds after its start.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MapWalk {
    pub parts: usize,
    pub t: f32,
}

impl MapWalk {
    fn leg(self) -> f32 {
        LEG.min(ALL / self.parts.saturating_sub(1).max(1) as f32)
    }

    pub fn is_over(self) -> bool {
        self.t > START + self.leg() * self.parts.saturating_sub(1) as f32 + LIT
    }

    /// The squares are at this part, or they just left it.
    pub fn lights(self, part: usize) -> bool {
        let since = self.t - START - self.leg() * part as f32;
        (0. ..LIT).contains(&since)
    }

    /// The call that the squares follow, and the part of it that is done.
    fn place(self) -> Option<(usize, f32)> {
        let gone = (self.t - START) / self.leg();
        (gone >= 0. && gone < self.parts.saturating_sub(1) as f32).then(|| (gone as usize, gone.fract()))
    }
}

/// The place at this length of a line.
fn along(points: &[(f32, f32)], far: f32) -> Option<(f32, f32)> {
    let mut left = far;
    for pair in points.windows(2) {
        let (dx, dy) = (pair[1].0 - pair[0].0, pair[1].1 - pair[0].1);
        let long = dx.hypot(dy);
        if left <= long && long > 0. {
            return Some((pair[0].0 + dx * left / long, pair[0].1 + dy * left / long));
        }
        left -= long;
    }
    points.last().copied()
}

fn length(points: &[(f32, f32)]) -> f32 {
    points.windows(2).map(|pair| (pair[1].0 - pair[0].0).hypot(pair[1].1 - pair[0].1)).sum()
}

/// The squares over the lines. `calls` are the lines of the way, in its order. One that the map hides has none.
pub fn map_walk(camera: MapCamera, walk: MapWalk, calls: &[Option<MapLine>], cx: &App) -> Div {
    let color = cx.colors().link;
    let strong = cx.colors().text_strong;
    let place = walk.place().and_then(|(at, part)| Some((flat(calls.get(at)?.as_ref()?), part)));
    let line = place.map(|(points, part)| {
        let points: Vec<_> = points.into_iter().map(|(x, y)| camera.on_page(x, y)).collect();
        let head = length(&points) * part;
        canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                for (at, (side, light)) in SQUARES.into_iter().enumerate().rev() {
                    let far = head - at as f32 * APART;
                    let Some((x, y)) = along(&points, far).filter(|_| far >= 0.) else { continue };
                    let whole = |start: f32, at: f32| px((start + at - side / 2.).round());
                    let corner = point(whole(bounds.left().into(), x), whole(bounds.top().into(), y));
                    let color = if at == 0 { strong } else { color.opacity(light) };
                    window.paint_quad(fill(Bounds::new(corner, size(px(side), px(side))), color));
                }
            },
        )
        .absolute()
        .size_full()
    });
    div().absolute().size_full().children(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_walk_lights_each_part_in_its_turn_and_ends() {
        let at = |t| MapWalk { parts: 3, t };
        let lit = |walk: MapWalk| (0..3).filter(|part| walk.lights(*part)).collect::<Vec<_>>();
        assert_eq!(lit(at(0.1)), [0; 0]);
        assert_eq!(lit(at(0.4)), [0]);
        assert_eq!(lit(at(0.82)), [0, 1]);
        assert_eq!(at(0.4).place().map(|(leg, _)| leg), Some(0));
        assert_eq!(at(1.).place().map(|(leg, _)| leg), Some(1));
        assert_eq!(at(1.3).place(), None);
        assert!(!at(2.).is_over() && at(2.2).is_over());
        assert!(MapWalk { parts: 40, t: 3. }.is_over(), "a long way is not a long wait");
    }

    #[test]
    fn a_square_stays_on_its_line() {
        let points = [(0., 0.), (10., 0.), (10., 10.)];
        assert_eq!(along(&points, 5.), Some((5., 0.)));
        assert_eq!(along(&points, 14.), Some((10., 4.)));
        assert_eq!(along(&points, 90.), Some((10., 10.)));
        assert_eq!(along(&[], 1.), None);
    }
}
