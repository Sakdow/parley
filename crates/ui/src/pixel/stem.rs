//! The branch in the margin of a conversation, from its first change to its merge. The rows have different
//! heights, so each one draws its own part, with its points at even distances.

use super::{
    Painter,
    branch::{APART, BEND, LINE},
    mix,
};
use gpui_kit::{App, Bounds, IntoElement, Pixels, Window, canvas, prelude::*, px};

/// The width of the margin, and the free space that the branch needs at the left of the text.
const WIDE: f32 = 30.;
const NEEDS: f32 = 34.;
/// The middle of the icon of a line, from the top of its row.
pub const STEM_MIDDLE: f32 = 15.;
/// From a line of a row to its next one.
pub const STEM_LINE: f32 = 32.;
/// An open branch fades at its end.
const FADES: f32 = 60.;
/// How far the light of a merge shows.
const GLOWS: f32 = 46.;
/// The seconds that the light stays on the last event, and the ones of a merged branch to become quiet.
const STAYS: f32 = 0.3;
const SETTLES: f32 = 0.5;
/// The name of the row where the branch joins its base.
pub const STEM_JOINS: &str = "stem-joins";
const POINT: f32 = 3.;
const EVENT: f32 = 7.;

/// The part of a branch that a row of the conversation draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stem {
    /// The first change.
    Starts,
    /// A row that is not an event of the branch.
    Passes,
    Event,
    /// The merge.
    Joins,
}

/// The light of a merge, on its way down. The places are in the window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StemLight {
    pub from: f32,
    pub to: f32,
    /// The seconds since the merge, and the ones that the way takes.
    pub gone: f32,
    pub secs: f32,
}

impl StemLight {
    /// The seconds that a light needs for this way.
    pub fn time(way: f32) -> f32 {
        (0.35 + way.max(0.) / 700.).min(1.1)
    }

    /// The branch does not move any more.
    pub fn is_over(&self) -> bool {
        self.gone >= self.secs + SETTLES
    }

    pub fn is_on_its_way(&self) -> bool {
        self.gone < self.secs
    }

    fn head(&self) -> f32 {
        mix(self.from, self.to, (self.gone / self.secs).min(1.))
    }

