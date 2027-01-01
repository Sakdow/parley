//! The limits of the account: a gauge made of points, and the night sea where the owl waits for the limit to end.

use super::{
    Bitmap, Drawn, Next, Now, coarse, fine, hash, ink, mix, noise,
    owl::{self, Mood, Shape},
    smooth,
};
use crate::motion::ease_out;
use gpui_kit::Hsla;
use std::time::Duration;

/// What the limit does to the work now.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Limit {
    /// Claude can work.
    #[default]
    Open,
    /// Claude waits for the end of the limit. The part of the wait that is over, from 0 to 1.
    Waits(f32),
    /// The credits of the account pay for the work.
    Paid,
    /// The same, with the amount. Each new amount sends a crest along the drawing.
    Spends(u64),
}

impl Limit {
    pub fn is_reached(self) -> bool {
        self != Self::Open
    }

    fn is_paid(self) -> bool {
        matches!(self, Self::Paid | Self::Spends(_))
    }

    fn is_same_kind(self, other: Self) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GaugeFacts {
    /// In points. A gauge of more than 100 points is the large one, of a panel.
    pub width: usize,
    /// The part of the limit that is used, from 0 to 1.
    pub used: f32,
    /// The use is over the alert of the user.
    pub is_high: bool,
    pub limit: Limit,
}

/// The sizes of a gauge, in cells of two points: its rows, and the points over it and under it for what jumps out.
struct Size {
    rows: i32,
    over: i32,
    under: i32,
}

impl GaugeFacts {
    fn is_large(self) -> bool {
        self.width > 100
    }

    fn sizes(self) -> Size {
        if self.is_large() { Size { rows: 3, over: 20, under: 6 } } else { Size { rows: 2, over: 16, under: 8 } }
    }

    /// The points over the bar, so that a page can put the bar on the line of a text.
    pub fn over(self) -> f32 {
        self.sizes().over as f32
    }

    /// The points under the bar.
    pub fn under(self) -> f32 {
        self.sizes().under as f32
    }
}

const CELL: i32 = 2;
/// The seconds of the wave that empties the gauge at the end of a limit.
const BACK: f32 = 1.5;

pub struct Gauge {
    was: GaugeFacts,
    /// When the limit changed.
    since: f32,
    /// The last use before the change.
    from: f32,
    /// When the limit ended, and the edge of the gauge at this time.
    freed: Option<(f32, GaugeFacts)>,
    /// When the amount changed.
    spent: Option<f32>,
}

impl Drawn for Gauge {
    type Facts = GaugeFacts;
    const ALWAYS: bool = true;

    fn new(facts: &GaugeFacts) -> Self {
        Self { was: *facts, since: -99., from: facts.used, freed: None, spent: None }
    }

    fn size(facts: &GaugeFacts) -> (usize, usize) {
        let Size { rows, over, under } = facts.sizes();
        (facts.width, (over + rows * CELL + under) as usize)
    }

