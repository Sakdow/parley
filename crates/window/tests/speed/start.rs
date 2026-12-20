//! The first page of the app, and a thread of 1,000 turns: their time and their memory. The budgets hold for a release
//! build: `./dev bench`.

use crate::common::*;
use gpui_kit::test::TestWindowExt as _;
use stage::{Frames, Stage};
use std::time::{Duration, Instant};
use ui::prelude::*;
use window::{
    go::{Go, Target},
    screens,
};

/// The part of the start that the window does: the fonts, the design system, the views and the first frames. The target
/// of 500 ms for the start also holds the load of the program, the display and the engine. 64 ms on 2026-12-20.
const FIRST_PAGE: Duration = Duration::from_millis(100);
/// The target for a change of thread.
const CHANGE: Duration = Duration::from_millis(50);
/// The memory that the window keeps for 1,000 turns, after the user scrolls through all of them. 26 MB on 2026-12-20.
const LONG_THREAD: u64 = 40 << 20;

/// The memory of this process on the computer. Each test of nextest has its own process.
fn resident() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = status.lines().find_map(|line| line.strip_prefix("VmRSS:")).unwrap_or_default();
    line.trim().trim_end_matches("kB").trim().parse::<u64>().unwrap_or(0) << 10
}

fn megabytes(bytes: u64) -> u64 {
    bytes >> 20
}

#[test]
fn the_first_page_comes_within_its_budget() {
    let screen = screens::all().into_iter().find(|screen| screen.name == "thread").expect("the screen of a thread");
    let mut times: Vec<Duration> = (0..5)
        .map(|_| {
            let start = Instant::now();
            drop(screen.open(Look::default()).expect("the screen opens"));
            start.elapsed()
        })
        .collect();
    times.sort_unstable();
    let median = times[times.len() / 2];
    println!("the first page: {median:.1?}, from {:.1?} to {:.1?}", times[0], times[times.len() - 1]);
    if !cfg!(debug_assertions) {
        assert!(median <= FIRST_PAGE, "the first page takes {median:.1?}. The budget is {FIRST_PAGE:?}");
    }
}

#[test]
fn a_thread_of_1000_turns_opens_scrolls_and_keeps_little() {
    let mut stage = open("chat-long");
    let go = |thread: &'static str| {
        move |window: &mut Window, cx: &mut App| {
            window.dispatch_action(Box::new(Go(Target::Thread(thread.into()))), cx);
        }
    };
    stage.longest_wait(Duration::from_millis(200), go("th_spec"));
    let took = stage.longest_wait(Duration::from_millis(200), go("th_long"));
    println!("a change to a thread of 1,000 turns: the window waits {took:.1?} at most");

    // The older turns come in pages, so the scroll waits for the engine between two series of frames.
    let before = resident();
    let more =
        |stage: &mut Stage| replica(stage, |replica| replica.open.get(&"th_long".into()).is_none_or(|page| page.more));
    let mut series = Vec::new();
    while more(&mut stage) && series.len() < 200 {
        series.push(stage.frames(20, |_, window, cx| {
            window.scroll("log", ScrollDelta::Pixels(point(px(0.), px(400.))), cx);
        }));
        stage.wait(ANSWER);
    }
    let kept = resident().saturating_sub(before);
    let frames = Frames::join(series);
    println!("1,000 turns, scroll to the first: {frames}, {} MB more", megabytes(kept));
    assert!(!more(&mut stage), "the scroll reaches the first turn");
    if !cfg!(debug_assertions) {
        assert!(took <= CHANGE, "the change of thread takes {took:.1?}. The budget is {CHANGE:?}");
        assert!(frames.percentile(99.) <= stage::BUDGET, "{frames}");
        let budget = megabytes(LONG_THREAD);
        assert!(
            kept <= LONG_THREAD,
            "the window keeps {} MB for the thread. The budget is {budget} MB",
            megabytes(kept)
        );
    }
}
