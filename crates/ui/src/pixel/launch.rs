//! The owl that opens the app. It takes shape over the window with closed eyes, its eyes open, their waves clear the
//! view, and it flies to its place in the top bar. The page is under a veil from the first picture, and it takes the
//! clicks.

use super::{
    Painter, hash, mix, owl,
    owl::{Cell, HIGH, Part, WIDE},
    smooth, spot_of,
};
use crate::{Edition, motion};
use gpui_kit::{
    App, Bounds, Context, EventEmitter, Hsla, Pixels, TestSupportExt as _, Window, canvas, div, point, prelude::*, px,
    size,
};
use std::time::Instant;

/// The name of the [`super::spot`] where the owl lands.
pub const HOME: &str = "home";

/// The moments, in seconds.
const EYES_OPEN: f32 = 1.02;
const CLEARS: f32 = 1.08;
const FLIES: (f32, f32) = (1.42, 1.86);
const BLINKS: (f32, f32) = (2.06, 2.22);
const ENDS: f32 = 2.3;
/// A picture that comes late moves the owl by this time at most, so a slow start does not cut its entrance.
const LONGEST: f32 = 0.05;
/// How fast the rest goes when the user does something.
const HURRY: f32 = 2.2;

/// The points from a cell of the owl to the next one, and the side of the square in it.
const LARGE: (f32, f32) = (10., 7.);
const SMALL: f32 = 2.;
/// How far over the middle of the window the owl is.
const OVER: f32 = 16.;
/// The light of the veil. The page is there, and the eye goes to the owl.
const VEIL: f32 = 0.88;
/// The edge of the hole that the waves open.
const EDGE: f32 = 150.;
/// The distance between two waves, the half of their width, and the light of each one.
const WAVES: (f32, f32) = (74., 21.);
const LIGHTS: [f32; 3] = [0.95, 0.6, 0.34];
const FALLING: i32 = 170;

/// The owl is at its place, and the page has the window for itself.
pub struct Landed;

pub struct Launch {
    t: f32,
    last: Option<Instant>,
    hurries: bool,
}

impl EventEmitter<Landed> for Launch {}

impl Launch {
    #[expect(clippy::new_without_default, reason = "a launch is not a neutral value")]
    pub fn new() -> Self {
        Self { t: 0., last: None, hurries: false }
    }

    /// The user does something, so the owl goes to its place now.
    pub fn hurry(&mut self) {
        self.t = self.t.max(CLEARS);
        self.hurries = true;
    }

    fn tick(&mut self, now: Instant) {
        let gone = self.last.replace(now).map_or(0., |last| now.duration_since(last).as_secs_f32());
        self.t += gone.min(LONGEST) * if self.hurries { HURRY } else { 1. };
    }

    fn is_over(&self) -> bool {
        self.t >= if self.hurries { FLIES.1 } else { ENDS }
    }
}

impl Render for Launch {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.tick(cx.background_executor().now());
        // The system can ask for less motion a moment after the start.
        if self.is_over() || motion::is_still(cx) {
            cx.emit(Landed);
        } else {
            window.request_animation_frame();
        }
        let (t, edition) = (self.t.min(ENDS), Edition::of(cx));
        let paint = move |_: Bounds<Pixels>, (), window: &mut Window, cx: &mut App| {
            let home = spot_of(HOME, window, cx).map(|at| (f32::from(at.origin.x), f32::from(at.origin.y)));
            draw(&mut Painter::new(window, cx), t, home, edition);
        };
        let drawing = canvas(|_, _, _| (), paint).size_full();
        div().id("opening").test_support().absolute().top_0().left_0().size_full().child(drawing)
    }
}

/// Where the owl and the page are at a moment.
struct Scene {
    t: f32,
    wide: f32,
    high: f32,
    /// The corner of the large owl, and the middle of its two eyes.
    corner: (f32, f32),
    eyes: [(f32, f32); 2],
    /// How far the hole is from the eyes. Below zero, the veil is whole.
    hole: f32,
}

