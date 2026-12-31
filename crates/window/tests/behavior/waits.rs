//! A command goes on after the end of the turn: the conversation says it, and the user stops it there.

use crate::common::*;

/// The step of the command in the thread of the screen.
const TESTS: usize = 1;

#[test]
fn the_command_that_goes_on_shows_above_the_message_box_until_the_user_stops_it() {
    let mut stage = open("chat-waits");
    assert_eq!(label(&mut stage, "waits"), "Claude waits for a command");
    stage.click("stop-waits");
    stage.wait(EFFECT);
    assert!(!is_there(&mut stage, "waits"));
    assert!(!is_there(&mut stage, ("join-output", TESTS)), "a command that the user stopped is not a failure");
}

#[test]
fn a_conversation_at_rest_has_no_line_above_its_message_box() {
    let mut stage = open("chat-code");
    assert!(!is_there(&mut stage, "waits"));
}
