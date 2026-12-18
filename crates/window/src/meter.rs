//! The times of the last frames, in a corner of the window. `Ctrl Maj P` shows it.

use gpui_kit::Global;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
use ui::prelude::*;

/// One frame at 144 Hz.
const BUDGET: Duration = Duration::from_nanos(1_000_000_000 / 144);
const KEPT: usize = 120;

#[derive(Default)]
struct Times {
    frames: VecDeque<Duration>,
    last: Option<Instant>,
}

impl Global for Times {}

/// Measures from the start of the render of the shell to the end of the frame. It asks for a new frame
/// each time, so the meter itself makes the window draw without a pause.
pub fn meter(start: Instant, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    window.on_next_frame(move |window, cx| {
        let times = cx.default_global::<Times>();
        times.frames.push_back(start.elapsed());
        if times.frames.len() > KEPT {
            times.frames.pop_front();
        }
        times.last = Some(Instant::now());
        window.refresh();
    });
    let c = *cx.colors();
    let times = cx.default_global::<Times>();
    let mut sorted: Vec<_> = times.frames.iter().copied().collect();
    sorted.sort_unstable();
    let at = |share: f32| sorted.get((sorted.len() as f32 * share) as usize).copied().unwrap_or_default();
    let text = format!("{:.1} ms, p99 {:.1} ms", at(0.5).as_secs_f32() * 1e3, at(0.99).as_secs_f32() * 1e3);
    let bars: Vec<_> = times.frames.iter().map(|time| (time.as_secs_f32() / BUDGET.as_secs_f32()).min(2.)).collect();
    div()
        .absolute()
        .right(px(12.))
        .top(px(size::TOP_BAR + 8.))
        .col()
        .gap(px(4.))
        .p(px(8.))
        .floating(cx)
        .type_key()
        .child(text)
        .child(
            div()
                .flex()
                .items_end()
                .h(px(40.))
                .w(px(KEPT as f32 * 2.))
                .border_t_1()
                .border_color(c.line_strong)
                .children(
                    bars.into_iter().map(|share| {
                        div().w(px(2.)).h(px(share * 20.)).bg(if share > 1. { c.signal } else { c.added })
                    }),
                ),
        )
}