    fn draw(&mut self, facts: &GaugeFacts, now: &Now, out: &mut Bitmap) -> Next {
        if *facts != self.was {
            if !facts.limit.is_same_kind(self.was.limit) {
                self.from = self.was.used;
                self.since = now.t;
                self.freed = (!facts.limit.is_reached() && !now.still).then_some((now.t, self.was));
                self.spent = None;
            } else if facts.limit.is_paid() && facts.limit != self.was.limit {
                self.spent = Some(now.t);
            }
            self.was = *facts;
        }
        self.freed = self.freed.filter(|(at, _)| now.t - at < BACK);
        let Size { rows, over, .. } = facts.sizes();
        let count = facts.width as i32 / CELL;
        let (large, wide) = (facts.is_large(), count as f32);
        let at = if now.still { 99. } else { now.t - self.since };
        let back = self.freed.map(|(freed, _)| now.t - freed);
        let c = now.colors;
        let (signal, strong, claude, empty) = (ink(c.signal), ink(c.text_strong), ink(c.claude), ink(c.line_strong));
        let hot = facts.is_high || facts.limit.is_reached();
        let own = if hot { signal } else { strong };
        let old = self.freed.map(|(_, was)| if was.is_high || was.limit.is_reached() { signal } else { strong });
        let rush = ease_out((at / 0.5).min(1.));
        let level = match facts.limit {
            Limit::Open => facts.used,
            Limit::Waits(_) | Limit::Paid | Limit::Spends(_) if at < 0.9 => mix(self.from, 1., rush),
            Limit::Waits(part) => 1. - part,
            Limit::Paid | Limit::Spends(_) => 1.,
        };
        let edge = level.clamp(0., 1.) * wide;
        let wave = back.map(|back| ease_out((back / 0.8).min(1.)) * (wide + 26.) - 6.);
        let mut crests = Vec::new();
        if facts.limit.is_reached() && at < 0.9 {
            crests.push((mix(-6., wide + 14., (at / 0.75).min(1.)), 1.));
        }
        crests.extend(self.spent.map(|spent| ((now.t - spent) / 0.62 * (wide + 12.) - 4., 1.)));
        crests.extend(wave.map(|wave| (wave, 1.25)));
        let (reach, high) = if large { (11., 4.) } else { (6., 3.4) };
        let mut cell = |x: i32, y: i32, color, light: f32| out.square(x * CELL, over + y * CELL, CELL, color, light);
        for x in 0..count {
            let lift = crests.iter().fold(0_f32, |lift, (crest, strength)| {
                lift.max(smooth(0., 1., 1. - (x as f32 - crest).abs() / reach) * strength)
            });
            let up = (lift * high).round() as i32;
            for y in -up..0 {
                let part = 1. + y as f32 / (up + 1) as f32;
                if y == -up || part > fine(x, y + 11) {
                    cell(x, y, if back.is_some() { claude } else { own }, 0.35 + 0.65 * part);
                }
            }
            // Behind the wave of the end, the gauge already shows the new use.
            let is_old = wave.is_some_and(|wave| x as f32 >= wave - 1.);
            for y in 0..rows {
                let soft = match facts.limit {
                    Limit::Waits(_) if !now.still => (edge - x as f32) / if large { 14. } else { 6. },
                    _ if (x as f32) < edge => 1.,
                    _ => 0.,
                };
                let color = match (is_old, old) {
                    (true, Some(old)) => old,
                    _ if soft > fine(x, y + 9) * 0.98 => own,
                    _ => empty,
                };
                cell(x, y, color, 1.);
                if facts.limit.is_paid() && !now.still {
                    let run =
                        0.5 + 0.5 * ((x as f32 - now.t * 17.) * if large { 0.16 } else { 0.34 } + y as f32 * 0.5).sin();
                    if run * run * 0.5 > fine(x, y) {
                        cell(x, y, strong, 1.);
                    }
                }
            }
        }
        if now.still {
            return Next::Still;
        }
        if matches!(facts.limit, Limit::Waits(_)) && at > 0.7 {
            // The points of the time that goes fly away from the edge.
            let (spread, far, rise) = if large { (12., 16., 4.5) } else { (5., 8., 7.) };
            for k in 0..if large { 11 } else { 6 } {
                let life = now.t * (0.34 + 0.2 * hash(k, 2)) + hash(k, 5);
                let part = life.fract();
                let x = edge - 1. - hash(k, life as i32) * spread + part * part * far;
                let y = -part * rise + (part * 6. + k as f32).sin() * 0.6;
                cell(x.round() as i32, y.round() as i32, own, (1. - part) * 0.9);
            }
        }
        if let Some(back) = back {
            let rise = if large { 5. } else { 7. };
            for k in 0..if large { 26 } else { 12 } {
                let x = hash(k, 3) * wide;
                let part = (back - x / (wide + 26.) * 0.7) / 0.8;
                if (0.0..1.).contains(&part) {
                    let up = (part * rise * (0.5 + hash(k, 9))).round() as i32;
                    let color = if k % 3 == 0 { strong } else { claude };
                    cell((x + (hash(k, 7) - 0.3) * 8. * part).round() as i32, -up, color, 1. - part);
                }
            }
        }
        match facts.limit {
            Limit::Open if back.is_none() => Next::Still,
            _ => Next::SMOOTH,
        }
    }
}

/// The place where the owl waits: it sleeps over a calm sea. With credits it is awake and the sea runs.
pub struct NightSea {
    warm: f32,
    run: f32,
    x: f32,
    was: Limit,
    freed: Option<f32>,
    /// When the amount changed.
    spent: Option<f32>,
}

/// The eyes of the owl, where its waves start.
const EYES: [(f32, f32); 2] = [(147., 38.), (173., 38.)];
const SEA: (usize, usize) = (320, 104);
/// The corner of the owl.
const OWL: (i32, i32) = (128, 16);

impl NightSea {
    fn sky(&self, now: &Now, away: f32, come: f32, out: &mut Bitmap) {
        let c = now.colors;
        if !now.dark {
            let color = ink(c.line_strong);
            for y in 6..66 {
                for x in 0..SEA.0 as i32 {
                    let (u, v) = (x as f32, y as f32);
                    let cloud = 0.62
                        * smooth(0.52, 0.86, noise(u * 0.016 - now.t * 0.03, v * 0.055 + 4.))
                        * smooth(44., 84., (u - 160.).abs())
                        * (1. - smooth(44., 66., v));
                    if cloud * away * come > fine(x, y) {
                        out.set(x, y, color, 0.86);
                    }
                }
            }
            return;
        }
        for k in 0..34 {
            let (x, y) = ((hash(k, 1) * SEA.0 as f32) as i32, (hash(k, 2) * 62.) as i32);
            let blink = if now.still { 0. } else { 0.2 * (now.t * (0.6 + hash(k, 4)) + k as f32).sin() };
            let light = (0.16 + 0.34 * hash(k, 3) + blink).clamp(0., 1.) * away * come;
            out.square(x, y, if k % 5 == 0 { 2 } else { 1 }, ink(c.text_strong), light);
        }
    }

