//! The summary of the context: the user goes on while Claude writes it, then a card stands for the older messages.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use crate::common::*;
use protocol::{ThreadId, TurnState};
use std::time::Duration;

const CARD: usize = 3;

#[test]
fn the_user_reads_and_writes_while_claude_summarizes() {
    let mut stage = open("chat-summarizes");
    assert_eq!(label(&mut stage, "summarizes"), "Claude summarizes 6 messages");
    assert_eq!(label(&mut stage, "summary-clock"), "0:02");
    assert!(!is_there(&mut stage, "pause"), "a summary stops, it does not pause");
    stage.scroll("log", -400.);
    assert!(is_there(&mut stage, ("you", 0usize)), "the messages stay");

    stage.write("Then write the note.");
    stage.press("enter");
    stage.wait(ANSWER);
    let thread = ThreadId::from("th_summary");
    let last = replica(&mut stage, |replica| replica.open[&thread].turns.values().last().unwrap().clone());
    assert_eq!((last.text.as_str(), last.state), ("Then write the note.", TurnState::Queued));
    assert!(is_there(&mut stage, "summarizes"));
}

#[test]
fn the_user_stops_a_summary_and_keeps_the_messages() {
    let mut stage = open("chat-summarizes");
    stage.click("stop-summary");
    stage.wait(EFFECT);
    assert!(!is_there(&mut stage, "summarizes"));
    assert!(!is_there(&mut stage, "pause"), "Claude has nothing to go on with");
    assert!(!is_there(&mut stage, ("summary", CARD)));
    stage.scroll("log", -400.);
    assert!(is_there(&mut stage, ("you", 0usize)));
}

#[test]
fn the_messages_go_into_their_card_at_the_end_and_the_context_goes_down() {
    let mut stage = open("chat-tools");
    let full = label(&mut stage, "fill");
    stage.click("pause");
    stage.wait(EFFECT);
    stage.write("/compact");
    stage.press("escape");
    stage.press("enter");
    stage.wait(EFFECT);
    assert_eq!(label(&mut stage, "summarizes"), "Claude summarizes 1 message", "the work of a stop is no message");
    stage.wait(Duration::from_secs(8));
    assert!(!is_there(&mut stage, "summarizes"));
    assert!(is_there(&mut stage, ("summary", 1usize)));
    assert!(!is_there(&mut stage, ("you", 0usize)));
    assert_ne!(label(&mut stage, "fill"), full);
}

#[test]
fn a_card_stands_for_the_older_messages_until_a_click_shows_them() {
    let mut stage = open("chat-summary");
    assert_eq!(label(&mut stage, ("summary", CARD)), "Summary of 6 messages");
    assert!(!is_there(&mut stage, ("you", 0usize)));
    assert!(is_there(&mut stage, ("you", 4usize)), "the messages after the summary stay");

    stage.click(("show-messages", CARD));
    stage.scroll("log", -400.);
    assert!(is_there(&mut stage, ("you", 0usize)));
    stage.scroll("log", 400.);
    assert_eq!(label(&mut stage, ("show-messages", CARD)), "Hide the messages");
    stage.click(("show-messages", CARD));
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, ("you", 0usize)));
}

#[test]
fn a_search_goes_over_the_messages_of_the_summary() {
    let mut stage = open("chat-summary");
    stage.press("ctrl-f");
    stage.write("third time");
    stage.wait(EFFECT);
    assert!(is_there(&mut stage, ("you", 1usize)));
    stage.press("escape");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, ("you", 1usize)), "the card comes back with the end of the search");
}