impl Scene {
    fn new(t: f32, (wide, high): (f32, f32)) -> Self {
        let (cell, dot) = LARGE;
        let corner = (((wide - WIDE as f32 * cell) / 2.).round(), ((high - HIGH as f32 * cell) / 2.).round() - OVER);
        let eyes = [false, true].map(|claude| {
            let pupil = owl::cells().filter(|one| one.part == Part::Pupil && one.claude == claude);
            let (x, y, count) = pupil.fold((0., 0., 0.), |(x, y, n), one| (x + one.x as f32, y + one.y as f32, n + 1.));
            (corner.0 + x / count * cell + dot / 2., corner.1 + y / count * cell + dot / 2.)
        });
        let far = wide.max(high);
        let hole = if t < CLEARS { -1. } else { smooth(0., 1., (t - CLEARS) / 0.72) * (far + 3. * WAVES.0 + EDGE) };
        Self { t, wide, high, corner, eyes, hole }
    }

    /// The distance to the nearest eye.
    fn away(&self, x: f32, y: f32) -> f32 {
        let [one, two] = self.eyes.map(|eye| (x - eye.0).hypot(y - eye.1));
        one.min(two)
    }

    fn veil(&self, x: f32, y: f32) -> f32 {
        if self.hole < 0. { 1. } else { ((self.away(x, y) - self.hole) / EDGE).clamp(0., 1.) }
    }

    /// The light of the three waves behind the edge of the hole.
    fn wave(&self, x: f32, y: f32) -> f32 {
        let behind = self.hole - self.away(x, y) - WAVES.1;
        let waves = LIGHTS.iter().enumerate().map(|(at, light)| {
            let off = (behind - at as f32 * WAVES.0).abs() / WAVES.1;
            (1. - off).max(0.) * light
        });
        waves.fold(0., f32::max)
    }
}

/// `home` is the corner of the owl of the top bar.
fn draw(painter: &mut Painter, t: f32, home: Option<(f32, f32)>, edition: Edition) {
    let scene = Scene::new(t, painter.window_size());
    let colors = painter.colors();
    let claude = if edition == Edition::Dev { colors.dev_build } else { colors.claude };
    let voices = [colors.text_strong, claude];
    let part = |left: f32, right: f32| Bounds::new(point(px(left), px(0.)), size(px(right - left), px(scene.high)));
    if scene.hole < 0. {
        painter.fill(0., 0., scene.wide, scene.high, colors.window, VEIL);
    } else {
        painter.veil(part(0., scene.wide), colors.window.opacity(VEIL), |x, y| scene.veil(x, y));
        let middle = (scene.wide / 2.).round();
        for (part, color) in [(part(0., middle), voices[0]), (part(middle, scene.wide), voices[1])] {
            painter.veil(part, color.opacity(0.55), |x, y| scene.wave(x, y));
        }
    }
    falling(painter, &scene, colors.text_strong);
    for (at, one) in owl::cells().enumerate() {
        if let Some((x, y, dot, light)) = place(&scene, at as i32, one, home) {
            painter.square(x, y, dot, voices[usize::from(one.claude)], light);
        }
    }
}

/// Fine points that fall over the veil, and go out when the hole reaches them.
fn falling(painter: &mut Painter, scene: &Scene, color: Hsla) {
    let tall = scene.high + 80.;
    for at in 0..FALLING {
        let speed = 90. + hash(at, 3) * 150.;
        let y = (hash(at, 1) * tall + scene.t * speed) % tall - 40.;
        let x = hash(at, 2) * scene.wide + (scene.t * 2. + at as f32).sin() * 5.;
        let left = ((scene.away(x, y) - scene.hole) / 60.).clamp(0., 1.);
        painter.square(x, y, 2., color, (0.12 + 0.3 * hash(at, 4)) * (scene.t / 0.12).min(1.) * left);
    }
}