    /// The sea, a far swell behind a near one.
    fn sea(&self, now: &Now, low: f32, come: f32, out: &mut Bitmap) {
        let (soft, claude) = (ink(now.colors.text_soft), ink(now.colors.claude));
        let (calm, strong) = (super::blend(soft, claude, self.warm), ink(now.colors.text_strong));
        // A payment crosses the sea as one high wave.
        let paid = self.spent.filter(|_| !now.still).map(|spent| (now.t - spent) / 0.9 * (SEA.0 as f32 + 90.) - 45.);
        for x in 0..SEA.0 as i32 {
            let p = x as f32 - self.x;
            let near = paid.map_or(0., |paid| (1. - (x as f32 - paid).abs() / 46.).max(0.));
            let lift = near * near * (3. - 2. * near) * 9.;
            for (far, strength) in [(true, 0.5), (false, 1.)] {
                let swell = match far {
                    true => 21. + 4.2 * (p * 0.026 + 2.1).sin() + 2. * (p * 0.069).sin(),
                    false => 15. + 3.8 * (p * 0.036).sin() + 1.8 * (p * 0.015 + 0.8).sin(),
                };
                let high = come * low * (swell + lift * if far { 0.6 } else { 1. });
                let color = if near > 0.3 && !far { strong } else { calm };
                let top = high.round() as i32;
                for y in 1..=top {
                    let part = y as f32 / high;
                    let light = match y == top {
                        true => 1.,
                        false => part.powf(1.8) * if far { 0.26 } else { 0.6 } + 0.06,
                    };
                    if light > fine(x + if far { 2 } else { 0 }, y) {
                        let own = if y == top { 1. } else { 0.4 + 0.5 * part };
                        out.set(x, SEA.1 as i32 - y, color, strength * own);
                    }
                }
            }
        }
    }

