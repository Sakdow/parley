#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

//! One test in its own process, because it measures the processor time of the process.

use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};
use terminal::{Event, Options, Shell, Terminal};

const PATIENCE: Duration = Duration::from_secs(20);

fn open(script: &str) -> (Terminal, Receiver<Event>) {
    let (send, received) = channel();
    let shell = Some(Shell { program: "/bin/sh".into(), args: vec!["-c".into(), script.into()] });
    let options = Options { cwd: "/".into(), shell, env: vec![], cols: 120, rows: 40, history: 5_000, group: None };
    (Terminal::open(options, move |event| drop(send.send(event))).unwrap(), received)
}

fn processor_ticks() -> Option<u64> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    let fields: Vec<_> = stat.rsplit_once(") ")?.1.split(' ').collect();
    Some(fields[11].parse::<u64>().ok()? + fields[12].parse::<u64>().ok()?)
}

#[test]
fn an_idle_terminal_is_free_and_a_key_shows_fast() {
    let (terminal, events) = open("stty raw; printf ready; cat");
    events.recv_timeout(PATIENCE).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    while events.try_recv().is_ok() {}

    let mut times: Vec<Duration> = (0..30)
        .map(|_| {
            let start = Instant::now();
            terminal.type_bytes("a");
            while !matches!(events.recv_timeout(PATIENCE).unwrap(), Event::Frame(_)) {}
            let time = start.elapsed();
            std::thread::sleep(Duration::from_millis(10));
            time
        })
        .collect();
    times.sort();
    println!("a key shows after {:?} (median), {:?} (slowest)", times[times.len() / 2], times[times.len() - 1]);
    assert!(times[times.len() / 2] < Duration::from_millis(5), "{times:?}");

    let (_gone, ended) = open("exec sleep 0.5 </dev/null >/dev/null 2>&1");
    let before = processor_ticks();
    while !matches!(ended.recv_timeout(PATIENCE).unwrap(), Event::Exited(_)) {}
    let Some((before, after)) = before.zip(processor_ticks()) else {
        return eprintln!("skipped: this system has no /proc");
    };
    println!("processor time of two idle terminals during 500 ms: {} ms", (after - before) * 10);
    assert!(after - before < 10);
}
