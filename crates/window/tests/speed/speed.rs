//! The time of a frame on the screens with the most rows. The budget holds for a release build:
//! `cargo test -p window --release --test speed speed:: -- --nocapture --test-threads 1`

use crate::common::open;
use gpui_kit::test::TestWindowExt as _;
use stage::{BUDGET, Frames};
use ui::prelude::{App, ElementId, ScrollDelta, Window, point, px};

const FRAMES: usize = 400;

/// The worst of 400 frames on a busy computer measures the system more than the app, so the check takes the 99th.
fn check(name: &str, frames: &Frames) {
    println!("{name}: {frames}");
    if !cfg!(debug_assertions) {
        assert!(frames.percentile(99.) <= BUDGET, "{name}: {frames}");
    }
}

fn scroll(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) {
    window.scroll(id, ScrollDelta::Pixels(point(px(0.), px(-60.))), cx);
}

#[test]
fn the_palette_with_500_lines() {
    let mut stage = open("palette-many");
    let frames = stage.frames(FRAMES, |_, window, cx| scroll("palette", window, cx));
    check("palette, 500 lines, scroll", &frames);
    stage.press("ctrl-a");
    let frames = stage.frames(60, |index, window, cx| {
        let text = if index % 2 == 0 { "t" } else { "e" };
        window.input(text, cx);
    });
    check("palette, 500 lines, one letter by frame", &frames);
}

#[test]
fn many_errors() {
    let mut stage = open("faults-many");
    check("244 errors, scroll", &stage.frames(FRAMES, |_, window, cx| scroll("fault-list", window, cx)));
}

/// Claude Code reads 2,000 lines of a file at most.
#[test]
fn a_whole_file_that_claude_read() {
    let mut stage = open("chat-read-long");
    check("2,000 lines in a thread, at rest", &stage.frames(FRAMES / 4, |_, _, _| {}));
    check("2,000 lines in a thread, scroll", &stage.frames(FRAMES, |_, window, cx| scroll("log", window, cx)));
}

#[test]
fn the_pages_without_a_long_list() {
    for name in ["settings", "tray", "faults-detail", "deliver-texts"] {
        check(name, &open(name).frames(FRAMES / 2, |_, _, _| {}));
    }
}