    fn near(&self, y: f32, far: f32) -> f32 {
        (1. - (y - self.head()).abs() / far).max(0.)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StemRow {
    pub part: Stem,
    /// The branch is open and this row is the last one.
    pub is_last: bool,
    pub is_merged: bool,
    /// Where the branch passes, from the top of the row: the middle of the icon.
    pub middle: f32,
    /// The lines of the row, when each one is an event.
    pub lines: usize,
    /// The space between this row and the next one.
    pub below: f32,
    pub light: Option<StemLight>,
}

/// A point of a row: its middle, its side and its light.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Dot {
    x: f32,
    y: f32,
    side: f32,
    light: f32,
}

fn dots(part: Stem, is_last: bool, middle: f32, high: f32) -> Vec<Dot> {
    let line = LINE as f32;
    let dot = |x: f32, y: f32| Dot { x, y, side: POINT, light: 1. };
    let along = |from: f32, to: f32| {
        let count = ((to - from) / APART as f32).round().max(0.) as usize;
        let apart = (to - from) / count.max(1) as f32;
        (0..count).map(move |at| dot(line, from + (at as f32 + 0.5) * apart))
    };
    let bend = |up: f32| BEND.into_iter().map(move |(x, y)| dot(x as f32, middle + y as f32 * up));
    let reach = BEND.last().map_or(0., |(_, y)| *y as f32) + APART as f32 / 2.;
    let mut dots: Vec<Dot> = match part {
        Stem::Starts => bend(1.).chain(along(middle + reach, high)).collect(),
        Stem::Joins => along(0., middle - reach).chain(bend(-1.)).collect(),
        Stem::Passes => along(0., high).collect(),
        Stem::Event => along(0., middle).chain(along(middle, high)).collect(),
    };
    if is_last {
        let whole = if part == Stem::Passes { high } else { high - middle };
        for dot in &mut dots {
            dot.light = ((high - dot.y) / whole.clamp(1., FADES)).min(1.);
        }
    }
    if part == Stem::Event {
        dots.push(Dot { side: EVENT, ..dot(line, middle) });
    }
    dots
}

/// The part of the branch at the left of a row. Put it in the row of the text. A page without a margin has no branch.
pub fn stem(row: StemRow) -> impl IntoElement {
    let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, cx: &mut App| {
        let page = window.content_mask().bounds;
        if f32::from(bounds.right() - page.left()) < NEEDS {
            return;
        }
        let (left, top) = (f32::from(bounds.left()).round(), f32::from(bounds.top()).round());
        let seen = f32::from(page.top()) - EVENT..f32::from(page.bottom()) + EVENT;
        let mut painter = Painter::new(window, cx);
        let colors = painter.colors();
        let settled = row.light.map_or(1., |light| ((light.gone - light.secs) / SETTLES).clamp(0., 1.));
        let quiet = if row.is_merged { mix(1., 0.6, settled) } else { 1. };
        let high = f32::from(bounds.size.height);
        let events = (1..row.lines).map(|line| row.middle + line as f32 * STEM_LINE).filter(|y| *y < high);
        let events = events.map(|y| Dot { x: LINE as f32, y, side: EVENT, light: 1. });
        for dot in dots(row.part, row.is_last, row.middle, high).into_iter().chain(events) {
            let y = top + dot.y;
            if !seen.contains(&y) {
                continue;
            }
            let is_event = dot.side == EVENT;
            let (mut side, mut light, mut near) = (dot.side, dot.light, 0.);
            if let Some(way) = row.light {
                let glows = if is_event { way.gone < way.secs + STAYS } else { way.is_on_its_way() };
                near = if glows { way.near(y, GLOWS) } else { 0. };
                light *= if way.is_on_its_way() && y > way.head() && !is_event { 0.45 } else { 1. };
            }
            if is_event {
                side += if near > 0.3 { 2. } else { 0. };
            } else {
                light = (light * quiet).max(near);
            }
            let color = if near > if is_event { 0.3 } else { 0.5 } { colors.text_strong } else { colors.hues.violet };
            painter.square(left + dot.x - side / 2., y - side / 2., side, color, light);
        }
    };
    canvas(|_, _, _| (), paint).absolute().top_0().left(px(-WIDE)).w(px(WIDE)).bottom(px(-row.below))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROW: f32 = 32.;

    /// The heights of the points, from the top of the first row.
    fn line(rows: &[(Stem, f32)]) -> Vec<f32> {
        let mut top = 0.;
        let mut all = Vec::new();
        for (part, high) in rows {
            all.extend(
                dots(*part, false, STEM_MIDDLE, *high)
                    .into_iter()
                    .filter(|dot| dot.side == POINT)
                    .map(|dot| top + dot.y),
            );
            top += high;
        }
        all.sort_by(f32::total_cmp);
        all
    }

    #[test]
    fn the_points_stay_at_even_distances_from_a_row_to_the_next_one() {
        let rows =
            [(Stem::Starts, ROW), (Stem::Event, ROW), (Stem::Passes, 87.3), (Stem::Event, 46.), (Stem::Joins, ROW)];
        let points = line(&rows);
        for pair in points.windows(2) {
            let apart = pair[1] - pair[0];
            assert!((0. ..=6.6).contains(&apart), "{apart} between {pair:?}");
        }
    }

    #[test]
    fn the_branch_leaves_an_icon_and_comes_back_to_one() {
        let starts = dots(Stem::Starts, false, STEM_MIDDLE, ROW);
        assert!(starts.iter().all(|dot| dot.y >= STEM_MIDDLE), "{starts:?}");
        let joins = dots(Stem::Joins, false, STEM_MIDDLE, ROW);
        assert!(joins.iter().all(|dot| dot.y <= STEM_MIDDLE), "{joins:?}");
        assert_eq!(starts.iter().map(|dot| dot.x as i32).max(), joins.iter().map(|dot| dot.x as i32).max());
    }

    #[test]
    fn an_open_branch_fades_in_its_last_row() {
        for part in [Stem::Starts, Stem::Event, Stem::Passes] {
            let dots = dots(part, true, STEM_MIDDLE, 80.);
            let line = dots.iter().filter(|dot| dot.side == POINT).max_by(|one, two| one.y.total_cmp(&two.y));
            assert!(line.is_some_and(|dot| dot.light < 0.1), "{part:?}: {dots:?}");
        }
    }

    #[test]
    fn the_light_goes_down_and_then_the_branch_rests() {
        let light = |gone| StemLight { from: 100., to: 450., gone, secs: StemLight::time(350.) };
        assert!(light(0.).head() < light(0.4).head());
        assert_eq!(light(2.).head(), 450.);
        assert!(light(0.4).is_on_its_way() && !light(0.4).is_over());
        assert!(light(2.).is_over());
        assert_eq!(StemLight::time(10_000.), 1.1);
    }
}
