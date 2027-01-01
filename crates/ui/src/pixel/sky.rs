//! What flies over a whole window for a moment: squares that go from one part to another, a ring, a veil of points. It
//! takes no click and changes no layout. Without motion nothing flies.

use super::{coarse, hash, ink, smooth, view::grid};
use crate::motion;
use gpui_kit::{
    AnyElement, App, Bounds, Context, Corners, Div, Entity, Global, Hsla, Pixels, RenderImage, SharedString,
    WeakEntity, Window, WindowId, canvas, div, fill, point, prelude::*, px, size,
};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

/// The side of a cell of a veil, and the cells of one of its tiles.
const CELL: usize = 3;
const TILE: usize = 4;
const SIDE: f32 = (CELL * TILE) as f32;
/// The places that the window remembers.
const SPOTS: usize = 2000;

/// Draws on the window, in its own coordinates.
pub struct Painter<'a> {
    window: &'a mut Window,
    cx: &'a mut App,
}

impl<'a> Painter<'a> {
    pub(super) fn new(window: &'a mut Window, cx: &'a mut App) -> Self {
        Self { window, cx }
    }

    /// A square with its corner on a whole pixel.
    pub fn square(&mut self, x: f32, y: f32, side: f32, color: Hsla, opacity: f32) {
        self.fill(x, y, side, side, color, opacity);
    }

    pub fn fill(&mut self, x: f32, y: f32, width: f32, height: f32, color: Hsla, opacity: f32) {
        if opacity > 0.02 {
            let at = Bounds::new(point(px(x.round()), px(y.round())), size(px(width), px(height)));
            self.window.paint_quad(fill(at, color.opacity(opacity.min(1.))));
        }
    }

    /// Covers a part of the window with points of a color. `level` gives from 0 (nothing) to 1 (all) at a place.
    pub fn veil(&mut self, bounds: Bounds<Pixels>, color: Hsla, level: impl Fn(f32, f32) -> f32) {
        veil(bounds, color, level, self.window, self.cx);
    }

    /// Where a part of the window is. See [`spot`].
    pub fn spot(&self, name: &SharedString) -> Option<Bounds<Pixels>> {
        spot_of(name.clone(), self.window, self.cx)
    }

    pub fn colors(&self) -> crate::Palette {
        crate::Design::global(self.cx).palette
    }

    pub fn window_size(&self) -> (f32, f32) {
        let size = self.window.viewport_size();
        (size.width.into(), size.height.into())
    }
}

type Draw = Box<dyn FnMut(&mut Painter, f32, f32)>;
type Done = Box<dyn FnOnce(&mut Window, &mut App)>;

struct Flight {
    start: Instant,
    lasts: Duration,
    draw: Draw,
    done: Option<Done>,
}

/// The things that fly over a window now.
#[derive(Default)]
struct Sky {
    flights: Vec<Flight>,
}

/// The sky of each window, and where its parts are.
#[derive(Default)]
struct Skies {
    skies: HashMap<WindowId, WeakEntity<Sky>>,
    spots: HashMap<(WindowId, SharedString), Bounds<Pixels>>,
}

impl Global for Skies {}

impl Render for Sky {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = cx.background_executor().now();
        let (over, flying) = std::mem::take(&mut self.flights)
            .into_iter()
            .partition::<Vec<_>, _>(|flight| now.duration_since(flight.start) >= flight.lasts);
        self.flights = flying;
        for done in over.into_iter().filter_map(|flight| flight.done) {
            window.defer(cx, done);
        }
        if !self.flights.is_empty() {
            window.request_animation_frame();
        }
        let sky = cx.entity();
        let paint = move |_: Bounds<Pixels>, (), window: &mut Window, cx: &mut App| {
            let mut flights = sky.update(cx, |sky, _| std::mem::take(&mut sky.flights));
            for flight in &mut flights {
                let t = now.duration_since(flight.start).as_secs_f32();
                (flight.draw)(&mut Painter { window, cx }, t, (t / flight.lasts.as_secs_f32()).min(1.));
            }
            sky.update(cx, |sky, _| {
                flights.append(&mut sky.flights);
                sky.flights = flights;
            });
        };
        canvas(|_, _, _| (), paint).absolute().top_0().left_0().size_full()
    }
}

/// The sky of a window. The window shows it over all its other parts, once.
pub fn sky(window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let sky: Entity<Sky> = window.use_keyed_state("sky", cx, |_, _| Sky::default());
    let id = window.window_handle().window_id();
    cx.default_global::<Skies>().skies.insert(id, sky.downgrade());
    sky
}

