//! The debugger against a false adapter, on a port and on the standard streams.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

mod support;

use editor::debug::{Debugger, Target};
use protocol::DebugState;
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
use support::{LONG, Place};
use tokio::sync::mpsc::UnboundedReceiver;

type States = UnboundedReceiver<DebugState>;

fn go(files: &[(&str, &str)]) -> Place {
    let place = Place::new(files);
    place.write("main.go", "package main\n");
    place.link("private/bin/dlv");
    place
}

async fn start(place: &Place, program: &str, lines: &[u32]) -> (Debugger, States) {
    let breakpoints = BTreeMap::from([(program.to_owned(), lines.to_vec())]);
    let target = Target::Program(program.into());
    Debugger::start(&place.tools(), &place.root, &target, &breakpoints).await.unwrap()
}

async fn state(states: &mut States, wanted: impl Fn(&DebugState) -> bool) -> DebugState {
    let search = async {
        loop {
            let state = states.recv().await.expect("the session ended");
            if wanted(&state) {
                return state;
            }
        }
    };
    tokio::time::timeout(LONG, search).await.expect("the state never came")
}

async fn last(states: &mut States) -> DebugState {
    let search = async {
        let mut last = DebugState::default();
        while let Some(state) = states.recv().await {
            last = state;
        }
        last
    };
    tokio::time::timeout(LONG, search).await.expect("the session never ended")
}

fn names(state: &DebugState) -> Vec<&str> {
    state.variables.iter().map(|variable| variable.name.as_str()).collect()
}

#[tokio::test]
async fn a_program_stops_shows_its_variables_and_ends() {
    let place = go(&[]);
    let (debugger, mut states) = start(&place, "main.go", &[3, 5]).await;
    assert!(state(&mut states, |_| true).await.running);
    let stopped = state(&mut states, |state| state.stopped.is_some()).await;
    assert_eq!((stopped.running, stopped.stopped.as_deref()), (false, Some("Paused on breakpoint")));
    let frames: Vec<_> = stopped.frames.iter().map(|frame| (frame.path.as_deref(), frame.line)).collect();
    assert_eq!(frames, [(Some("main.go"), 3), (Some("/usr/lib/start.go"), 9)]);
    assert_eq!(names(&stopped), ["n", "cart", "Globals"]);
    assert_eq!(stopped.output, "started\n");

    let children = debugger.expand(11).await.unwrap();
    assert_eq!((children[0].name.as_str(), children[0].children), ("items", 12));
    debugger.expand(12).await.unwrap();
    let open = state(&mut states, |state| state.variables.len() == 6).await;
    assert_eq!(names(&open), ["n", "cart", "cart.items", "cart.items[0]", "cart.total", "Globals"]);

    debugger.select_frame(101);
    state(&mut states, |state| names(state) == ["argc"]).await;
    debugger.step_over();
    assert_eq!(state(&mut states, |state| state.stopped.as_deref() == Some("step")).await.frames[0].line, 4);
    debugger.resume();
    assert_eq!(
        state(&mut states, |state| state.frames.first().is_some_and(|frame| frame.line == 5)).await.frames.len(),
        2
    );
    debugger.resume();
    let end = last(&mut states).await;
    assert_eq!((end.running, end.stopped, end.frames.len()), (false, None, 0));
    assert_eq!(end.output, "started\nThe program ended with the code 0.\n");
    assert!(debugger.expand(11).await.is_err());
}

#[tokio::test]
async fn a_running_program_takes_new_breakpoints_a_pause_and_a_stop() {
    let place = go(&[("loop", "")]);
    let (debugger, mut states) = start(&place, "main.go", &[]).await;
    state(&mut states, |state| state.output.contains("started")).await;
    debugger.pause();
    state(&mut states, |state| state.stopped.as_deref() == Some("pause")).await;
    debugger.breakpoints("main.go", vec![8]);
    debugger.resume();
    assert_eq!(state(&mut states, |state| state.stopped.is_some() && state.frames[0].line == 8).await.frames.len(), 2);
    debugger.stop().await;
    assert_eq!(last(&mut states).await.stopped, None);
}

#[tokio::test]
async fn a_build_error_is_in_the_output() {
    let place = go(&[("broken", "")]);
    let (_debugger, mut states) = start(&place, "main.go", &[1]).await;
    let end = last(&mut states).await;
    assert!(end.output.contains("syntax error") && end.output.contains("The build failed."), "{}", end.output);
    assert!(!end.running);
}

#[tokio::test]
async fn a_stop_does_not_wait_for_a_stuck_adapter() {
    let place = go(&[("stuck", "")]);
    let (debugger, mut states) = start(&place, "main.go", &[3]).await;
    state(&mut states, |state| state.output.contains("started")).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let before = Instant::now();
    debugger.stop().await;
    assert!(before.elapsed() < Duration::from_secs(4));
}

#[tokio::test]
async fn the_end_of_the_adapter_ends_the_session() {
    let place = go(&[("fall", "")]);
    let (debugger, mut states) = start(&place, "main.go", &[3]).await;
    state(&mut states, |state| state.stopped.is_some()).await;
    debugger.step_in();
    let end = last(&mut states).await;
    assert!(end.output.contains("The debugger stopped. the fake adapter fell"), "{}", end.output);
}

#[tokio::test]
async fn python_talks_on_the_standard_streams() {
    let place = Place::new(&[("main.py", "x = 1\n")]);
    place.link("app/.venv/bin/python");
    std::fs::create_dir_all(place.base().join("private/debugpy/debugpy/adapter")).unwrap();
    let (debugger, mut states) = start(&place, "main.py", &[1]).await;
    state(&mut states, |state| state.stopped.is_some()).await;
    debugger.step_out();
    state(&mut states, |state| state.stopped.as_deref() == Some("step")).await;
    debugger.resume();
    assert!(last(&mut states).await.output.contains("code 0"));
}

#[tokio::test]
async fn javascript_follows_the_process_of_the_program() {
    let place = Place::new(&[("main.js", "")]);
    place.link("bin/node");
    std::fs::create_dir_all(place.base().join("private/js-debug/src")).unwrap();
    std::fs::write(place.base().join("private/js-debug/src/dapDebugServer.js"), "").unwrap();
    let (debugger, mut states) = start(&place, "main.js", &[2]).await;
    let stopped = state(&mut states, |state| state.stopped.is_some()).await;
    assert_eq!((stopped.frames[0].line, names(&stopped).len()), (2, 3));
    debugger.resume();
    state(&mut states, |state| state.output.contains("code 0")).await;
    debugger.stop().await;
    last(&mut states).await;
}

#[tokio::test]
async fn a_drop_ends_the_session() {
    let place = go(&[("loop", "")]);
    let (debugger, mut states) = start(&place, "main.go", &[]).await;
    drop(debugger);
    last(&mut states).await;
}
