//! A frame that the user sees as a stop becomes an error of the app, with the page where it occurred.

use crate::{client::Ask as _, shell::Page};
use gpui_kit::Global;
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use ui::prelude::*;

/// One error a minute at most for each page. The other slow frames go into its number.
const QUIET: Duration = Duration::from_secs(60);
/// The first frames load the fonts and the colors. The check of the start covers them.
const SETTLE: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Slow {
    first: Option<Instant>,
    reported: HashMap<&'static str, Instant>,
    missed: HashMap<&'static str, u32>,
}

impl Global for Slow {}

/// The last child of the window. Its paint ends the work of the frame on the thread of the window.
pub fn watch(start: Instant, page: &Page) -> impl IntoElement + use<> {
    let page = name(page);
    canvas(|_, _, _| (), move |_, (), _, cx| check(start.elapsed(), page, cx)).absolute().size_0()
}

fn check(took: Duration, page: &'static str, cx: &mut App) {
    // A debug build is slow everywhere, so its frames say nothing.
    if cfg!(debug_assertions) {
        return;
    }
    let limit = Duration::from_millis(u64::from(cx.replica().settings.slow.frame_ms));
    let slow = cx.default_global::<Slow>();
    let first = *slow.first.get_or_insert_with(Instant::now);
    if limit.is_zero() || took < limit || first.elapsed() < SETTLE {
        return;
    }
    let missed = slow.missed.entry(page).or_default();
    *missed += 1;
    if slow.reported.get(page).is_some_and(|at| at.elapsed() < QUIET) {
        return;
    }
    let frames = std::mem::take(missed);
    slow.reported.insert(page, Instant::now());
    let took_ms = took.as_millis() as u64;
    tracing::error!(code = "window.slow_frame", part = page, took_ms, frames, "A frame of the window took too long");
}

fn name(page: &Page) -> &'static str {
    match page {
        Page::Thread(_) => "thread",
        Page::Reviews => "reviews",
        Page::Review(_) => "review",
        Page::New => "new",
        Page::Settings(_) => "settings",
        Page::Faults => "faults",
        Page::Setup => "setup",
        Page::Files => "files",
        Page::Welcome => "welcome",
    }
}