/// The corner of a cell of the owl, its side and its light. `at` is its number, so each cell has its own way.
fn place(scene: &Scene, at: i32, one: Cell, home: Option<(f32, f32)>) -> Option<(f32, f32, f32, f32)> {
    let t = scene.t;
    let flown = if home.is_some() { smooth(FLIES.0, FLIES.1, t) } else { 0. };
    let cell = mix(LARGE.0, SMALL, flown);
    let dot = mix(LARGE.1, SMALL, flown).round();
    let corner =
        home.map_or(scene.corner, |home| (mix(scene.corner.0, home.0, flown), mix(scene.corner.1, home.1, flown)));
    let own = (corner.0 + one.x as f32 * cell, corner.1 + one.y as f32 * cell);
    // The far waves come with the look, from the pupils out.
    if one.part == Part::Far {
        let part = ((t - EYES_OPEN - 0.13) / 0.12).clamp(0., 1.);
        let flash = 1. - ((t - EYES_OPEN - 0.27) / 0.3).clamp(0., 1.);
        return (part > 0.).then_some((own.0, own.1, dot, part * (0.6 + 0.4 * flash)));
    }
    let part = ((t - (hash(at, 7) * 0.53 - 0.08)) / 0.5).clamp(0., 1.);
    if part <= 0. {
        return None;
    }
    let is_there = part >= 1.;
    let eased = 1. - (1. - part) * (1. - part) * (1. - part * 0.4);
    let start = (own.0 + (hash(at, 9) - 0.5) * 460. * (1. - part), -20. - hash(at, 8) * 60.);
    let side = if is_there { dot } else { mix(3., dot, ((part - 0.8) / 0.2).max(0.)).round() };
    let light = match owl::is_lid(one) {
        // A closed eye is one line, and the rest of the pupil comes with the look.
        Some(from_lid) if !is_there => f32::from(from_lid == 0),
        Some(from_lid) => ((1. - lid(t)) * 2.6 - from_lid as f32 + 0.4).clamp(0., 1.).max(f32::from(from_lid == 0)),
        None => (part * 4.).min(1.),
    };
    (light > 0.02).then_some((mix(start.0, own.0, eased), mix(start.1, own.1, eased), side, light))
}

/// How far the eyes are closed, from 0 to 1.
fn lid(t: f32) -> f32 {
    let opens = 1. - ((t - EYES_OPEN) / 0.14).clamp(0., 1.);
    let middle = (BLINKS.0 + BLINKS.1) / 2.;
    opens.max(1. - (t - middle).abs() / (BLINKS.1 - middle)).max(0.)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: (f32, f32) = (1440., 900.);
    const TOP_BAR: Option<(f32, f32)> = Some((14., 10.));

    fn owl_at(t: f32) -> Vec<(f32, f32, f32, f32)> {
        let scene = Scene::new(t, WINDOW);
        owl::cells().enumerate().filter_map(|(at, one)| place(&scene, at as i32, one, TOP_BAR)).collect()
    }

    #[test]
    fn the_owl_ends_on_the_one_of_the_top_bar() {
        let end: Vec<_> = owl_at(ENDS);
        let own: Vec<_> = owl::cells().map(|one| (14. + one.x as f32 * 2., 10. + one.y as f32 * 2.)).collect();
        assert_eq!(end.iter().map(|(x, y, ..)| (x.round(), y.round())).collect::<Vec<_>>(), own);
        assert!(end.iter().all(|(_, _, side, _)| *side == SMALL));
    }

    #[test]
    fn its_eyes_are_closed_until_the_waves_leave() {
        let pupils = |t: f32| {
            let scene = Scene::new(t, WINDOW);
            let cells = owl::cells().enumerate().filter(|(_, one)| one.part == Part::Pupil);
            cells.filter(|(at, one)| place(&scene, *at as i32, *one, None).is_some()).count()
        };
        let line = owl::cells().filter(|one| owl::is_lid(*one) == Some(0)).count();
        assert_eq!(pupils(EYES_OPEN - 0.01), line);
        assert!(pupils(EYES_OPEN + 0.2) > line * 2);
    }

    #[test]
    fn the_veil_goes_from_the_eyes_out_and_leaves_nothing() {
        let veil = |t: f32, x: f32, y: f32| Scene::new(t, WINDOW).veil(x, y);
        assert_eq!(veil(0., 0., 0.), 1.);
        let eye = Scene::new(0., WINDOW).eyes[0];
        assert_eq!((veil(1.2, eye.0, eye.1), veil(1.2, 0., 0.)), (0., 1.), "the page comes out around the owl first");
        for (x, y) in [(0., 0.), (1440., 0.), (0., 900.), (1440., 900.)] {
            assert_eq!(veil(FLIES.1, x, y), 0., "no veil is left when the owl is at its place");
        }
    }

    #[test]
    fn a_click_sends_the_owl_to_its_place_in_less_than_half_a_second() {
        let mut launch = Launch::new();
        let mut now = Instant::now();
        launch.tick(now);
        launch.hurry();
        let start = now;
        while !launch.is_over() {
            now += std::time::Duration::from_millis(7);
            launch.tick(now);
        }
        assert!(now - start < std::time::Duration::from_millis(500), "{:?}", now - start);
    }
}
