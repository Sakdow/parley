//! A file that the user carries over the page: a floor of points under it, a halo that follows the pointer, and the
//! dashes of the place where it goes.

use super::{fine, noise, view::card, view::grid};
use crate::{Tokens as _, Type as _, motion, size as sizes};
use gpui_kit::{
    AnyElement, App, Bounds, Corners, ElementId, Hsla, IntoElement, Pixels, Point, RenderImage, SharedString,
    TestSupportExt as _, Window, canvas, div, fill, point, prelude::*, px, size,
};
use std::{sync::Arc, time::Instant};

/// The space between two points of the floor, and the points of a side of its tile.
const FLOOR: f32 = 12.;
const TILE: usize = 20;
const FLOOR_LIGHT: f32 = 0.8;
/// The halo, and how it follows the pointer and opens, in seconds.
const RADIUS: f32 = 84.;
const NEAR_RADIUS: f32 = RADIUS * 0.8;
const CELL: f32 = 5.;
const POINT: f32 = 3.;
const FOLLOWS: f32 = 0.03;
const OPENS: f32 = 0.11;
/// The place that takes the file.
const ZONE: f32 = 140.;
const DASH: f32 = 6.;
const GAP: f32 = 9.;
/// The points that the dashes go in one second.
const RUNS: f32 = 14.;

struct Followed {
    since: Instant,
    last: Instant,
    at: Point<f32>,
    radius: f32,
    floor: Option<(Arc<RenderImage>, f32, Hsla)>,
}

/// The floor of points of a page that can take the file. Put it first in its parent, under the texts.
pub fn drop_floor(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> AnyElement {
    let (color, scale) = (cx.colors().line_strong, window.scale_factor());
    let now = cx.background_executor().now();
    let start = Followed { since: now, last: now, at: Point::default(), radius: 0., floor: None };
    let state = window.use_keyed_state(id, cx, |_, _| start);
    let tile = match &state.read(cx).floor {
        Some((tile, at, of)) if *at == scale && *of == color => tile.clone(),
        _ => {
            let tile = floor(color, scale);
            state.update(cx, |state, _| state.floor = Some((tile.clone(), scale, color)));
            tile
        }
    };
    let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        let side = px(FLOOR * TILE as f32);
        window.with_content_mask(Some(gpui_kit::ContentMask { bounds }), |window| {
            let mut y = bounds.top();
            while y < bounds.bottom() {
                let mut x = bounds.left();
                while x < bounds.right() {
                    let at = Bounds::new(grid(point(x, y), window), size(side, side));
                    if let Err(error) = window.paint_image(at, at, Corners::default(), tile.clone(), 0, false) {
                        tracing::debug!(%error, "a part of the floor was not painted");
                    }
                    x += side;
                }
                y += side;
            }
        });
    };
    let floor = canvas(|_, _, _| (), paint).absolute().top_0().left_0().size_full();
    motion::fade(floor, "floor-comes", cx)
}

fn floor(color: Hsla, scale: f32) -> Arc<RenderImage> {
    let side = FLOOR as usize * TILE;
    let (mut tile, color) = (super::Bitmap::new(side, side), super::ink(color));
    for row in 0..TILE as i32 {
        for column in 0..TILE as i32 {
            tile.square(column * FLOOR as i32 + 6, row * FLOOR as i32 + 6, 2, color, FLOOR_LIGHT);
        }
    }
    card(&tile, scale)
}

/// The points around the pointer. `near` makes them smaller, over the place that takes the file. `clear` stays free,
/// for its words. Put it last in its parent, over the page.
pub fn drop_halo(
    id: impl Into<ElementId>,
    pointer: Point<Pixels>,
    near: bool,
    clear: Option<Bounds<Pixels>>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (now, still, color) = (cx.background_executor().now(), motion::is_still(cx), cx.colors().text_strong);
    let goal = point(f32::from(pointer.x), f32::from(pointer.y));
    let start = Followed { since: now, last: now, at: goal, radius: 0., floor: None };
    let state = window.use_keyed_state(id, cx, |_, _| start);
    let wide = if near { NEAR_RADIUS } else { RADIUS };
    let (at, radius, t) = state.update(cx, |state, _| {
        let dt = now.duration_since(state.last).as_secs_f32();
        let part = |time: f32| if still { 1. } else { 1. - (-dt / time).exp() };
        state.at.x += (goal.x - state.at.x) * part(FOLLOWS);
        state.at.y += (goal.y - state.at.y) * part(FOLLOWS);
        state.radius += (wide - state.radius) * part(OPENS);
        state.last = now;
        (state.at, state.radius, if still { 0. } else { now.duration_since(state.since).as_secs_f32() })
    });
    if !still {
        window.request_animation_frame();
    }
    let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        window.with_content_mask(Some(gpui_kit::ContentMask { bounds }), |window| {
            let cells = (radius / CELL).ceil() as i32;
            let (left, top) = ((at.x / CELL).round() as i32, (at.y / CELL).round() as i32);
            for row in top - cells..=top + cells {
                for column in left - cells..=left + cells {
                    let (x, y) = (column as f32 * CELL, row as f32 * CELL);
                    if light(x, y, at, radius, t) <= fine(column, row) {
                        continue;
                    }
                    let place = Bounds::new(point(px(x), px(y)), size(px(POINT), px(POINT)));
                    if clear.is_none_or(|clear| !clear.intersects(&place)) {
                        window.paint_quad(fill(place, color));
                    }
                }
            }
        });
    };
    canvas(|_, _, _| (), paint).absolute().top_0().left_0().size_full().into_any_element()
}

