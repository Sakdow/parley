//! The messages that wait for the end of the turn show above the message box. They change until they leave.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use crate::common::*;
use protocol::{Command, QueuedAction, Turn, TurnId};

fn turn(stage: &mut stage::Stage, id: &str) -> Option<Turn> {
    replica(stage, |replica| replica.open[&"th_live".into()].turns.values().find(|t| t.id == TurnId::from(id)).cloned())
}

#[test]
fn a_message_that_waits_changes_or_goes_above_the_message_box() {
    let mut stage = open("chat-queued");
    assert!(is_there(&mut stage, ("queued", 0usize)) && is_there(&mut stage, ("queued", 1usize)));
    assert!(!is_there(&mut stage, ("you", 1usize)), "the thread does not show them twice");

    stage.click(("queued-edit", 0usize));
    stage.write(" With a test.");
    stage.press("enter");
    stage.wait(ANSWER);
    let text = turn(&mut stage, "th_live_q1").unwrap().text;
    assert!(text.ends_with("Markdown. With a test."), "{text}");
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

#[test]
fn send_now_in_the_editor_sends_the_new_text() {
    let mut stage = open("chat-queued");
    stage.click(("queued-edit", 0usize));
    stage.write(" With a test.");
    stage.click(("queued-now", 0usize));
    stage.wait(ANSWER);
    let turn = turn(&mut stage, "th_live_q1").unwrap();
    assert!(turn.sent && turn.text.ends_with("Markdown. With a test."), "{}", turn.text);
}

#[test]
fn the_change_of_a_message_stays_when_the_user_edits_another_one() {
    let mut stage = open("chat-queued");
    stage.click(("queued-edit", 1usize));
    stage.write(" Then stop.");
    stage.click(("queued-edit", 0usize));
    stage.wait(ANSWER);
    assert_eq!(turn(&mut stage, "th_live_q2").unwrap().text, "Run clippy and all the tests. Then stop.");
    assert!(is_there(&mut stage, ("queued-save", 0usize)), "the other one is open");
}

#[test]
fn a_message_that_leaves_during_its_change_gives_the_new_text_to_the_box() {
    let mut stage = open("chat-queued");
    stage.click(("queued-edit", 1usize));
    stage.write(" Then stop.");
    command(&mut stage, Command::Queued { turn: "th_live_q2".into(), action: QueuedAction::SendNow });
    assert!(!is_there(&mut stage, ("queued-save", 1usize)));
    assert!(is_there(&mut stage, ("told-close", 1usize)), "the app says where the text is");

    stage.press("enter");
    stage.wait(ANSWER);
    let sent = replica(&mut stage, |replica| {
        replica.open[&"th_live".into()]
            .turns
            .values()
            .any(|turn| turn.text == "Run clippy and all the tests. Then stop.")
    });
    assert!(sent, "the new text was in the message box");
}

#[test]
fn a_message_that_leaves_without_a_change_closes_its_editor() {
    let mut stage = open("chat-queued");
    stage.click(("queued-edit", 1usize));
    command(&mut stage, Command::Queued { turn: "th_live_q2".into(), action: QueuedAction::SendNow });
    assert!(!is_there(&mut stage, ("queued-save", 1usize)));
    assert!(!is_there(&mut stage, ("told-close", 1usize)));
}

#[test]
fn alt_enter_holds_a_message_until_the_end_of_the_turn() {
    let mut stage = open("chat-live");
    stage.write("Then the tests");
    stage.press("alt-enter");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, ("queued", 0usize)));
    stage.write("No, the other file");
    stage.press("enter");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, ("queued", 1usize)), "Enter sends it now");
}

#[test]
fn a_message_that_waits_at_a_stop_says_that_claude_did_not_read_it() {
    let mut stage = open("chat-queued");
    command(&mut stage, Command::Stop { thread: "th_live".into() });
    stage.wait(EFFECT);
    let mut said =
        (0..12usize).filter_map(|at| stage.find(("ended", at))).filter_map(|line| line.label().map(String::from));
    assert!(said.any(|line| line == "Not sent. Claude did not read it."));
}

#[test]
fn a_message_that_waits_shows_what_goes_with_it() {
    for words in ["", "Read this first."] {
        let mut stage = open("chat-tools");
        stage.carry([demo::Demo::note()], "message");
        stage.drop_on("message");
        stage.wait(EFFECT);
        stage.write(words);
        stage.press("alt-enter");
        stage.wait(EFFECT);
        assert!(is_there(&mut stage, ("queued", 0usize)));
        assert!(is_there(&mut stage, "queued-files"), "{words:?}");
    }
}
