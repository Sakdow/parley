//! The messages that wait for the end of the turn show above the message box. They change until they leave.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use crate::common::*;
use protocol::{Turn, TurnId};

fn turn(stage: &mut stage::Stage, id: &str) -> Option<Turn> {
    replica(stage, |replica| replica.open[&"th_live".into()].turns.values().find(|t| t.id == TurnId::from(id)).cloned())
}

#[test]
fn a_message_that_waits_changes_or_goes_above_the_message_box() {
    let mut stage = open("chat-queued");
    assert!(is_there(&mut stage, ("queued", 0usize)) && is_there(&mut stage, ("queued", 1usize)));
    assert!(!is_there(&mut stage, ("you", 1usize)), "the thread does not show them twice");

    stage.click(("queued-edit", 0usize));
    stage.write(" Avec un test.");
    stage.press("enter");
    stage.wait(ANSWER);
    let text = turn(&mut stage, "th_live_q1").unwrap().text;
    assert!(text.ends_with("markdown. Avec un test."), "{text}");
    assert!(!is_there(&mut stage, ("queued-save", 0usize)), "Enter saves and closes the editor");

    stage.click(("queued-remove", 1usize));
    stage.wait(ANSWER);
    assert!(turn(&mut stage, "th_live_q2").is_none());
    assert!(!is_there(&mut stage, ("queued", 1usize)));
}

#[test]
fn a_message_sent_now_goes_into_the_thread() {
    let mut stage = open("chat-queued");
    stage.click(("queued-now", 0usize));
    stage.wait(ANSWER);
    assert!(turn(&mut stage, "th_live_q1").unwrap().sent);
    assert!(is_there(&mut stage, ("you", 1usize)), "Claude reads it at its next step");
    assert!(!is_there(&mut stage, ("queued", 1usize)), "one message still waits");
}
