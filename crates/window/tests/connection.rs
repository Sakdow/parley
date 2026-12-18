//! The window and the connection to the engine.

use demo::Demo;
use protocol::{
    Query, Reply,
    wire::{FromEngine, ToEngine},
};
use stage::Stage;
use std::{cell::RefCell, rc::Rc, time::Duration};
use ui::prelude::Look;
use window::client::{Ask as _, Client, Incoming, Link};

/// The window reads the messages of the engine in batches. This is more than the time between two of them.
const BATCH: Duration = Duration::from_millis(5);

fn discovers(frames: &RefCell<Vec<ToEngine>>) -> usize {
    let is_one = |frame: &&ToEngine| matches!(frame, ToEngine::Query { query: Query::Discover { .. }, .. });
    frames.borrow().iter().filter(is_one).count()
}

/// The state of the demo, without its workspaces, so the window shows the welcome page.
fn empty_state() -> FromEngine {
    let mut answers = Demo::new().handle(ToEngine::Query { id: "state".into(), query: Query::Snapshot });
    let Some(FromEngine::Reply { result: Ok(Reply::Snapshot(state)), .. }) = answers.first_mut() else {
        panic!("the demo gives the state")
    };
    state.workspaces.clear();
    answers.remove(0)
}

#[test]
fn what_the_window_asks_before_the_connection_waits_for_it() {
    let mut stage = Stage::new(Look::default()).expect("a stage");
    let (engine, input) = async_channel::unbounded();
    let sent = Rc::new(RefCell::new(Vec::new()));
    let frames = sent.clone();
    let link = Link { out: Box::new(move |frame| frames.borrow_mut().push(frame)), input, claim: Box::new(|| {}) };
    stage.update(|cx| {
        Client::install(link, None, jiff::tz::TimeZone::UTC, cx);
        window::open_window(None, None, cx);
    });
    assert!(sent.borrow().is_empty(), "nothing can leave: {:?}", sent.borrow());

    engine.try_send(Incoming::Connected).expect("the window listens");
    stage.settle();
    assert_eq!(discovers(&sent), 0, "before its first state, the window does not know if the user has a workspace");
    let is_snapshot = |frame: &ToEngine| matches!(frame, ToEngine::Query { query: Query::Snapshot, .. });
    assert!(!sent.borrow().iter().any(is_snapshot), "the link asks for the state");
    engine.try_send(Incoming::Frame(Box::new(empty_state()))).expect("the window listens");
    stage.wait(BATCH);
    assert_eq!(discovers(&sent), 1, "the welcome page asks for the repositories");

    engine.try_send(Incoming::Lost).expect("the window listens");
    engine.try_send(Incoming::Connected).expect("the window listens");
    stage.wait(BATCH);
    assert_eq!(discovers(&sent), 1, "a question of the last connection has its refusal, so it does not leave again");

    engine.try_send(Incoming::Frame(Box::new(empty_state()))).expect("the window listens");
    stage.wait(BATCH);
    assert_eq!(discovers(&sent), 2, "the page asks again when the engine is back");
}

#[test]
fn the_first_frame_shows_what_the_engine_sent_while_the_window_opened() {
    let mut stage = Stage::new(Look::default()).expect("a stage");
    let (engine, input) = async_channel::unbounded();
    let sent = Rc::new(RefCell::new(Vec::new()));
    let frames = sent.clone();
    let link = Link { out: Box::new(move |frame| frames.borrow_mut().push(frame)), input, claim: Box::new(|| {}) };
    stage.update(|cx| Client::install(link, None, jiff::tz::TimeZone::UTC, cx));
    let mut demo = Demo::new();
    engine.try_send(Incoming::Connected).expect("the window listens");
    for answer in window::client::greeting().into_iter().flat_map(|frame| demo.handle(frame)) {
        engine.try_send(Incoming::Frame(Box::new(answer))).expect("the window listens");
    }

    stage.update(|cx| window::open_window(None, None, cx));
    stage.settle();
    let sent = RefCell::new(sent.borrow().clone());
    let pages = sent
        .borrow()
        .iter()
        .filter(|frame| matches!(frame, ToEngine::Query { query: Query::Thread { .. }, .. }))
        .count();
    assert_eq!(pages, 0, "the thread is in the replica before the window: {:?}", sent.borrow());
    assert_eq!(discovers(&sent), 0, "the window opens on the thread, not on the welcome page");
}

#[test]
fn the_replica_forgets_a_thread_that_no_window_shows() {
    let mut stage = Stage::new(Look::default()).expect("a stage");
    stage.update(window::screens::install_demo);
    let thread: protocol::ThreadId = "th_bug".into();
    for _ in 0..2 {
        stage.update(|cx| window::open_window(None, Some(window::Page::Thread(thread.clone())), cx));
    }
    stage.wait(BATCH);
    let is_open = |stage: &mut Stage| stage.update(|cx| cx.replica().open.contains_key(&"th_bug".into()));
    assert!(is_open(&mut stage), "two windows show it");

    let windows = stage.windows();
    stage.update(|cx| drop(windows[0].update(cx, |_, window, _| window.remove_window())));
    assert!(is_open(&mut stage), "one window still shows it");
    stage.update(|cx| drop(windows[1].update(cx, |_, window, _| window.remove_window())));
    assert!(!is_open(&mut stage), "no window shows it");
}
