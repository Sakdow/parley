//! One test, because a process has one subscriber.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use protocol::{FaultReport, Process};
use std::{
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};

fn next(faults: &Receiver<FaultReport>) -> FaultReport {
    faults.recv_timeout(Duration::from_secs(5)).expect("a fault arrives")
}

#[test]
fn a_process_explains_its_errors_and_its_slow_moments() {
    let folder = tempfile::tempdir().unwrap();
    let (send, faults) = channel();
    let guard = trace::start(trace::Options {
        process: Process::Engine,
        build: "0.1.0+abc".into(),
        folder: folder.path().into(),
        faults: Box::new(move |fault| drop(send.send(fault))),
    })
    .unwrap();

    trace::action("send_message");
    let home = std::env::var("HOME").unwrap();
    tracing::info_span!("brain.input", thread = "th_1").in_scope(|| {
        tracing::info_span!("store.commit", changes = 3).in_scope(|| {
            for _ in 0..50 {
                tracing::error!(code = "store.commit", error = format!("{home}/state.db is full"), "The commit failed");
            }
        });
    });
    let fault = next(&faults);
    assert_eq!(fault.code, "store.commit");
    assert_eq!(fault.message, "The commit failed. ~/state.db is full");
    assert_eq!(fault.file, "crates/trace/tests/trace.rs");
    assert_eq!(fault.spans, ["brain.input", "store.commit"]);
    assert_eq!(fault.trail, ["send_message"]);
    assert_eq!(fault.thread.as_ref().unwrap().as_str(), "th_1");
    assert_eq!(fault.count, 1);
    let rest = next(&faults);
    assert_eq!((rest.id(), rest.count), (fault.id(), 49), "an error in a loop is one report");

    let crash = std::thread::Builder::new().name("worker".into()).spawn(|| panic!("index 4 of {}", "a list")).unwrap();
    assert!(crash.join().is_err());
    let crash = next(&faults);
    assert!(crash.crash);
    assert_eq!(crash.message, "index 4 of a list");
    assert_eq!(crash.file, "crates/trace/tests/trace.rs");
    assert!(crash.backtrace.iter().any(|f| f.contains("crates/trace/tests/trace.rs")), "{:?}", crash.backtrace);
    assert_eq!(trace::take_crashes(folder.path()).len(), 1);
    assert!(trace::take_crashes(folder.path()).is_empty(), "a crash comes one time");

    let timings = trace::timings();
    assert!(timings.iter().any(|(name, count, ..)| name == "store.commit" && *count == 1));

    let runs = |name: &str| trace::timings().iter().any(|(known, ..)| known == name);
    drop(tracing::debug_span!("quiet").entered());
    trace::set_detailed(true);
    drop(tracing::debug_span!("detail").entered());
    trace::set_detailed(false);
    assert!(runs("detail") && !runs("quiet"), "only a detailed trace has the short operations");

    let start = Instant::now();
    for _ in 0..10_000 {
        let _span = tracing::info_span!("cheap").entered();
    }
    let cost = start.elapsed() / 10_000;
    println!("a span costs {cost:?}");
    assert!(cost < Duration::from_micros(20), "{cost:?}");

    let file = folder.path().join("trace.json");
    assert!(trace::dump(&file).unwrap() > 10_000);
    let events: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let commit = events.iter().find(|e| e["name"] == "store.commit").unwrap();
    assert_eq!(commit["args"]["detail"], "changes=3");

    drop(guard);
    let log = std::fs::read_to_string(folder.path().join("engine.jsonl")).unwrap();
    assert!(log.lines().all(|line| serde_json::from_str::<serde_json::Value>(line).is_ok()));
    assert!(log.contains("The commit failed"));
}
