//! The keys of the message box: a completion, its menus, and Escape.

use crate::common::*;
use protocol::ThreadId;
use stage::Stage;
use window::go::NewThread;

fn last_text(stage: &mut Stage) -> String {
    let live = ThreadId::from("th_live");
    replica(stage, |replica| replica.open[&live].turns.values().last().map(|turn| turn.text.clone()))
        .unwrap_or_default()
}

#[test]
fn a_completion_leaves_the_cursor_where_its_word_was() {
    let mut stage = open("chat-live");
    stage.write("look at @db.ts");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, ("suggestion", 0usize)));
    stage.press("enter");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, ("chip", 0usize)));
    stage.write("and answer");
    stage.press("enter");
    stage.wait(ANSWER);
    assert_eq!(last_text(&mut stage), "look at and answer");
}

#[test]
fn the_box_of_a_thread_that_just_started_finds_the_files() {
    let mut stage = open("chat-live");
    dispatch(&mut stage, NewThread);
    stage.write("Read the reader");
    stage.press("enter");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "place"), "the new thread shows");
    stage.write("look at @db.ts");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, ("suggestion", 0usize)));
}

#[test]
fn escape_closes_a_menu_of_the_new_thread_before_its_window() {
    let mut stage = open("chat-live");
    dispatch(&mut stage, NewThread);
    stage.click_in("ask", "mode");
    assert!(is_there(&mut stage, ("modes", 0usize)));
    stage.press("escape");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, ("modes", 0usize)));
    assert!(is_there(&mut stage, "place"), "the window that asks stays");
    stage.press("escape");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "place"));
}

#[test]
fn escape_closes_the_completions_of_the_new_thread_before_its_window() {
    let mut stage = open("chat-live");
    dispatch(&mut stage, NewThread);
    stage.write("look at @db.ts");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, ("suggestion", 0usize)));
    stage.press("escape");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, ("suggestion", 0usize)));
    assert!(is_there(&mut stage, "place"));
}

#[test]
fn a_choice_with_the_keys_gives_the_keyboard_back() {
    let mut stage = open("chat-live");
    stage.click("mode");
    stage.press("down");
    stage.press("down");
    stage.press("enter");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, ("modes", 0usize)));
    let mode = replica(&mut stage, |replica| replica.threads[&ThreadId::from("th_live")].mode);
    assert_eq!(mode, protocol::Mode::ALL[1]);
}
