//! The time of a frame in the editor and in the tree. The budget holds for a release build:
//! `cargo test -p window --release --test speed code_frames -- --nocapture --test-threads 1`

use crate::common::*;
use gpui_kit::test::TestWindowExt as _;
use protocol::{Command, TextEdit};
use stage::{BUDGET, Frames, Stage};
use std::time::{Duration, Instant};
use ui::prelude::*;
use window::{
    client::Ask as _,
    go::{Go, Target},
};

const FRAMES: usize = 600;

fn check(name: &str, frames: &Frames) {
    println!("{name}: {frames}");
    if !cfg!(debug_assertions) {
        assert!(frames.percentile(99.) <= BUDGET, "{name}: {frames}");
    }
}

fn by(lines: f32) -> ScrollDelta {
    ScrollDelta::Pixels(point(px(0.), px(-20. * lines)))
}

/// The work of a frame that also has a key: the change of the text, then the drawing.
fn with_key(stage: &mut Stage, count: usize, key: impl Fn(usize) -> &'static str) -> Frames {
    let times = (0..count).map(|index| {
        let stroke = Keystroke::parse(key(index)).expect("a key");
        stage.in_window(|window, cx| {
            let start = Instant::now();
            window.dispatch_keystroke(stroke, cx);
            window.render_frame(cx);
            start.elapsed()
        })
    });
    Frames::new(times.collect())
}

/// What the window cannot do in one frame is a freeze that the user sees.
fn check_wait(name: &str, took: Duration) {
    println!("{name}: the window waits {took:.2?} at most");
    if !cfg!(debug_assertions) {
        assert!(took <= BUDGET, "{name}: {took:.2?}");
    }
}

fn open_file(stage: &mut Stage, path: &str, line: Option<u32>) -> Duration {
    let file = Target::File { repo: "repo_nodes".into(), path: path.into(), line };
    let took =
        stage.longest_wait(Duration::from_millis(200), |window, cx| window.dispatch_action(Box::new(Go(file)), cx));
    assert!(is_there(stage, "editor") || is_there(stage, "document"), "{path} is open");
    took
}

#[test]
fn a_file_opens_and_the_window_does_not_wait() {
    let mut stage = open("code");
    for path in ["search/db.ts", "search/operations.ts", "README.md"] {
        check_wait(path, open_file(&mut stage, path, None));
    }
}

#[test]
fn a_file_of_20_000_lines_opens() {
    let mut stage = open("code");
    let took = open_file(&mut stage, "fixtures/pages.ts", Some(12_000));
    println!("a file of 20 000 lines: the window waits {took:.2?} at most");
}

#[test]
fn a_long_file_scrolls_at_144_hz() {
    let mut stage = open("long");
    let frames = stage.frames(FRAMES, |_, window, cx| window.scroll("editor", by(5.), cx));
    check("scroll of 20 000 lines", &frames);
}

#[test]
fn a_letter_in_a_long_file_is_one_frame() {
    let mut stage = open("long");
    let before = stage.find("save").is_some();
    let frames = with_key(&mut stage, 200, |index| if index % 20 == 19 { "enter" } else { "a" });
    assert!(!before && stage.find("save").is_some(), "the letters are in the text");
    check("letters in 20 000 lines", &frames);
}

#[test]
fn the_tree_scrolls_at_144_hz() {
    let mut stage = open("code-files");
    let frames = stage.frames(FRAMES, |index, window, cx| {
        window.scroll("explorer", by(if index % 20 < 10 { 1. } else { -1. }), cx);
    });
    check("scroll of the tree", &frames);
}

/// A section with a title, two texts, a list and a code.
fn section(index: usize) -> String {
    format!(
        "\n## Part {index}\n\nThe node reads a **question** and gives the [pages](db.ts#L{index}) that answer it.\n\n\
         - One line with `code` in it\n- Another line, a little longer than the first one\n\n```sh\nrun {index}\n```\n\n\
         A last text, on one line or on two, as the width of the panel gives it the room that it needs to show.\n"
    )
}

#[test]
fn a_long_page_scrolls_at_144_hz() {
    let mut stage = open("page");
    let end = (u32::MAX, 1);
    let text = (0..400).map(section).collect();
    let edit = TextEdit { path: "search/README.md".into(), from: end, to: end, text };
    stage.update(|cx| cx.command(Command::ApplyEdits { repo: "repo_nodes".into(), edits: vec![edit] }));
    stage.wait(Duration::from_millis(600));
    let frames = stage.frames(FRAMES, |_, window, cx| window.scroll("document", by(5.), cx));
    check("scroll of a page of 2 000 blocks", &frames);
}
