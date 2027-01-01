//! A picture that the user gives develops as a photo does: paper, ink, greys, a few colors, then the picture. It starts
//! where the user dropped it.

use super::{Bitmap, Drawn, Ink, Next, Now, blend, coarse, ink, smooth, view::card};
use crate::motion::ease_out;
use gpui_kit::RenderImage;
use image::{RgbaImage, imageops};
use std::sync::Arc;

/// The size of a picture that is alone.
pub const WIDE: usize = 224;
pub const HIGH: usize = 140;
/// One point in four, on each side, for a picture on the line of its name.
const SMALL: usize = 4;
/// The picture for the end has more pixels, for a dense screen.
const DENSE: u32 = 2;
/// The seconds until the picture is there, the wait before it starts, and the seconds until it is gone.
const LASTS: f32 = 2.4;
const WAITS: f32 = 0.08;
const LEAVES: f32 = 0.2;
/// The part of the time that opens the paper from the place of the drop.
const OPENS: f32 = 0.15;
/// The part of a pass in which its line goes down.
const GOES: f32 = 0.76;

const PAPER: Ink = [243, 241, 236];
const INK: Ink = [22, 24, 27];
/// What each pass before the picture makes of it, and the side of its squares.
const PASSES: [(Pass, usize); 5] =
    [(Pass::Ink, 5), (Pass::Ink, 4), (Pass::Greys, 4), (Pass::Colors(58.), 3), (Pass::Colors(40.), 2)];
/// The colors that a pass of colors takes from the picture.
const COLORS: usize = 9;
const ROUNDS: usize = 7;
/// The darkest and the lightest part of the picture that the levels leave out.
const TAIL: f32 = 0.03;

#[derive(Clone, Copy)]
enum Pass {
    Ink,
    Greys,
    /// The number is how far a point can go from its color, so that two colors mix.
    Colors(f32),
}

/// A picture and its passes, ready to draw.
pub struct Shot {
    passes: Vec<Vec<Ink>>,
    /// The picture for the end, as the graphics card takes it.
    pub image: Arc<RenderImage>,
}

impl PartialEq for Shot {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.image, &other.image)
    }
}

impl Shot {
    /// Cuts the picture to its frame and makes its passes. It runs on the background pool.
    #[tracing::instrument(name = "picture.passes", skip_all)]
    pub fn of(source: &RgbaImage) -> Self {
        let dense = cut(source, WIDE as u32 * DENSE, HIGH as u32 * DENSE);
        let small = imageops::thumbnail(&dense, WIDE as u32, HIGH as u32);
        let points: Vec<Ink> = small.pixels().map(|pixel| [pixel.0[0], pixel.0[1], pixel.0[2]]).collect();
        let (low, high) = levels(&points);
        let palette = palette(&points);
        let mut passes: Vec<Vec<Ink>> =
            PASSES.iter().map(|(pass, side)| develop(&points, *pass, *side, (low, high), &palette)).collect();
        passes.push(points);
        let mut dots = Bitmap::new(dense.width() as usize, dense.height() as usize);
        dots.data_mut().copy_from_slice(dense.as_raw());
        Self { passes, image: card(&dots, 1.) }
    }
}

/// The middle of the picture in a frame of this size, on paper where it is clear.
fn cut(source: &RgbaImage, width: u32, height: u32) -> RgbaImage {
    let (own_width, own_height) = (source.width().max(1), source.height().max(1));
    let scale = (width as f32 / own_width as f32).max(height as f32 / own_height as f32);
    let part = |whole: u32, frame: u32| ((frame as f32 / scale).round() as u32).clamp(1, whole);
    let (wide, high) = (part(own_width, width), part(own_height, height));
    let view = imageops::crop_imm(source, (own_width - wide) / 2, (own_height - high) / 2, wide, high).to_image();
    let mut out = match wide > width * 2 {
        true => imageops::thumbnail(&view, width, height),
        false => imageops::resize(&view, width, height, imageops::FilterType::Triangle),
    };
    for pixel in out.pixels_mut() {
        let [red, green, blue, alpha] = pixel.0;
        let [red, green, blue] = blend(PAPER, [red, green, blue], f32::from(alpha) / 255.);
        pixel.0 = [red, green, blue, 255];
    }
    out
}

fn light([red, green, blue]: Ink) -> f32 {
    (f32::from(red) * 0.3 + f32::from(green) * 0.59 + f32::from(blue) * 0.11) / 255.
}