    /// The waves that clear the sky at the end of the limit.
    fn waves(now: &Now, back: f32, voices: [super::Ink; 2], out: &mut Bitmap) {
        for y in (0..SEA.1 as i32).step_by(2) {
            for x in (0..SEA.0 as i32).step_by(2) {
                let side = usize::from(x >= SEA.0 as i32 / 2);
                let far = (x as f32 - EYES[side].0).hypot(y as f32 - EYES[side].1);
                let light = [1., 0.6, 0.35].into_iter().enumerate().fold(0_f32, |light, (k, strength)| {
                    let radius = (back - k as f32 * 0.2) * 210.;
                    if radius <= 0. {
                        return light;
                    }
                    let near = (1. - (far - radius).abs() / 7.).max(0.);
                    light.max(near * (1.25 - radius / 210.).clamp(0., 1.) * strength)
                });
                if !now.still && light > coarse(x / 2, y / 2) {
                    out.square(x, y, 2, voices[side], 0.82);
                }
            }
        }
    }
}

impl Drawn for NightSea {
    type Facts = Limit;

    fn new(limit: &Limit) -> Self {
        let waits = matches!(limit, Limit::Waits(_));
        let run = if waits { 7. } else { 44. };
        Self { warm: f32::from(!waits), run, x: 0., was: *limit, freed: None, spent: None }
    }

    fn size(_: &Limit) -> (usize, usize) {
        SEA
    }

    fn draw(&mut self, limit: &Limit, now: &Now, out: &mut Bitmap) -> Next {
        if !limit.is_same_kind(self.was) {
            self.freed = (!limit.is_reached()).then_some(now.t);
            self.spent = None;
        } else if limit.is_paid() && *limit != self.was {
            self.spent = Some(now.t);
        }
        self.was = *limit;
        let waits = matches!(limit, Limit::Waits(_));
        let step = |value: f32, goal: f32, speed: f32| match now.still {
            true => goal,
            false => value + (goal - value).clamp(-now.dt / speed, now.dt / speed),
        };
        self.warm = step(self.warm, f32::from(!waits), 0.5);
        self.run = step(
            self.run,
            match limit {
                Limit::Waits(_) => 7.,
                Limit::Paid | Limit::Spends(_) => 44.,
                Limit::Open => 22.,
            },
            0.02,
        );
        self.x += now.dt * self.run;
        let come = if now.still { 1. } else { (now.t / 0.5).min(1.) };
        let back = match (self.freed, now.still) {
            (None, _) => None,
            (Some(_), true) => Some(9.),
            (Some(at), false) => Some(now.t - at),
        };
        let away = back.map_or(1., |back| (1. - (back - 0.2) * 1.6).clamp(0., 1.));
        let low = back.map_or(1., |back| 1. - 0.62 * smooth(0.5, 1.4, back));
        self.sky(now, away, come, out);
        self.sea(now, low, come, out);
        let voices = owl::voices(now);
        if let Some(back) = back {
            Self::waves(now, back, voices, out);
        }
        let mood = match back {
            _ if waits => Mood::Sleeps,
            Some(back) if back < 0.3 => Mood::Sleeps,
            Some(_) if !now.still => Mood::Talks,
            _ => Mood::Awake,
        };
        let float = if waits && !now.still { ((now.t * 1.5).sin() * 1.4).round() as i32 } else { 0 };
        let t = if now.still { 1. } else { now.t + 1. };
        owl::paint(out, (OWL.0, OWL.1 + float), Shape::cells_of(3), (mood, t), (0., 0.), voices, |_| 1.);
        Next::SMOOTH
    }
}

/// The points of a bar that empties: the time to undo something, or the part of a work that is left.
pub struct Drain;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrainFacts {
    pub width: usize,
    /// The seconds from full to empty.
    pub seconds: f32,
    pub color: Option<Hsla>,
}

impl Drawn for Drain {
    type Facts = DrainFacts;
    const TIMED: bool = true;

