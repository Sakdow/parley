//! A frame that the user sees as a stop becomes an error of the app, with the page where it occurred.

use crate::{client::Ask as _, shell::Page};
use gpui_kit::Global;
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};
use ui::prelude::*;

/// One error a minute at most for each page. The other slow frames go into its number.
const QUIET: Duration = Duration::from_secs(60);
/// The first frames load the fonts and the colors. The check of the start covers them.
const SETTLE: Duration = Duration::from_secs(5);
/// A frame alone under this many limits is chance: the system took back the memory of the app, for example.
const ALONE_LIMITS: u32 = 2;

#[derive(Default)]
struct Slow {
    first: Option<Instant>,
    opened: HashSet<&'static str>,
    last: HashMap<&'static str, Instant>,
    reported: HashMap<&'static str, Instant>,
    missed: HashMap<&'static str, u32>,
}

impl Global for Slow {}

#[derive(Debug, PartialEq)]
enum Verdict {
    Fine,
    /// The first frame of a page loads its data and its layout, as a start does.
    LateOpening,
    Alone,
    Slow {
        frames: u32,
    },
}

struct Limits {
    frame: Duration,
    start: Duration,
}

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
    let ms = |ms: u32| Duration::from_millis(u64::from(ms));
    let settings = &cx.replica().settings.slow;
    let limits = Limits { frame: ms(settings.frame_ms), start: ms(settings.start_ms) };
    let took_ms = took.as_millis() as u64;
    match cx.default_global::<Slow>().judge(page, took, &limits, Instant::now()) {
        Verdict::Fine => {}
        Verdict::LateOpening => {
            tracing::error!(code = "window.slow_opening", part = page, took_ms, "The first frame of a page came late");
        }
        Verdict::Alone => tracing::warn!(part = page, took_ms, "A frame of the window took too long"),
        Verdict::Slow { frames } => {
            tracing::error!(
                code = "window.slow_frame",
                part = page,
                took_ms,
                frames,
                "A frame of the window took too long"
            );
        }
    }
}

impl Slow {
    fn judge(&mut self, page: &'static str, took: Duration, limits: &Limits, now: Instant) -> Verdict {
        let first = *self.first.get_or_insert(now);
        let settled = now.duration_since(first) >= SETTLE;
        if self.opened.insert(page) {
            let late = settled && !limits.start.is_zero() && took >= limits.start;
            return if late { Verdict::LateOpening } else { Verdict::Fine };
        }
        if !settled || limits.frame.is_zero() || took < limits.frame {
            return Verdict::Fine;
        }
        let alone = self.last.insert(page, now).is_none_or(|at| now.duration_since(at) >= QUIET);
        if alone && took < limits.frame * ALONE_LIMITS {
            return Verdict::Alone;
        }
        let missed = self.missed.entry(page).or_default();
        *missed += 1;
        if self.reported.get(page).is_some_and(|at| now.duration_since(*at) < QUIET) {
            return Verdict::Fine;
        }
        self.reported.insert(page, now);
        Verdict::Slow { frames: std::mem::take(missed) }
    }
}

fn name(page: &Page) -> &'static str {
    match page {
        Page::Work => "work",
        Page::Tickets => "tickets",
        Page::Ticket(_) => "ticket",
        Page::Questions => "questions",
        Page::Agents => "agents",
        Page::Thread(_) => "thread",
        Page::Reviews => "reviews",
        Page::Review(_) => "review",
        Page::Settings(_) => "settings",
        Page::Faults => "faults",
        Page::Setup => "setup",
        Page::Files => "files",
        Page::Welcome => "welcome",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: Limits = Limits { frame: Duration::from_millis(50), start: Duration::from_millis(1000) };

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    /// A watch whose first frame was long ago, so the start no longer counts.
    fn settled(page: &'static str, start: Instant) -> Slow {
        let mut slow = Slow::default();
        slow.judge("setup", ms(1), &LIMITS, start);
        slow.judge(page, ms(1), &LIMITS, start + SETTLE);
        slow
    }

    #[test]
    fn the_first_frame_of_a_page_has_the_limit_of_a_start() {
        let start = Instant::now();
        let mut slow = settled("thread", start);
        assert_eq!(slow.judge("review", ms(400), &LIMITS, start + SETTLE), Verdict::Fine);
        assert_eq!(slow.judge("faults", ms(1200), &LIMITS, start + SETTLE), Verdict::LateOpening);
        assert_eq!(slow.judge("review", ms(400), &LIMITS, start + SETTLE * 2), Verdict::Slow { frames: 1 });
    }

    #[test]
    fn a_frame_alone_a_little_over_the_limit_is_chance() {
        let start = Instant::now();
        let mut slow = settled("faults", start);
        let at = start + SETTLE;
        assert_eq!(slow.judge("faults", ms(86), &LIMITS, at), Verdict::Alone);
        assert_eq!(slow.judge("faults", ms(86), &LIMITS, at + QUIET * 2), Verdict::Alone, "much later, alone again");
        assert_eq!(slow.judge("faults", ms(70), &LIMITS, at + QUIET * 2 + ms(10)), Verdict::Slow { frames: 1 });
        assert_eq!(slow.judge("faults", ms(70), &LIMITS, at + QUIET * 2 + ms(20)), Verdict::Fine, "one error a minute");
        assert_eq!(slow.judge("faults", ms(70), &LIMITS, at + QUIET * 4), Verdict::Alone);
    }

    #[test]
    fn a_frame_twice_over_the_limit_is_an_error_at_once() {
        let start = Instant::now();
        let mut slow = settled("thread", start);
        assert_eq!(slow.judge("thread", ms(100), &LIMITS, start + SETTLE), Verdict::Slow { frames: 1 });
    }

    #[test]
    fn the_frames_of_the_start_count_for_nothing() {
        let start = Instant::now();
        let mut slow = Slow::default();
        assert_eq!(slow.judge("thread", ms(3000), &LIMITS, start), Verdict::Fine);
        assert_eq!(slow.judge("thread", ms(500), &LIMITS, start + ms(100)), Verdict::Fine);
    }
}
