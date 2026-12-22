//! The line under the message box: the plan that Claude follows during a turn, and Remote Control.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use crate::common::*;
use protocol::Command;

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
fn the_plan_goes_away_when_the_turn_stops() {
    let mut stage = open("chat-live");
    command(&mut stage, Command::Stop { thread: "th_live".into() });
    stage.wait(EFFECT);
    assert!(!is_there(&mut stage, "plan-toggle"));
}