    fn new(_: &DrainFacts) -> Self {
        Self
    }

    fn size(facts: &DrainFacts) -> (usize, usize) {
        (facts.width / 2 * 2, 4)
    }

    fn draw(&mut self, facts: &DrainFacts, now: &Now, out: &mut Bitmap) -> Next {
        let count = facts.width as i32 / CELL;
        // Without motion the bar loses one second at a time.
        let t = if now.still { now.t.floor() } else { now.t };
        let part = (t / facts.seconds).min(1.);
        let edge = (1. - part) * count as f32;
        let color = ink(facts.color.unwrap_or(now.colors.text_strong));
        for x in 0..count {
            for y in 0..2 {
                let lit = (edge - x as f32) / 5. > fine(x, y);
                let own = if lit { color } else { ink(now.colors.line_strong) };
                out.square(x * CELL, y * CELL, CELL, own, 1.);
            }
        }
        match part < 1. {
            true if now.still => Next::After(Duration::from_secs_f32(1.02 - now.t.fract())),
            true => Next::SMOOTH,
            false => Next::Still,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Edition, Palette};

    fn now(t: f32, dt: f32) -> Now {
        Now {
            t,
            dt,
            still: false,
            away: false,
            dark: true,
            colors: Palette::dark(),
            edition: Edition::Release,
            mouse: None,
            hover: false,
        }
    }

    fn lit(out: &Bitmap, color: Hsla) -> usize {
        out.data().as_chunks::<4>().0.iter().filter(|point| point[..3] == ink(color) && point[3] == 255).count()
    }

    #[test]
    fn a_gauge_shows_its_use_and_moves_only_at_a_limit() {
        let c = Palette::dark();
        let calm = GaugeFacts { width: 48, used: 0.5, is_high: false, limit: Limit::Open };
        let mut gauge = Gauge::new(&calm);
        let (width, height) = Gauge::size(&calm);
        let mut out = Bitmap::new(width, height);
        assert_eq!(gauge.draw(&calm, &now(1., 0.), &mut out), Next::Still);
        assert_eq!(lit(&out, c.text_strong), 12 * 2 * 4);

        let high = GaugeFacts { used: 0.8, is_high: true, ..calm };
        out.clear();
        assert_eq!(gauge.draw(&high, &now(1.1, 0.1), &mut out), Next::Still);
        assert!(lit(&out, c.signal) > 0 && lit(&out, c.text_strong) == 0);

        let waits = GaugeFacts { limit: Limit::Waits(0.5), ..high };
        assert_eq!(gauge.draw(&waits, &now(1.2, 0.1), &mut out), Next::SMOOTH);
        assert_eq!(gauge.draw(&calm, &now(9., 0.1), &mut out), Next::SMOOTH);
        assert_eq!(gauge.draw(&calm, &now(9. + BACK, 0.1), &mut out), Next::Still);
    }

    #[test]
    fn a_new_amount_raises_a_crest_over_the_gauge_and_the_same_one_does_not() {
        let paid = |amount| GaugeFacts { width: 48, used: 1., is_high: true, limit: Limit::Spends(amount) };
        let over = |gauge: &mut Gauge, amount, t| {
            let (width, height) = Gauge::size(&paid(amount));
            let mut out = Bitmap::new(width, height);
            gauge.draw(&paid(amount), &now(t, 0.1), &mut out);
            let above = width * 4 * paid(amount).over() as usize;
            out.data()[..above].as_chunks::<4>().0.iter().filter(|point| point[3] > 0).count()
        };
        let mut gauge = Gauge::new(&paid(1_240));
        assert_eq!(over(&mut gauge, 1_240, 1.), 0);
        over(&mut gauge, 1_310, 2.);
        assert!(over(&mut gauge, 1_310, 2.3) > 0);
        assert_eq!(over(&mut gauge, 1_310, 4.), 0, "the crest left the gauge");
    }
}
