//! Claude reads the conversation again to summarize it: a line goes down the page again and again, and the lines of
//! text near it turn into points. Only what the user sees is drawn.

use super::{Next, hash};
use crate::{Tokens as _, motion};
use gpui_kit::{AnyElement, App, Bounds, ElementId, Pixels, Task, Window, canvas, fill, point, prelude::*, px, size};
use std::time::Instant;

/// The pages that the line goes over in one second, and how far it starts above and ends below.
const PACE: f32 = 0.3;
const OUT: f32 = 40.;
/// How far from the line a text turns into points.
const REACH: f32 = 34.;
/// The seconds until the line is fully there.
const COMES: f32 = 0.4;
/// What stays of the text under the points.
const COVERS: f32 = 0.92;
const POINT: f32 = 3.;
const STEP: f32 = 4.;
/// The part of the words that is a space.
const SPACES: f32 = 0.12;

/// A line of text of the page, in the window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextLine {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

struct Reading {
    since: Instant,
    wake: Option<Task<()>>,
}

/// Put it last in the part that scrolls. `lines` gives the lines of text that the user sees.
pub fn reads_again(
    id: impl Into<ElementId>,
    lines: impl Fn(&Window, &App) -> Vec<TextLine> + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    if motion::is_still(cx) {
        return None;
    }
    let now = cx.background_executor().now();
    let state = window.use_keyed_state(id, cx, |_, _| Reading { since: now, wake: None });
    let t = now.duration_since(state.read(cx).since).as_secs_f32();
    if let Next::After(wait) = Next::SMOOTH
        && window.is_window_active()
    {
        let timer = cx.background_executor().timer(wait);
        state.update(cx, |state, cx| {
            state.wake = Some(cx.spawn(async move |state, cx| {
                timer.await;
                let _ = state.update(cx, |_, cx| cx.notify());
            }));
        });
    }
    let c = *cx.colors();
    let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, cx: &mut App| {
        let line = f32::from(bounds.top()) - OUT + (t * PACE).fract() * (f32::from(bounds.size.height) + OUT * 2.);
        let place = |x: f32, y: f32, width: f32, height: f32| {
            Bounds::new(point(px(x.round()), px(y.round())), size(px(width), px(height)))
        };
        let lines = lines(window, cx);
        window.with_content_mask(Some(gpui_kit::ContentMask { bounds }), |window| {
            for text in lines {
                let middle = text.y + text.height / 2.;
                let light = near(middle, line) * (t / COMES).min(1.);
                if light <= 0.02 {
                    continue;
                }
                let page = c.pane.opacity(light * COVERS);
                window.paint_quad(fill(place(text.x - 2., text.y, text.width + 4., text.height), page));
                for at in 0..(text.width / STEP) as i32 {
                    if hash(at / 4, middle as i32) > SPACES {
                        let x = text.x + at as f32 * STEP;
                        window.paint_quad(fill(place(x, middle - 1., POINT, POINT), c.claude.opacity(light)));
                    }
                }
            }
        });
    };
    Some(canvas(|_, _, _| (), paint).absolute().top_0().left_0().size_full().into_any_element())
}

/// How much of a line of text is points, from 0 to 1.
fn near(middle: f32, line: f32) -> f32 {
    (1.25 - (middle - line).abs() / REACH).clamp(0., 1.)
}

#[cfg(test)]
mod tests {
    use super::near;

    #[test]
    fn only_the_texts_near_the_line_turn_into_points() {
        assert_eq!(near(100., 100.), 1.);
        assert!(near(100., 130.) > 0. && near(100., 130.) < 1.);
        assert_eq!(near(100., 200.), 0.);
    }
}