/// Something that flies for a time. `draw` gets the seconds since the start and the part that is done, from 0 to 1.
/// `done` runs at the end, or at once without motion.
pub fn toss(
    seconds: f32,
    draw: impl FnMut(&mut Painter, f32, f32) + 'static,
    done: impl FnOnce(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let id = window.window_handle().window_id();
    let sky = cx.try_global::<Skies>().and_then(|skies| skies.skies.get(&id)?.upgrade());
    let Some(sky) = sky.filter(|_| !motion::is_still(cx)) else {
        window.defer(cx, done);
        return;
    };
    let start = cx.background_executor().now();
    sky.update(cx, |sky, cx| {
        sky.flights.push(Flight {
            start,
            lasts: Duration::from_secs_f32(seconds),
            draw: Box::new(draw),
            done: Some(Box::new(done)),
        });
        cx.notify();
    });
}

/// Remembers where its parent is, under a name. Put it as a child of a part that something flies from or to.
pub fn spot(name: impl Into<SharedString>) -> impl IntoElement {
    let name = name.into();
    let paint =
        move |bounds: Bounds<Pixels>, (), window: &mut Window, cx: &mut App| keep_spot(name, bounds, window, cx);
    canvas(|_, _, _| (), paint).absolute().top_0().left_0().size_full()
}

/// The same as [`spot`], for a part that its parent draws itself.
pub fn keep_spot(name: SharedString, bounds: Bounds<Pixels>, window: &Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    let spots = &mut cx.default_global::<Skies>().spots;
    if spots.len() > SPOTS {
        spots.clear();
    }
    spots.insert((id, name), bounds);
}

/// A part that remembers where it is, under a name.
pub fn placed(name: impl Into<SharedString>, content: impl IntoElement) -> Div {
    div().relative().child(spot(name)).child(content)
}

/// Where a part of this window was at its last picture.
pub fn spot_of(name: impl Into<SharedString>, window: &Window, cx: &App) -> Option<Bounds<Pixels>> {
    let id = window.window_handle().window_id();
    cx.try_global::<Skies>()?.spots.get(&(id, name.into())).copied()
}

/// A few squares run from a place to another one, on a line. The first one is the brightest.
pub fn packet(from: (f32, f32), to: (f32, f32), count: usize, color: Hsla, window: &mut Window, cx: &mut App) {
    let draw = move |painter: &mut Painter, _: f32, part: f32| {
        let strong = painter.colors().text_strong;
        for at in 0..count {
            let own = part * (1. + count as f32 * 0.09) - at as f32 * 0.09;
            if own <= 0. || own >= 1. {
                continue;
            }
            let part = smooth(0., 1., own);
            let (x, y) = (from.0 + (to.0 - from.0) * part, from.1 + (to.1 - from.1) * part);
            let back = (to.0 - from.0).signum() * 4.;
            for (tail, light) in [1., 0.5, 0.28, 0.12].into_iter().enumerate() {
                painter.square(x - back * tail as f32, y, 3., if at == 0 { strong } else { color }, light);
            }
        }
    };
    toss(0.5, draw, |_, _| {}, window, cx);
}

/// Squares run between the middles of two spots, once the next picture gives their place.
pub fn run(from: SharedString, to: SharedString, count: usize, color: Hsla, window: &mut Window, cx: &mut App) {
    if motion::is_still(cx) {
        return;
    }
    window.defer(cx, move |window, cx| {
        let at = |name: SharedString| {
            let at = spot_of(name, window, cx)?.center();
            Some((f32::from(at.x), f32::from(at.y) - 1.))
        };
        if let (Some(from), Some(to)) = (at(from), at(to)) {
            packet(from, to, count, color, window, cx);
        }
    });
}

/// A ring of points that opens around a place.
pub fn ring(at: (f32, f32), radius: f32, color: Hsla, window: &mut Window, cx: &mut App) {
    const STEP: f32 = 5.;
    let draw = move |painter: &mut Painter, _: f32, part: f32| {
        let now = 6. + (radius - 6.) * motion::ease_out(part);
        let count = (radius / STEP).ceil() as i32;
        for row in -count..=count {
            for column in -count..=count {
                let (x, y) = (column as f32 * STEP, row as f32 * STEP);
                let light = (1. - (x.hypot(y) - now).abs() / 9.).max(0.) * (1. - part);
                if light > super::fine(column + 40, row + 40) * 0.9 {
                    painter.square(at.0 + x, at.1 + y, 3., color, 0.9);
                }
            }
        }
    };
    toss(0.52, draw, |_, _| {}, window, cx);
}

/// The tiles of the veils: each color has one picture for each step of light.
#[derive(Default)]
struct Grains(HashMap<([u8; 3], u32, u32), Vec<Arc<RenderImage>>>);

impl Global for Grains {}

/// The steps of light between nothing and all.
const STEPS: usize = TILE * TILE - 1;

fn grains(color: Hsla, scale: f32, cx: &mut App) -> Vec<Arc<RenderImage>> {
    let (color, light) = (ink(color), color.a);
    let tiles = cx.default_global::<Grains>().0.entry((color, light.to_bits(), scale.to_bits())).or_insert_with(|| {
        (1..=STEPS)
            .map(|step| {
                let mut tile = super::Bitmap::new(SIDE as usize, SIDE as usize);
                for y in 0..TILE as i32 {
                    for x in 0..TILE as i32 {
                        if step as f32 / (STEPS + 1) as f32 > coarse(x, y) {
                            tile.square(x * CELL as i32, y * CELL as i32, CELL as i32, color, light);
                        }
                    }
                }
                super::view::card(&tile, scale)
            })
            .collect()
    });
    tiles.clone()
}

/// Covers a part of the window with points of a color, while the window paints. The points have the light of the color.
/// `level` gives from 0 (nothing) to 1 (all) at a place of the window.
pub fn veil(bounds: Bounds<Pixels>, color: Hsla, level: impl Fn(f32, f32) -> f32, window: &mut Window, cx: &mut App) {
    let tiles = grains(color, window.scale_factor(), cx);
    let (left, top) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    let (right, bottom) = (left + f32::from(bounds.size.width), top + f32::from(bounds.size.height));
    let paint = |window: &mut Window| {
        let mut y = (top / SIDE).floor() * SIDE;
        while y < bottom {
            let mut x = (left / SIDE).floor() * SIDE;
            while x < right {
                let step = (level(x + SIDE / 2., y + SIDE / 2.) * (STEPS + 1) as f32).round();
                if step >= (STEPS + 1) as f32 {
                    let start = x;
                    x += SIDE;
                    while x < right && level(x + SIDE / 2., y + SIDE / 2.) >= 1. {
                        x += SIDE;
                    }
                    let full = Bounds::new(grid(point(px(start), px(y)), window), size(px(x - start), px(SIDE)));
                    window.paint_quad(fill(full, color));
                    continue;
                }
                if step >= 1.
                    && let Some(tile) = tiles.get(step as usize - 1)
                {
                    let at = Bounds::new(grid(point(px(x), px(y)), window), size(px(SIDE), px(SIDE)));
                    if let Err(error) = window.paint_image(at, at, Corners::default(), tile.clone(), 0, false) {
                        tracing::debug!(%error, "a tile of a veil was not painted");
                    }
                }
                x += SIDE;
            }
            y += SIDE;
        }
    };
    window.with_content_mask(Some(gpui_kit::ContentMask { bounds }), |window| paint(window));
}

/// How a cover comes over a part of a page and leaves it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cover {
    /// The part goes away under points of the color of the page.
    Hides,
    /// The same, from its right to its left.
    HidesBack,
    /// The part comes out of the points.
    Shows,
}

