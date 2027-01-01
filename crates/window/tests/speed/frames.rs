//! The time of a frame while a large diff scrolls. The budget holds for a release build:
//! `cargo test -p window --release --test speed frames -- --nocapture`

use gpui_kit::test::TestWindowExt as _;
use stage::{BUDGET, Stage};
use ui::prelude::{Look, ScrollDelta, point, px};

const FRAMES: usize = 600;

fn open(name: &str) -> Stage {
    let screen = window::screens::all().into_iter().find(|screen| screen.name == name).expect("the screen exists");
    screen.open(Look::default()).expect("the screen opens")
}

/// The first row of the diff that is on the screen.
fn first_line(stage: &mut Stage) -> usize {
    let row = stage.in_window(|window, _| (0..20_000_usize).find(|row| window.try_find(("line", *row)).is_some()));
    row.expect("a line is on the screen")
}

#[test]
fn a_diff_of_10_000_lines_scrolls_at_144_hz() {
    let mut stage = open("review-large");
    let before = first_line(&mut stage);
    let frames = stage.frames(FRAMES, |_, window, cx| {
        window.scroll("diff", ScrollDelta::Pixels(point(px(0.), px(-5. * 20.))), cx);
    });
    let rows = first_line(&mut stage) - before;
    println!("diff of 10 000 lines, {rows} rows in {FRAMES} frames: {frames}");
    assert!(rows > 1500, "each frame shows new lines, {rows} rows");
    if !cfg!(debug_assertions) {
        assert!(frames.percentile(99.) <= BUDGET, "{frames}");
    }
}

#[test]
fn a_large_map_draws_at_144_hz() {
    let mut stage = open("review-map-large");
    let frames = stage.frames(FRAMES / 4, |_, _, _| {});
    println!("map of a large pull request: {frames}");
    if !cfg!(debug_assertions) {
        assert!(frames.percentile(99.) <= BUDGET, "{frames}");
    }
}

#[test]
fn a_long_list_of_todos_scrolls_at_144_hz() {
    let mut stage = open("todo-many");
    let frames = stage.frames(FRAMES / 4, |_, window, cx| {
        window.scroll("todo", ScrollDelta::Pixels(point(px(0.), px(-20.))), cx);
    });
    println!("page of 200 todos: {frames}");
    if !cfg!(debug_assertions) {
        assert!(frames.percentile(99.) <= BUDGET, "{frames}");
    }
}

#[test]
fn the_activity_of_200_agents_scrolls_at_144_hz() {
    let mut stage = open("agents-activity-many");
    let frames = stage.frames(FRAMES / 4, |_, window, cx| {
        window.scroll("activity", ScrollDelta::Pixels(point(px(0.), px(-20.))), cx);
    });
    println!("activity of 200 agents: {frames}");
    if !cfg!(debug_assertions) {
        assert!(frames.percentile(99.) <= BUDGET, "{frames}");
    }
}

#[test]
fn the_questions_scroll_at_144_hz() {
    let mut stage = open("questions");
    let frames = stage.frames(FRAMES / 4, |_, window, cx| {
        window.scroll("questions", ScrollDelta::Pixels(point(px(0.), px(-5.))), cx);
    });
    println!("page of the questions: {frames}");
    if !cfg!(debug_assertions) {
        assert!(frames.percentile(99.) <= BUDGET, "{frames}");
    }
}

#[test]
fn a_sprint_of_400_tickets_scrolls_at_144_hz() {
    let mut stage = open("tickets-team-many");
    let first = |stage: &mut Stage| stage.in_window(|window, _| window.try_find("page-title").is_some());
    assert!(first(&mut stage), "the list starts at its head");
    let frames = stage.frames(FRAMES, |_, window, cx| {
        window.scroll("tickets", ScrollDelta::Pixels(point(px(0.), px(-5. * 4.))), cx);
    });
    println!("sprint of 400 tickets, {FRAMES} frames: {frames}");
    assert!(!first(&mut stage), "the list moves");
    if !cfg!(debug_assertions) {
        assert!(frames.percentile(99.) <= BUDGET, "{frames}");
    }
}
