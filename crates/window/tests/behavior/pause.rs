//! The line over the message box while Claude works: a click pauses Claude, and a click at the same place takes it back.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use crate::common::*;
use protocol::{ThreadId, TurnState};
use stage::Stage;
use std::time::Duration;

fn last_state(stage: &mut Stage, thread: &str) -> TurnState {
    let thread = ThreadId::from(thread);
    replica(stage, |replica| replica.open[&thread].turns.values().last().unwrap().state.clone())
}

#[test]
fn a_click_pauses_claude_and_a_second_one_at_the_same_place_goes_on() {
    let mut stage = open("chat-live");
    assert_eq!(label(&mut stage, "now"), "Works on your message");
    assert_eq!(label(&mut stage, "pause"), "Pause");
    assert!(!is_there(&mut stage, "stop"), "one button stops Claude, and not two");
    let place = stage.find("pause").unwrap().bounds();

    stage.click("pause");
    assert_eq!(label(&mut stage, "pause"), "Resume", "the button changes before the engine answers");
    assert_eq!(label(&mut stage, "now"), "Paused");
    assert_eq!(stage.find("pause").unwrap().bounds(), place, "the button keeps its place");
    stage.wait(EFFECT);
    assert_eq!(last_state(&mut stage, "th_live"), TurnState::Stopped);
    assert_eq!(label(&mut stage, "pause"), "Resume");
    assert_eq!(stage.find("pause").unwrap().bounds(), place);

    stage.click("pause");
    assert_eq!(label(&mut stage, "pause"), "Pause");
    stage.wait(EFFECT);
    assert_eq!(last_state(&mut stage, "th_live"), TurnState::Running);
    assert_eq!(label(&mut stage, "pause"), "Pause");
}

#[test]
fn a_second_click_before_the_stop_takes_the_pause_back() {
    let mut stage = open("chat-live");
    stage.click("pause");
    stage.click("pause");
    assert_eq!(label(&mut stage, "pause"), "Pause");
    stage.wait(EFFECT);
    stage.wait(EFFECT);
    assert_eq!(last_state(&mut stage, "th_live"), TurnState::Running, "Claude goes on");
    assert_eq!(label(&mut stage, "pause"), "Pause");
}

#[test]
fn many_clicks_end_on_the_last_one() {
    let mut stage = open("chat-live");
    (0..7).for_each(|_| stage.click("pause"));
    assert_eq!(label(&mut stage, "pause"), "Resume");
    stage.wait(EFFECT);
    stage.wait(EFFECT);
    assert_eq!(last_state(&mut stage, "th_live"), TurnState::Stopped);
    assert_eq!(label(&mut stage, "pause"), "Resume");
}

#[test]
fn the_time_stops_with_claude() {
    let mut stage = open("chat-paused");
    let worked = label(&mut stage, "now-clock");
    stage.wait(Duration::from_secs(5));
    assert_eq!(label(&mut stage, "now-clock"), worked);
}

#[test]
fn a_message_takes_claude_out_of_its_pause() {
    let mut stage = open("chat-paused");
    assert_eq!(label(&mut stage, "pause"), "Resume");
    stage.write("Use two tries only.");
    stage.press("enter");
    stage.wait(EFFECT);
    assert_eq!(last_state(&mut stage, "th_paused"), TurnState::Running);
    assert_eq!(label(&mut stage, "pause"), "Pause");
}

#[test]
fn the_user_writes_right_after_a_click_on_pause() {
    let mut stage = open("chat-live");
    stage.click("pause");
    stage.write("Copy the plan too.");
    stage.press("enter");
    stage.wait(EFFECT);
    let thread = ThreadId::from("th_live");
    let last = replica(&mut stage, |replica| replica.open[&thread].turns.values().last().unwrap().text.clone());
    assert_eq!(last, "Copy the plan too.");
    assert_eq!(label(&mut stage, "pause"), "Pause");
    stage.wait(EFFECT);
    assert_eq!(last_state(&mut stage, "th_live"), TurnState::Running, "the message takes Claude out of its pause");
    assert_eq!(label(&mut stage, "pause"), "Pause");
}

#[test]
fn a_thread_at_rest_or_that_waits_for_a_limit_has_no_line() {
    for screen in ["thread", "chat-limited", "chat-limited-silent"] {
        let mut stage = open(screen);
        assert!(!is_there(&mut stage, "now") && !is_there(&mut stage, "pause"), "{screen}");
    }
}
