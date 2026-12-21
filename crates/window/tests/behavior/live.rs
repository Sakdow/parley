//! The plan that Claude follows during a turn: its button under the message box, and the plan above it.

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
fn the_plan_goes_away_when_the_turn_stops() {
    let mut stage = open("chat-live");
    command(&mut stage, Command::Stop { thread: "th_live".into() });
    stage.wait(EFFECT);
    assert!(!is_there(&mut stage, "plan-toggle"));
}