/// The light of the darkest and of the lightest parts.
fn levels(points: &[Ink]) -> (f32, f32) {
    let mut lights: Vec<f32> = points.iter().step_by(7).map(|point| light(*point)).collect();
    lights.sort_by(f32::total_cmp);
    let at = |part: f32| lights.get((lights.len() as f32 * part) as usize).copied().unwrap_or_default();
    let (low, high) = (at(TAIL), at(1. - TAIL));
    (low, high.max(low + 0.08))
}

fn far(a: Ink, b: [f32; 3]) -> f32 {
    a.into_iter().zip(b).map(|(a, b)| (f32::from(a) - b).powi(2)).sum()
}

/// The colors that say the most about the picture.
fn palette(points: &[Ink]) -> Vec<[f32; 3]> {
    let some: Vec<Ink> = points.iter().step_by(31).copied().collect();
    let mut sorted = some.clone();
    sorted.sort_by(|a, b| light(*a).total_cmp(&light(*b)));
    let start = |at: usize| sorted.get(at * sorted.len() / COLORS + sorted.len() / COLORS / 2).copied();
    let mut colors: Vec<[f32; 3]> = (0..COLORS).filter_map(start).map(|color| color.map(f32::from)).collect();
    for _ in 0..ROUNDS {
        let mut sums = vec![([0_f32; 3], 0_f32); colors.len()];
        for point in &some {
            if let Some((sum, count)) = sums.get_mut(nearest(*point, &colors)) {
                sum.iter_mut().zip(*point).for_each(|(sum, part)| *sum += f32::from(part));
                *count += 1.;
            }
        }
        for (color, (sum, count)) in colors.iter_mut().zip(sums) {
            if count > 0. {
                *color = sum.map(|part| part / count);
            }
        }
    }
    colors
}

fn nearest(point: Ink, colors: &[[f32; 3]]) -> usize {
    let distance = |at: &usize| colors.get(*at).map_or(f32::MAX, |color| far(point, *color));
    (0..colors.len()).min_by(|a, b| distance(a).total_cmp(&distance(b))).unwrap_or_default()
}

fn develop(points: &[Ink], pass: Pass, side: usize, (low, high): (f32, f32), palette: &[[f32; 3]]) -> Vec<Ink> {
    let mut out = vec![PAPER; points.len()];
    for top in (0..HIGH).step_by(side) {
        for left in (0..WIDE).step_by(side) {
            let (x, y) = ((left + side / 2).min(WIDE - 1), (top + side / 2).min(HIGH - 1));
            let Some(point) = points.get(y * WIDE + x).copied() else { continue };
            let grain = coarse((left / side) as i32, (top / side) as i32);
            let part = ((light(point) - low) / (high - low)).clamp(0., 1.);
            let color = match pass {
                Pass::Ink if (0.5 + (part - 0.5) * 2.6).clamp(0., 1.) > grain * 0.6 + 0.2 => PAPER,
                Pass::Ink => INK,
                Pass::Greys => {
                    let step = ((smooth(0., 0.86, part) * 3. + grain).floor() / 3.).clamp(0., 1.);
                    blend(INK, PAPER, step)
                }
                Pass::Colors(mixes) => {
                    let moved = point.map(|part| (f32::from(part) + (grain - 0.5) * mixes).clamp(0., 255.) as u8);
                    palette.get(nearest(moved, palette)).map_or(point, |color| color.map(|part| part.round() as u8))
                }
            };
            for line in out.as_chunks_mut::<WIDE>().0.iter_mut().skip(top).take(side) {
                line.iter_mut().skip(left).take(side).for_each(|dot| *dot = color);
            }
        }
    }
    out
}

/// What a page says of a picture that develops.
#[derive(Clone, PartialEq)]
pub struct DevelopFacts {
    /// `None` while the file is read: the frame is empty.
    pub shot: Option<Arc<Shot>>,
    /// The place of the drop, from the corner of the picture. `None` for a picture that is there from the start.
    pub from: Option<(i32, i32)>,
    /// The user took the picture away.
    pub leaves: bool,
    /// The picture is on the line of its name.
    pub small: bool,
}

/// It covers the picture until its end, then it is clear.
pub struct Develop {
    part: f32,
    waits: f32,
}

impl Drawn for Develop {
    type Facts = DevelopFacts;
    // A file comes from another window, so this one is often not the active one.
    const ALWAYS: bool = true;

    fn new(facts: &DevelopFacts) -> Self {
        Self { part: if facts.from.is_some() && !facts.leaves { 0. } else { 1. }, waits: WAITS }
    }

    fn size(facts: &DevelopFacts) -> (usize, usize) {
        if facts.small { (WIDE / SMALL, HIGH / SMALL) } else { (WIDE, HIGH) }
    }