struct Covered {
    cover: Cover,
    since: Instant,
}

/// Points in the color of the page over the whole of its parent, which comes or goes away in this time. Put it as the
/// last child. A name or a row that arrives gets [`Cover::Shows`], and one that leaves gets [`Cover::Hides`].
pub fn cover(
    id: impl Into<gpui_kit::ElementId>,
    cover: Cover,
    seconds: f32,
    page: Hsla,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    const DEEP: f32 = 90.;
    if motion::is_still(cx) {
        return None;
    }
    let now = cx.background_executor().now();
    let state = window.use_keyed_state(id, cx, |_, _| Covered { cover, since: now });
    if state.read(cx).cover != cover {
        state.update(cx, |state, _| *state = Covered { cover, since: now });
    }
    let part = now.duration_since(state.read(cx).since).as_secs_f32() / seconds;
    if part < 1. {
        window.request_animation_frame();
    } else if cover == Cover::Shows {
        return None;
    }
    let part = smooth(0., 1., part.min(1.));
    let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, cx: &mut App| {
        let (left, wide) = (f32::from(bounds.origin.x), f32::from(bounds.size.width));
        let line = left + part * (wide + DEEP);
        let back = left + wide - part * (wide + DEEP);
        let level = move |x: f32, _: f32| match cover {
            Cover::Hides => ((line - x) / DEEP).clamp(0., 1.),
            Cover::HidesBack => ((x - back) / DEEP).clamp(0., 1.),
            Cover::Shows => 1. - ((line - x) / DEEP).clamp(0., 1.),
        };
        veil(bounds, page, level, window, cx);
    };
    Some(canvas(|_, _, _| (), paint).absolute().top_0().left_0().size_full().into_any_element())
}

/// The letters of a text while they find their place, from left to right. `part` goes from 0 to 1.
pub fn letters(text: &str, part: f32) -> String {
    const RAMP: [char; 8] = ['.', ':', '-', '=', '+', '*', '#', '%'];
    let count = text.chars().count() as f32;
    let mut out = String::with_capacity(text.len());
    for (at, letter) in text.chars().enumerate() {
        let own = ((part * (count + 7.) - at as f32) / 7.).clamp(0., 1.);
        if own <= 0. {
            break;
        }
        let place = own * 6. + hash(at as i32, (own * 9.) as i32) * 2.5;
        let ramp = RAMP.get(place as usize).copied().unwrap_or('%');
        let shown = if own >= 1. || letter == ' ' { letter } else { ramp };
        out.push(shown);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_letters_end_on_the_text() {
        assert_eq!(letters("Retry the hold", 1.), "Retry the hold");
        assert_eq!(letters("Retry the hold", 0.), "");
        assert!(letters("Retry the hold", 0.5).len() < "Retry the hold".len());
    }
}
