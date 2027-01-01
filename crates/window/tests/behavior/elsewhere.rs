//! A window while the engine of another build has the data. One build works on the threads at a time.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use crate::common::*;
use demo::Demo;
use protocol::{Query, wire::ToEngine};
use stage::Stage;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use ui::{Edition, prelude::*};
use window::{
    Page, Shell,
    client::{Client, Incoming, Link},
};

#[test]
fn a_build_of_development_with_the_data_covers_the_window() {
    let mut stage = open("elsewhere");
    let dev = Edition::Dev.product();
    assert_eq!(label(&mut stage, "elsewhere"), format!("{dev} is using your data"));
    assert!(is_there(&mut stage, "claim"));
}

#[test]
fn the_window_waits_while_the_other_build_ends_its_work() {
    let mut stage = open("elsewhere-ends");
    let dev = Edition::Dev.product();
    assert_eq!(label(&mut stage, "elsewhere"), format!("{dev} is finishing its work"));
    assert!(!is_there(&mut stage, "claim"), "the user already took the data back");
}

#[test]
fn the_user_interrupts_the_work_of_the_other_build() {
    let sent = Rc::new(RefCell::new(Vec::new()));
    let (mut stage, engine) = window_with(Rc::default(), {
        let sent = sent.clone();
        move |frame| sent.borrow_mut().push(frame)
    });
    engine.try_send(Incoming::Handover("2026.12.18.3".into())).unwrap();
    stage.wait(ANSWER);
    stage.click("interrupt");
    stage.wait(ANSWER);
    let stops = |frame: &ToEngine| matches!(frame, ToEngine::Shutdown { when_idle: false, by: None });
    assert_eq!(sent.borrow().iter().filter(|frame| stops(frame)).count(), 1);
}

#[test]
fn the_top_bar_says_which_build_takes_the_data_after_the_turns() {
    let mut stage = open("handover");
    let dev = Edition::Dev.product();
    assert_eq!(label(&mut stage, "engine-state"), format!("{dev} takes over after this task"));
    assert!(!is_there(&mut stage, "elsewhere"), "this window works until the end of the turns");
}

#[test]
fn the_user_takes_the_data_back_and_the_window_opens_when_its_engine_answers() {
    let claims = Rc::new(Cell::new(0));
    let (mut stage, engine) = window(claims.clone());
    engine.try_send(Incoming::Elsewhere("2026.12.18.3".into())).unwrap();
    stage.wait(ANSWER);
    let other = format!("Another version of {}", Edition::Release.product());
    assert_eq!(label(&mut stage, "elsewhere"), format!("{other} is using your data"));

    stage.click("claim");
    assert_eq!(claims.get(), 1);
    engine.try_send(Incoming::Handover("2026.12.18.3".into())).unwrap();
    stage.wait(ANSWER);
    assert_eq!(label(&mut stage, "elsewhere"), format!("{other} is finishing its work"));
    engine.try_send(Incoming::Connected).unwrap();
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "elsewhere"));
}

#[test]
fn a_window_that_restarts_does_not_offer_to_take_the_data_back() {
    let (mut stage, engine) = window(Rc::default());
    window::screens::restarting(&mut stage);
    engine.try_send(Incoming::Elsewhere("2026.12.18.3".into())).unwrap();
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "elsewhere"), "the new window has the data, and this one goes once it shows");
}

/// A window on the state of the demo, with a link that the test drives.
fn window(claims: Rc<Cell<u32>>) -> (Stage, async_channel::Sender<Incoming>) {
    window_with(claims, |_| {})
}

fn window_with(claims: Rc<Cell<u32>>, out: impl Fn(ToEngine) + 'static) -> (Stage, async_channel::Sender<Incoming>) {
    let mut stage = Stage::new(Look::default()).expect("a stage");
    let (engine, input) = async_channel::unbounded();
    let link = Link { out: Box::new(out), input, claim: Box::new(move || claims.set(claims.get() + 1)) };
    stage.update(|cx| Client::install(link, None, jiff::tz::TimeZone::UTC, cx));
    let page = Some(Page::Thread("th_bug".into()));
    stage.open(stage::SIZE, |window, cx| Shell::new(None, page, window, cx)).expect("the window opens");
    engine.try_send(Incoming::Connected).unwrap();
    let state = Demo::new().handle(ToEngine::Query { id: "state".into(), query: Query::Snapshot }).remove(0);
    engine.try_send(Incoming::Frame(Box::new(state))).unwrap();
    stage.wait(ANSWER);
    (stage, engine)
}
