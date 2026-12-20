//! A command that failed opens at the end of its output, and its error goes into the message box in one click.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use crate::common::*;

/// The step of `cargo clippy` in the thread of the screen.
const CLIPPY: usize = 3;

#[test]
fn the_error_of_a_failed_command_goes_into_the_message_box() {
    let mut stage = open("chat-failed");
    assert!(is_there(&mut stage, ("join-output", CLIPPY)), "the output opens without a click");
    assert_eq!(label(&mut stage, ("step", CLIPPY)), "Lance cargo clippy -p window -- -D warnings");

    stage.click(("join-output", CLIPPY));
    stage.press("enter");
    stage.wait(ANSWER);
    let sent = replica(&mut stage, |replica| {
        replica.open[&"th_failed".into()].turns.values().next_back().unwrap().text.clone()
    });
    assert!(sent.starts_with("```console\n$ cargo clippy -p window -- -D warnings\n"), "{sent}");
    assert!(sent.contains("could not compile `window`"), "the end of the whole output, past the head: {sent}");
    assert!(!sent.contains("Exit code"));
}

#[test]
fn a_failed_command_closes_like_the_others() {
    let mut stage = open("chat-failed");
    stage.click(("step", CLIPPY));
    assert!(!is_there(&mut stage, ("join-output", CLIPPY)));
}
