//! The line over the page while the engine does not answer, and the card of an engine that does not start.

use crate::{
    common::*,
    engine::{Does, Engine},
};
use demo::Demo;
use protocol::{Change, Command, ThreadStatus, wire::ToEngine};
use stage::Stage;
use std::time::Duration;
use ui::prelude::*;
use window::{
    Page,
    client::{Ask as _, Failure, Incoming},
    go::{Go, Section, Target},
};

const SHORT: Duration = Duration::from_millis(200);
const LONG: Duration = Duration::from_millis(700);

fn opened() -> (Engine, Stage) {
    Engine::open(Demo::new(), Page::Thread("th_bug".into()))
}

fn comes_back(engine: &Engine, stage: &mut Stage) {
    engine.come(Incoming::Connected);
    stage.wait(ANSWER);
}

fn does_not_start(engine: &Engine, stage: &mut Stage, why: &str, rests: bool) {
    engine.come(Incoming::Failed(Failure { why: why.into(), log: Vec::new(), rests }));
    engine.come(Incoming::Lost);
    stage.wait(ANSWER);
}

#[test]
fn a_stop_that_ends_at_once_shows_nothing() {
    let (engine, mut stage) = opened();
    engine.lose(&mut stage);
    stage.wait(SHORT);
    assert!(!is_there(&mut stage, "engine-line"));
    comes_back(&engine, &mut stage);
    stage.wait(LONG);
    assert!(!is_there(&mut stage, "engine-line"), "nothing happened for the user");
}

#[test]
fn each_page_says_that_the_engine_stopped_until_it_is_back() {
    let (engine, mut stage) = opened();
    let high = |stage: &mut Stage| stage.find("top-bar").map(|bar| bar.bounds().size.height);
    let bar = high(&mut stage);
    engine.lose(&mut stage);
    stage.wait(LONG);
    assert_eq!(label(&mut stage, "engine-line"), "The engine stopped");
    for target in [Target::Work, Target::Reviews, Target::Settings(Section::About)] {
        dispatch(&mut stage, Go(target.clone()));
        assert!(is_there(&mut stage, "engine-line"), "{target:?} has no line");
    }
    assert_eq!(high(&mut stage), bar, "the top bar stays as it is");

    comes_back(&engine, &mut stage);
    assert_eq!(label(&mut stage, "engine-line"), "The engine is back");
    stage.wait(Duration::from_secs(3));
    assert!(!is_there(&mut stage, "engine-line"), "it goes away alone");
}

#[test]
fn tasks_that_the_stop_cut_keep_the_good_news_for_longer() {
    let mut stage = open("engine-back-cut");
    stage.wait(Duration::from_secs(4));
    assert!(is_there(&mut stage, "engine-line"), "the user has something to do");
    stage.wait(Duration::from_secs(6));
    assert!(!is_there(&mut stage, "engine-line"));
}

#[test]
fn only_the_tasks_of_this_stop_count() {
    let (engine, mut stage) = opened();
    let mut old = replica(&mut stage, |replica| replica.threads.values().next().cloned()).expect("a thread");
    old.status = ThreadStatus::Interrupted { at: protocol::Timestamp(demo::NOW.0 - 60_000) };
    engine.put(&mut stage, Change::Thread(old));
    let since = |stage: &mut Stage| stage.update(|cx| cx.replica().cut_since(demo::NOW));
    assert_eq!(since(&mut stage), 0);
}

#[test]
fn a_second_stop_during_the_good_news_is_red_again_at_once() {
    let (engine, mut stage) = opened();
    engine.lose(&mut stage);
    stage.wait(LONG);
    comes_back(&engine, &mut stage);
    engine.lose(&mut stage);
    assert_eq!(label(&mut stage, "engine-line"), "The engine stopped");
    comes_back(&engine, &mut stage);
    stage.wait(Duration::from_secs(3));
    assert!(!is_there(&mut stage, "engine-line"));
}

#[test]
fn an_engine_that_does_not_start_gives_its_reason_and_two_ways_out() {
    let (engine, mut stage) = opened();
    engine.lose(&mut stage);
    stage.wait(LONG);
    does_not_start(&engine, &mut stage, "The disk is full", false);
    assert!(!is_there(&mut stage, "engine-again"), "the first failures are for the link");
    does_not_start(&engine, &mut stage, "The disk is full", true);
    assert_eq!(label(&mut stage, "engine-line"), "The engine does not start");
    assert_eq!(label(&mut stage, "engine-why"), "The disk is full");
    assert!(!is_there(&mut stage, "engine-log"), "an empty log has no box");

    stage.click("engine-copy");
    assert_eq!(clipboard(&mut stage), "The engine does not start\nThe disk is full");
    stage.click("engine-again");
    stage.wait(ANSWER);
    assert_eq!(engine.claims.get(), 1);
    assert_eq!(label(&mut stage, "engine-line"), "The engine stopped", "the next try runs");
    does_not_start(&engine, &mut stage, "The disk is full", true);
    assert!(is_there(&mut stage, "engine-again"));
    comes_back(&engine, &mut stage);
    assert_eq!(label(&mut stage, "engine-line"), "The engine is back");
}

#[test]
fn the_card_copies_the_end_of_the_log() {
    let mut stage = open("engine-down");
    assert!(is_there(&mut stage, "engine-log"));
    stage.click("engine-copy");
    let copied = clipboard(&mut stage);
    assert!(copied.lines().count() == 6 && copied.contains("ERROR"), "{copied}");
}

#[test]
fn a_stop_that_another_build_asked_for_has_no_line() {
    let (engine, mut stage) = opened();
    engine.live(&mut stage, protocol::Live::Handover { to: "0.1.0-dev".into() });
    engine.lose(&mut stage);
    stage.wait(LONG);
    assert!(!is_there(&mut stage, "engine-line"));
}

#[test]
fn a_message_that_the_user_sends_while_the_engine_does_not_start_leaves_when_it_is_back() {
    let (engine, mut stage) = opened();
    engine.lose(&mut stage);
    stage.wait(LONG);
    stage.write("A long message");
    stage.press("enter");
    stage.wait(ANSWER);
    for rests in [false, true] {
        does_not_start(&engine, &mut stage, "The disk is full", rests);
    }
    let sent = || engine.heard.borrow().iter().filter(|one| matches!(one, Command::Send(_))).count();
    assert_eq!(sent(), 0);
    stage.click("engine-again");
    comes_back(&engine, &mut stage);
    assert_eq!(sent(), 1);
}

#[test]
fn a_message_that_the_engine_did_not_take_before_it_stopped_leaves_again() {
    let (engine, mut stage) = opened();
    engine.on.set(|frame| if matches!(frame, ToEngine::Command { .. }) { Does::Waits } else { Does::Answers });
    stage.write("A long message");
    stage.press("enter");
    stage.wait(ANSWER);
    engine.lose(&mut stage);
    engine.on.set(|_| Does::Answers);
    comes_back(&engine, &mut stage);
    let turns = || {
        let heard = engine.heard.borrow();
        let sent =
            heard.iter().filter_map(|one| if let Command::Send(one) = one { Some(one.turn.clone()) } else { None });
        sent.collect::<Vec<_>>()
    };
    assert_eq!(turns().len(), 2);
    assert_eq!(turns()[0], turns()[1], "the engine takes a turn one time");
    engine.lose(&mut stage);
    comes_back(&engine, &mut stage);
    assert_eq!(turns().len(), 2, "it has its answer now");
}