/// How much of the halo shows at a place, from 0 to 1.
fn light(x: f32, y: f32, at: Point<f32>, radius: f32, t: f32) -> f32 {
    let far = (x - at.x).hypot(y - at.y) / radius.max(1.);
    if far >= 1. {
        return 0.;
    }
    let rest = 1. - far;
    rest.powf(1.05) * 0.98 + (noise(x * 0.03 + t * 1.2, y * 0.03 - t * 0.7) - 0.5) * 0.3 * rest
}

/// The place in the message box that takes the file, with the name of what it does.
pub fn drop_zone(
    id: impl Into<SharedString>,
    words: &'static str,
    near: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (id, c) = (id.into(), *cx.colors());
    let now = cx.background_executor().now();
    let since = *window.use_keyed_state(ElementId::Name(id.clone()), cx, |_, _| now).read(cx);
    let still = motion::is_still(cx);
    if !still {
        window.request_animation_frame();
    }
    let runs = if still { 0. } else { now.duration_since(since).as_secs_f32() * RUNS };
    let color = if near { c.text_strong } else { c.text_soft };
    let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| dashes(bounds, runs, color, window);
    let label = div()
        .relative()
        .px(px(10.))
        .py(px(4.))
        .rounded(px(sizes::RADIUS))
        .bg(c.raised)
        .type_small()
        .strong()
        .text_color(color)
        .child(super::spot(format!("{id}-label")))
        .child(words);
    let zone = div()
        .id(ElementId::Name(id.clone()))
        .test_support()
        .aria_label(words)
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .w_full()
        .h(px(ZONE))
        .child(canvas(|_, _, _| (), paint).absolute().top_0().left_0().size_full())
        .child(super::spot(id))
        .child(label);
    motion::fade(zone, "zone-comes", cx)
}

/// Short lines that run around a frame, one whole pixel at a time.
fn dashes(bounds: Bounds<Pixels>, runs: f32, color: Hsla, window: &mut Window) {
    let at = grid(bounds.origin, window);
    let (wide, high) = (f32::from(bounds.size.width).floor(), f32::from(bounds.size.height).floor());
    let phase = runs.floor() % GAP;
    let mut line = |x: f32, y: f32, width: f32, height: f32| {
        let place = Bounds::new(at + point(px(x), px(y)), size(px(width), px(height)));
        window.paint_quad(fill(place, color));
    };
    for (long, thick, is_flat, turns) in [(wide, high, true, false), (wide, high, true, true)]
        .into_iter()
        .chain([(high, wide, false, false), (high, wide, false, true)])
    {
        let mut from = phase - GAP;
        while from < long {
            let (start, end) = (from.max(0.), (from + DASH).min(long));
            from += GAP;
            if end <= start {
                continue;
            }
            let (along, across) = match (is_flat, turns) {
                (true, false) => (start, 0.),
                (true, true) => (long - end, thick - 2.),
                (false, false) => (long - end, 0.),
                (false, true) => (start, thick - 2.),
            };
            if is_flat { line(along, across, end - start, 2.) } else { line(across, along, 2., end - start) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_halo_is_full_at_the_pointer_and_ends_at_its_radius() {
        let at = point(100., 100.);
        assert!(light(100., 100., at, RADIUS, 0.) > 0.8);
        assert!(light(100. + RADIUS, 100., at, RADIUS, 0.) <= 0.);
        assert_eq!(light(300., 100., at, 0., 0.), 0.);
    }
}