    fn draw(&mut self, facts: &DevelopFacts, now: &Now, out: &mut Bitmap) -> Next {
        if !facts.small {
            return self.whole(facts, now, out);
        }
        let mut whole = Bitmap::new(WIDE, HIGH);
        let next = self.whole(facts, now, &mut whole);
        let (width, points) = (out.width(), whole.data());
        for (at, point) in out.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let from = ((at / width) * WIDE + at % width) * SMALL * 4;
            if let Some(dot) = points.get(from..from + 4) {
                point.copy_from_slice(dot);
            }
        }
        next
    }
}

impl Develop {
    fn whole(&mut self, facts: &DevelopFacts, now: &Now, out: &mut Bitmap) -> Next {
        let Some(shot) = &facts.shot else {
            empty(out, now);
            return Next::Still;
        };
        if now.still {
            self.part = if facts.leaves { 0. } else { 1. };
        } else if facts.leaves {
            self.part -= now.dt / LEAVES;
        } else if self.waits > 0. && self.part < 1. {
            self.waits -= now.dt;
        } else {
            self.part += now.dt / LASTS;
        }
        self.part = self.part.clamp(0., 1.);
        match (facts.leaves, self.part) {
            (true, part) if part <= 0. => Next::Still,
            (true, part) => {
                paint(out, shot.passes.last(), |_| true);
                gone(out, 1. - part);
                Next::Frame
            }
            (false, part) if part >= 1. => Next::Still,
            (false, part) => {
                empty(out, now);
                passes(out, shot, part, facts.from.unwrap_or_default(), now);
                Next::SMOOTH
            }
        }
    }
}

/// The frame before the picture: a dashed edge and a floor of points.
fn empty(out: &mut Bitmap, now: &Now) {
    let (back, line) = (ink(now.colors.raised), ink(now.colors.line_strong));
    out.fill(0, 0, WIDE as i32, HIGH as i32, back, 1.);
    for y in (5..HIGH as i32).step_by(10) {
        for x in (5..WIDE as i32).step_by(10) {
            out.square(x, y, 1, line, 1.);
        }
    }
    for at in (0..WIDE as i32).filter(|at| at % 6 < 4) {
        out.set(at, 0, line, 1.);
        out.set(at, HIGH as i32 - 1, line, 1.);
    }
    for at in (0..HIGH as i32).filter(|at| at % 6 < 4) {
        out.set(0, at, line, 1.);
        out.set(WIDE as i32 - 1, at, line, 1.);
    }
}

/// Puts the points of a pass where `shows` says so.
fn paint(out: &mut Bitmap, pass: Option<&Vec<Ink>>, shows: impl Fn((i32, i32)) -> bool) {
    for (at, color) in pass.into_iter().flatten().enumerate() {
        let place = ((at % WIDE) as i32, (at / WIDE) as i32);
        if shows(place) {
            out.set(place.0, place.1, *color, 1.);
        }
    }
}

fn passes(out: &mut Bitmap, shot: &Shot, part: f32, (left, top): (i32, i32), now: &Now) {
    let strong = ink(now.colors.text_strong);
    let (wide, high) = (WIDE as f32, HIGH as f32);
    if part < OPENS {
        let far = (left as f32).max(wide - left as f32).hypot((top as f32).max(high - top as f32));
        let radius = ease_out(part / OPENS) * far * 1.02;
        let away = |(x, y): (i32, i32)| ((x - left) as f32).hypot((y - top) as f32);
        paint(out, shot.passes.first(), |place| away(place) < radius);
        for y in 0..HIGH as i32 {
            for x in 0..WIDE as i32 {
                if (away((x, y)) - radius).abs() < 1. {
                    out.set(x, y, strong, 1.);
                }
            }
        }
        return;
    }
    let steps = (part - OPENS) / (1. - OPENS) * PASSES.len() as f32;
    let at = (steps as usize).min(PASSES.len() - 1);
    let line = (smooth(0., 1., (steps - at as f32) / GOES) * (high + 6.)) as i32;
    paint(out, shot.passes.get(at), |(_, y)| y >= line);
    paint(out, shot.passes.get(at + 1), |(_, y)| y < line);
    for x in 0..WIDE as i32 {
        // On the paper a white line needs some ink to show.
        let color = if at < 3 && x % 6 >= 4 { INK } else { strong };
        out.fill(x, line - 2, 1, 2, color, 1.);
    }
}

