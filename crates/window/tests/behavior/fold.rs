//! The thread folds to a rail, so the panel takes the width, and comes back.

use crate::common::{ANSWER, dispatch, is_there, label, open};
use window::go::{Go, Target, TogglePanel, ToggleThread};

/// The button that sends a message stands for the thread.
const THREAD: &str = "send";

#[test]
fn the_thread_folds_and_comes_back() {
    let mut stage = open("thread");
    dispatch(&mut stage, TogglePanel);
    assert!(is_there(&mut stage, THREAD));
    assert_eq!(label(&mut stage, "toggle-thread"), "Full width");
    let open = stage.find("toggle-thread").unwrap().bounds();

    stage.click("toggle-thread");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, THREAD), "the panel takes the width");
    assert!(is_there(&mut stage, "thread-rail"));
    assert_eq!(label(&mut stage, "toggle-thread"), "Show thread");
    assert_eq!(stage.find("toggle-thread").unwrap().bounds(), open, "the button keeps its place");

    stage.click("toggle-thread");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, THREAD));
    assert!(!is_there(&mut stage, "thread-rail"));
}

#[test]
fn a_click_on_the_rail_brings_the_thread_back() {
    let mut stage = open("thread");
    dispatch(&mut stage, ToggleThread);
    assert!(!is_there(&mut stage, THREAD));
    stage.click("thread-rail");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, THREAD));
    assert!(is_there(&mut stage, "lens-title"), "the panel stays beside the thread");
}

#[test]
fn a_hidden_panel_gives_the_thread_back() {
    let mut stage = open("thread");
    dispatch(&mut stage, ToggleThread);
    dispatch(&mut stage, TogglePanel);
    assert!(is_there(&mut stage, THREAD), "without the panel, the thread shows");
    assert!(!is_there(&mut stage, "toggle-thread"));

    dispatch(&mut stage, TogglePanel);
    assert!(is_there(&mut stage, THREAD), "the panel opens beside the thread");
}

#[test]
fn the_key_opens_a_hidden_panel_in_the_whole_width() {
    let mut stage = open("thread");
    assert!(!is_there(&mut stage, "lens-title"));
    dispatch(&mut stage, ToggleThread);
    assert!(is_there(&mut stage, "thread-rail"));
    assert!(is_there(&mut stage, "lens-title"));
}

#[test]
fn the_keys_work_beside_an_empty_panel() {
    let mut stage = open("code-same");
    stage.press("ctrl-shift-m");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "thread-rail"));
    stage.press("ctrl-k");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "palette"));
    stage.press("escape");
    assert!(!is_there(&mut stage, "palette"));
    stage.press("ctrl-shift-m");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, THREAD), "the same key brings the thread back");
}

#[test]
fn the_rail_says_that_claude_works() {
    let mut stage = open("working");
    dispatch(&mut stage, ToggleThread);
    assert_eq!(label(&mut stage, "thread-mark"), "Claude working");
}

#[test]
fn a_thread_opens_without_the_panel() {
    let mut stage = open("thread");
    assert!(!is_there(&mut stage, "lens-title"));
    dispatch(&mut stage, Go(Target::New));
    stage.write("Find why the pages are cut");
    stage.press("enter");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "ask"));
    assert!(is_there(&mut stage, "pause"), "the new thread shows, and Claude works");
    assert!(!is_there(&mut stage, "lens-title"), "the user opens the panel when needed");

    dispatch(&mut stage, TogglePanel);
    assert!(is_there(&mut stage, "lens-title"));
}
