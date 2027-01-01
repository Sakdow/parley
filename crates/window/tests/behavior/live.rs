//! What moves around a conversation at work: the plan and Remote Control under the message box, and the name.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use crate::common::*;
use protocol::Command;
use stage::Stage;
use std::time::Duration;

#[test]
fn the_plan_opens_from_the_line_under_the_message_box() {
    let mut stage = open("chat-live");
    assert_eq!(label(&mut stage, "plan-toggle"), "Plan, 2 of 4 steps done");
    assert!(!is_there(&mut stage, "plan"), "the plan stays folded");

    stage.click("plan-toggle");
    assert!(is_there(&mut stage, "plan"));
    stage.click("plan-toggle");
    assert!(!is_there(&mut stage, "plan"));
}

#[test]
fn remote_control_turns_on_from_the_line_and_its_menu_turns_it_off() {
    let mut stage = open("chat-live");
    assert_eq!(label(&mut stage, "remote"), "Remote Control");
    stage.click("remote");
    assert_eq!(label(&mut stage, "remote"), "Remote Control, connecting");
    stage.wait(EFFECT);
    assert_eq!(label(&mut stage, "remote"), "Remote Control, on");

    stage.click("remote");
    assert!(is_there(&mut stage, ("remote-menu", 0usize)), "the menu opens above the line");
    stage.click(("remote-menu", 2usize));
    assert!(!is_there(&mut stage, ("remote-menu", 0usize)));
    assert_eq!(label(&mut stage, "remote"), "Remote Control");
}

#[test]
fn a_click_during_the_connection_takes_remote_control_back() {
    let mut stage = open("chat-live");
    stage.click("remote");
    stage.click("remote");
    stage.wait(EFFECT);
    stage.wait(EFFECT);
    assert_eq!(label(&mut stage, "remote"), "Remote Control");
}

#[test]
fn the_name_that_claude_gives_comes_in_the_head_and_in_the_sidebar() {
    let mut stage = open("chat-named");
    let names = |stage: &mut Stage| [label(stage, "subject-title"), label(stage, text("thread-th_tools"))];
    let before = names(&mut stage);
    assert_eq!(before[0], "Retry the held orders");
    stage.wait(Duration::from_secs(1));
    let after = names(&mut stage);
    assert_eq!(after[0], "Three tries for a held order");
    assert!(after[1].contains("Three tries for a held order"), "{}", after[1]);
}

#[test]
fn the_plan_goes_away_when_the_turn_stops() {
    let mut stage = open("chat-live");
    command(&mut stage, Command::Stop { thread: "th_live".into() });
    stage.wait(EFFECT);
    assert!(!is_there(&mut stage, "plan-toggle"));
}