/// Takes squares away, a few at a time.
fn gone(out: &mut Bitmap, part: f32) {
    const SIDE: usize = 5;
    for (y, line) in out.data_mut().as_chunks_mut::<{ WIDE * 4 }>().0.iter_mut().enumerate() {
        for (x, point) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            if coarse((x / SIDE) as i32, (y / SIDE) as i32) < part {
                point[3] = 0;
            }
        }
    }
}

/// How far a picture is while it develops: a short bar that fills with points, then goes away.
pub struct Progress {
    part: f32,
}

const BAR: (usize, usize) = (88, 4);

impl Drawn for Progress {
    /// The picture develops. False for a picture that is there from the start.
    type Facts = bool;
    const ALWAYS: bool = true;

    fn new(develops: &bool) -> Self {
        Self { part: if *develops { 0. } else { 1. } }
    }

    fn size(_: &bool) -> (usize, usize) {
        BAR
    }

    fn draw(&mut self, _: &bool, now: &Now, out: &mut Bitmap) -> Next {
        self.part += if now.still { 1. } else { now.dt / (LASTS + WAITS) };
        if self.part >= 1. {
            return Next::Still;
        }
        let (back, full) = (ink(now.colors.line_strong), ink(now.colors.text_strong));
        let done = self.part * BAR.0 as f32;
        for y in (0..BAR.1 as i32).step_by(2) {
            for x in (0..BAR.0 as i32).step_by(2) {
                let light = (done - x as f32) / 12.;
                let is_full = light > coarse(x / 2, y / 2);
                out.square(x, y, 2, if is_full { full } else { back }, 1.);
            }
        }
        Next::SMOOTH
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Edition, Palette};
    use image::Rgba;

    fn now(dt: f32) -> Now {
        let (colors, edition) = (Palette::dark(), Edition::Release);
        Now { t: 0., dt, still: false, away: false, dark: true, colors, edition, mouse: None, hover: false }
    }

    /// Dark on the left, light on the right.
    fn shot() -> Arc<Shot> {
        let source = RgbaImage::from_fn(300, 100, |x, _| {
            let light = (x * 255 / 300) as u8;
            Rgba([light, light / 2, 255 - light, 255])
        });
        Arc::new(Shot::of(&source))
    }

    #[test]
    fn the_first_passes_have_two_colors_and_the_last_one_is_the_picture() {
        let shot = shot();
        assert_eq!(shot.passes.len(), PASSES.len() + 1);
        assert!(shot.passes[0].iter().all(|point| *point == PAPER || *point == INK));
        assert!(shot.passes[0].contains(&PAPER) && shot.passes[0].contains(&INK));
        let mut colors = shot.passes[3].clone();
        colors.sort_unstable();
        colors.dedup();
        assert!((2..=COLORS).contains(&colors.len()), "{}", colors.len());
    }

    #[test]
    fn a_picture_develops_from_the_drop_then_shows_the_one_under_it() {
        let facts = DevelopFacts { shot: Some(shot()), from: Some((10, 10)), leaves: false, small: false };
        let (mut develop, mut out) = (Develop::new(&facts), Bitmap::new(WIDE, HIGH));
        for _ in 0..8 {
            develop.draw(&facts, &now(0.02), &mut out);
        }
        assert_eq!(out.opacity(200, 130), 1., "the frame hides the picture");
        let mut out = Bitmap::new(WIDE, HIGH);
        let next = develop.draw(&facts, &now(LASTS), &mut out);
        assert_eq!((next, out.opacity(10, 10)), (Next::Still, 0.));
    }

    #[test]
    fn a_picture_that_the_user_removes_goes_away_fast() {
        for from in [None, Some((10, 10))] {
            let facts = DevelopFacts { shot: Some(shot()), from, leaves: true, small: false };
            let (mut develop, mut out) = (Develop::new(&facts), Bitmap::new(WIDE, HIGH));
            assert_eq!(develop.draw(&facts, &now(0.05), &mut out), Next::Frame);
            let count =
                |clear: bool| out.data().as_chunks::<4>().0.iter().filter(|point| (point[3] == 0) == clear).count();
            assert!(count(true) > 0 && count(false) > count(true));
            let mut out = Bitmap::new(WIDE, HIGH);
            assert_eq!(develop.draw(&facts, &now(LEAVES), &mut out), Next::Still);
        }
    }

    #[test]
    fn a_very_long_picture_and_a_single_pixel_fit_the_frame() {
        for (width, height) in [(1, 1), (4000, 3), (3, 4000)] {
            let shot = Shot::of(&RgbaImage::from_pixel(width, height, Rgba([9, 9, 9, 0])));
            assert_eq!(shot.passes[5][0], PAPER, "a clear picture is on paper");
        }
    }
}
