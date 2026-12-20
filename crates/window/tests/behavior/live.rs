//! The strip under the thread while Claude works, and the plan that it follows.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use crate::common::*;
use protocol::Command;

#[test]
fn the_strip_shows_the_step_the_time_and_the_plan() {
    let mut stage = open("chat-live");
    assert!(is_there(&mut stage, "live"));
    assert_eq!(label(&mut stage, "plan-toggle"), "2 / 4");
    assert!(!is_there(&mut stage, "plan"), "the plan stays folded in the strip");

    stage.click("plan-toggle");
    assert!(is_there(&mut stage, "plan"));
    stage.click("plan-toggle");
    assert!(!is_there(&mut stage, "plan"));
}

#[test]
fn the_strip_goes_away_when_the_turn_stops() {
    let mut stage = open("chat-live");
    command(&mut stage, Command::Stop { thread: "th_live".into() });
    stage.wait(EFFECT);
    assert!(!is_there(&mut stage, "live"));
}
