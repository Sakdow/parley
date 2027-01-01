//! The two changes of a whole window: a new theme and a new workspace. The window cannot draw its old page and its new
//! one together, so points in the color of the page cover the old one, the page changes under them, and they leave.

use super::{Painter, sky::toss, smooth};
use gpui_kit::{App, Bounds, Hsla, Pixels, Window, point, px, size};
use std::{cell::Cell, rc::Rc, time::Duration};

/// The whole time of a new theme, and when the theme changes under the points.
const THEME: f32 = 0.34;
pub const THEME_TURNS: Duration = Duration::from_millis(165);
/// The whole time of a new workspace, and when the page changes under the points.
const SPACE: f32 = 0.52;
pub const SPACE_TURNS: Duration = Duration::from_millis(255);
/// The edge where the points are between none and all.
const EDGE: f32 = 110.;
/// The part of the time, at each side of the change, when the points cover the whole window.
const HOLDS: f32 = 0.06;

/// What covers the window: the page in its color, and the bars around it in theirs. When it is whole, it looks like the
/// window without its content.
#[derive(Debug, Clone, Copy)]
pub struct Sheet {
    pub page: Option<Bounds<Pixels>>,
    pub pane: Hsla,
    pub around: Hsla,
}

impl Sheet {
    /// Its parts out of `aside`, with their colors.
    fn parts(&self, all: Bounds<Pixels>, aside: Option<Bounds<Pixels>>) -> Vec<(Bounds<Pixels>, Hsla)> {
        let bars = around(all, self.page).into_iter().map(|part| (part, self.around));
        let page = self.page.map(|page| (page.intersect(&all), self.pane));
        let parts = bars.chain(page).flat_map(|(part, color)| around(part, aside).map(|part| (part, color)));
        parts.filter(|(part, _)| !part.is_empty()).collect()
    }

    fn paint(&self, painter: &mut Painter, aside: Option<Bounds<Pixels>>, level: impl Fn(f32, f32) -> f32 + Copy) {
        let (wide, high) = painter.window_size();
        for (part, color) in self.parts(whole(wide, high), aside) {
            painter.veil(part, color, level);
        }
    }
}

/// How far the points are to come, then how far they are to leave, from 0 to 1.
fn halves(part: f32) -> (f32, f32) {
    let half = 0.5 - HOLDS;
    ((part / half).min(1.), ((part - 0.5 - HOLDS) / half).clamp(0., 1.))
}

/// The points of a new theme that are on their way.
pub struct ThemePoints {
    off: Rc<Cell<bool>>,
}

impl ThemePoints {
    /// The theme does not change after all: the points go back to where they started.
    pub fn take_back(self) {
        self.off.set(true);
    }
}

/// The part of the way of the points that turned back at `turned`.
fn way(part: f32, turned: Option<f32>) -> f32 {
    turned.map_or(part, |turned| (2. * turned - part).max(0.))
}

/// Points in the colors of the new theme grow around `from`, and leave from there too. The caller changes the theme
/// after [`THEME_TURNS`].
pub fn theme_points(from: (f32, f32), sheet: Sheet, window: &mut Window, cx: &mut App) -> ThemePoints {
    let points = ThemePoints { off: Rc::default() };
    let (off, mut turned) = (points.off.clone(), None);
    let draw = move |painter: &mut Painter, _: f32, part: f32| {
        if off.get() {
            turned.get_or_insert(part);
        }
        let part = way(part, turned);
        let (wide, high) = painter.window_size();
        let most = from.0.max(wide - from.0).hypot(from.1.max(high - from.1)) + EDGE;
        let (comes, leaves) = halves(part);
        let grown = |part: f32| part * part * (2. - part) * most;
        let level = move |x: f32, y: f32| {
            let far = (x - from.0).hypot(y - from.1);
            let here = ((grown(comes) - far) / EDGE).clamp(0., 1.);
            here.min(1. - ((grown(leaves) - far) / EDGE).clamp(0., 1.))
        };
        sheet.paint(painter, None, level);
    };
    toss(THEME, draw, |_, _| {}, window, cx);
    points
}

/// Points cross the window from left to right, except the part `aside`, which changes in its own way. The caller changes
/// the page after [`SPACE_TURNS`].
pub fn space_points(aside: Option<Bounds<Pixels>>, sheet: Sheet, window: &mut Window, cx: &mut App) {
    let draw = move |painter: &mut Painter, _: f32, part: f32| {
        let (wide, _) = painter.window_size();
        let (comes, leaves) = halves(part);
        let line = |part: f32| smooth(0., 1., part) * (wide + EDGE);
        let level = move |x: f32, _: f32| {
            let here = ((line(comes) - x) / EDGE).clamp(0., 1.);
            here.min(1. - ((line(leaves) - x) / EDGE).clamp(0., 1.))
        };
        sheet.paint(painter, aside, level);
    };
    toss(SPACE, draw, |_, _| {}, window, cx);
}

fn whole(wide: f32, high: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(0.), px(0.)), size(px(wide), px(high)))
}

/// The four parts of `all` that are not `aside`.
fn around(all: Bounds<Pixels>, aside: Option<Bounds<Pixels>>) -> [Bounds<Pixels>; 4] {
    let Some(aside) = aside.map(|aside| aside.intersect(&all)).filter(|aside| !aside.is_empty()) else {
        return [all, Bounds::default(), Bounds::default(), Bounds::default()];
    };
    let part = |left, top, right, bottom| Bounds::from_corners(point(left, top), point(right, bottom));
    [
        part(all.left(), all.top(), all.right(), aside.top()),
        part(all.left(), aside.top(), aside.left(), aside.bottom()),
        part(aside.right(), aside.top(), all.right(), aside.bottom()),
        part(all.left(), aside.bottom(), all.right(), all.bottom()),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_points_cover_all_when_the_page_changes() {
        for (whole, turns) in [(THEME, THEME_TURNS), (SPACE, SPACE_TURNS)] {
            assert_eq!(halves(turns.as_secs_f32() / whole), (1., 0.));
        }
        assert_eq!((halves(0.), halves(1.)), ((0., 0.), (1., 1.)));
    }

    #[test]
    fn the_points_that_turn_back_never_cover_the_window() {
        assert_eq!((way(0.3, None), way(0.9, None)), (0.3, 0.9));
        assert_eq!([0.2, 0.3, 0.4, 0.9].map(|part| (way(part, Some(0.2)) * 10.).round()), [2., 1., 0., 0.]);
    }

    #[test]
    fn the_part_aside_has_no_points_and_the_rest_has_them_all() {
        let area = |part: &Bounds<Pixels>| f32::from(part.size.width) * f32::from(part.size.height);
        let all = whole(900., 600.);
        let aside = Bounds::new(point(px(0.), px(44.)), size(px(260.), px(84.)));
        let parts = around(all, Some(aside));
        assert_eq!(parts.iter().map(area).sum::<f32>(), area(&all) - area(&aside));
        assert!(parts.iter().all(|part| part.intersect(&aside).is_empty()));
        assert_eq!(around(all, None)[0], all);

        let page = Bounds::new(point(px(260.), px(44.)), size(px(640.), px(556.)));
        let sheet = Sheet { page: Some(page), pane: gpui_kit::red(), around: gpui_kit::blue() };
        let parts = sheet.parts(all, Some(aside));
        assert_eq!(parts.iter().map(|(part, _)| area(part)).sum::<f32>(), area(&all) - area(&aside));
        assert!(parts.iter().all(|(part, color)| (*part == page) == (*color == gpui_kit::red())), "{parts:?}");
    }
}
