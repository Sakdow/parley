#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use interprocess::local_socket::{GenericFilePath, ListenerOptions, prelude::*};
use link::Event;
use protocol::{
    Live,
    wire::{self, ClientKind, FromEngine, ToEngine, VERSION},
};
use std::{path::PathBuf, sync::mpsc, thread, time::Duration};

/// A computer with a busy disk can hold a thread for 20 seconds. Only a test that fails waits for this time.
const LIMIT: Duration = Duration::from_secs(60);

type Listener = interprocess::local_socket::Listener;

/// Answers one connection as an engine of `build`. The result keeps the connection open.
fn welcome(listener: &Listener, build: &str) -> (link::Reader, link::Writer, ClientKind) {
    let (mut reader, mut writer) = link::split(listener.accept().unwrap());
    let Some(ToEngine::Hello { version: VERSION, client }) = wire::read(&mut reader, &mut Vec::new()).unwrap() else {
        panic!("a client says hello first")
    };
    wire::write(&mut writer, &FromEngine::Welcome { version: VERSION, engine: build.into(), pid: 1 }).unwrap();
    (reader, writer, client)
}

/// The connection of the next window to an engine of this build. A window looks at the engine before it connects.
fn window(listener: &Listener) -> (link::Reader, link::Writer) {
    loop {
        if let (reader, writer, ClientKind::Window) = welcome(listener, link::BUILD) {
            return (reader, writer);
        }
    }
}

/// Answers one window as an engine of this build, sends back one frame for each frame, then closes.
fn serve(listener: &Listener, frames: usize) {
    let (mut reader, mut writer) = window(listener);
    let mut line = Vec::new();
    for _ in 0..frames {
        wire::read::<ToEngine>(&mut reader, &mut line).unwrap();
        wire::write(&mut writer, &FromEngine::Behind).unwrap();
    }
}

#[test]
fn a_second_engine_sees_the_first_one() {
    let folder = tempfile::tempdir().unwrap();
    let first = link::listen(folder.path()).unwrap();
    // The second engine stops its wait before the answer of a slow computer, so the end of this thread says nothing.
    thread::spawn(move || drop(welcome(&first.listener, link::BUILD)));
    let error = link::listen(folder.path()).map(drop).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::AddrInUse);
}

#[test]
fn an_engine_that_does_not_answer_yet_keeps_its_folder() {
    let folder = tempfile::tempdir().unwrap();
    let _first = link::listen(folder.path()).unwrap();
    let error = link::listen(folder.path()).map(drop).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::AddrInUse);
}

#[test]
fn the_file_of_a_dead_engine_does_not_block() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(link::socket_path(folder.path()), "").unwrap();
    link::listen(folder.path()).unwrap();
}

#[test]
fn the_socket_of_a_dead_engine_does_not_block() {
    let folder = tempfile::tempdir().unwrap();
    let path = link::socket_path(folder.path());
    // A program that the dead engine starts at its end keeps a copy of its socket for a moment.
    let name = path.to_fs_name::<GenericFilePath>().unwrap();
    let _copy = ListenerOptions::new().name(name).create_sync().unwrap();
    link::listen(folder.path()).unwrap();
}

#[test]
fn a_connection_comes_back() {
    let folder = tempfile::tempdir().unwrap();
    let listener = link::listen(folder.path()).unwrap().listener;
    let server = thread::spawn(move || {
        serve(&listener, 1);
        serve(&listener, 1);
    });
    let (events, seen) = mpsc::channel();
    let engine = PathBuf::from("/no/engine");
    let out = link::keep(folder.path().into(), engine, Vec::new, move |event| drop(events.send(event)));
    for _ in 0..2 {
        loop {
            match seen.recv_timeout(LIMIT).unwrap() {
                Event::Connected => break,
                Event::Lost | Event::Failed { .. } => {}
                event @ (Event::Handover { .. } | Event::Elsewhere { .. }) => {
                    panic!("the build is the same: {event:?}")
                }
                event @ Event::WentBack { .. } => panic!("a build out of an installation has no trial: {event:?}"),
                Event::Frame(frame) => panic!("{frame:?}"),
            }
        }
        out.send(ToEngine::Follow { seq: 1 });
        assert!(out.settle(LIMIT), "the frame leaves before a quit");
        assert!(matches!(seen.recv_timeout(LIMIT).unwrap(), Event::Frame(_)));
    }
    server.join().unwrap();
}

#[test]
fn another_version_is_refused() {
    let folder = tempfile::tempdir().unwrap();
    let listener = link::listen(folder.path()).unwrap().listener;
    let server = thread::spawn(move || {
        let (mut reader, mut writer) = link::split(listener.accept().unwrap());
        // A close with a frame that nobody read resets the connection, and the client loses the answer.
        wire::read::<ToEngine>(&mut reader, &mut Vec::new()).unwrap();
        wire::write(&mut writer, &FromEngine::Welcome { version: VERSION + 1, engine: "test".into(), pid: 1 }).unwrap();
    });
    let error = link::connect(folder.path(), ClientKind::Tool).map(drop).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::Unsupported);
    server.join().unwrap();
}

/// Plays the engine of another build on each connection. It sends each frame that it gets from a window to `frames`.
fn other_engine(listener: Listener, version: u32, frames: mpsc::Sender<ToEngine>) {
    thread::spawn(move || {
        while let Ok(stream) = listener.accept() {
            let frames = frames.clone();
            thread::spawn(move || {
                let (mut reader, mut writer) = link::split(stream);
                let mut line = Vec::new();
                let hello = wire::read::<ToEngine>(&mut reader, &mut line).unwrap();
                wire::write(&mut writer, &FromEngine::Welcome { version, engine: "other".into(), pid: 1 }).unwrap();
                while let Ok(Some(frame)) = wire::read::<ToEngine>(&mut reader, &mut line) {
                    assert!(matches!(hello, Some(ToEngine::Hello { client: ClientKind::Window, .. })), "{frame:?}");
                    let _ = frames.send(frame);
                }
            });
        }
    });
}

fn takes_the_data_from(version: u32) {
    let folder = tempfile::tempdir().unwrap();
    let (stops, asked) = mpsc::channel();
    other_engine(link::listen(folder.path()).unwrap().listener, version, stops);
    let (events, seen) = mpsc::channel();
    let out = link::keep(folder.path().into(), "/no/engine".into(), Vec::new, move |event| drop(events.send(event)));
    assert!(matches!(seen.recv_timeout(LIMIT).unwrap(), Event::Handover { build } if build == "other"));
    let stop = ToEngine::Shutdown { when_idle: true, by: Some(link::BUILD.into()) };
    assert_eq!(asked.recv_timeout(LIMIT).unwrap(), stop, "the turns that run end first");
    thread::sleep(Duration::from_secs(2));
    assert!(asked.try_recv().is_err(), "the window asks one time");
    assert!(seen.try_recv().is_err(), "the window tells it one time");
    out.send(ToEngine::Windows { count: 0 });
    let closed = asked.recv_timeout(LIMIT).unwrap();
    assert_eq!(closed, ToEngine::Windows { count: 0 }, "the engine that ends hears that the user closes the window");
}

#[test]
fn a_new_window_takes_the_data_from_an_engine_of_another_build() {
    takes_the_data_from(VERSION);
}

#[test]
fn a_new_window_takes_the_data_from_an_engine_of_another_version() {
    takes_the_data_from(VERSION + 1);
}

#[test]
fn a_window_whose_engine_hands_over_waits_until_the_user_takes_the_data_back() {
    let folder = tempfile::tempdir().unwrap();
    let listener = link::listen(folder.path()).unwrap().listener;
    let (stops, asked) = mpsc::channel();
    thread::spawn(move || {
        let (reader, mut writer) = window(&listener);
        wire::write(&mut writer, &FromEngine::Live(Live::Handover { to: "other".into() })).unwrap();
        drop((reader, writer));
        other_engine(listener, VERSION, stops);
    });
    let (events, seen) = mpsc::channel();
    let out = link::keep(folder.path().into(), "/no/engine".into(), Vec::new, move |event| drop(events.send(event)));
    let next = || loop {
        match seen.recv_timeout(LIMIT).unwrap() {
            Event::Frame(_) => {}
            event => return event,
        }
    };
    assert!(matches!(next(), Event::Connected));
    assert!(matches!(next(), Event::Lost));
    assert!(matches!(next(), Event::Elsewhere { build } if build == "other"));
    thread::sleep(Duration::from_secs(2));
    assert!(asked.try_recv().is_err(), "the window leaves the data to the other build");
    out.claim();
    assert!(matches!(next(), Event::Handover { build } if build == "other"));
    let stop = ToEngine::Shutdown { when_idle: true, by: Some(link::BUILD.into()) };
    assert_eq!(asked.recv_timeout(LIMIT).unwrap(), stop);
}

#[test]
fn a_window_takes_the_data_again_when_the_other_build_ends() {
    let folder = tempfile::tempdir().unwrap();
    let listener = link::listen(folder.path()).unwrap().listener;
    thread::spawn(move || {
        let (reader, mut writer) = window(&listener);
        wire::write(&mut writer, &FromEngine::Live(Live::Handover { to: "other".into() })).unwrap();
        drop((reader, writer));
        for _ in 0..2 {
            welcome(&listener, "other");
        }
    });
    let (events, seen) = mpsc::channel();
    let _out = link::keep(folder.path().into(), "/no/engine".into(), Vec::new, move |event| drop(events.send(event)));
    let next = || loop {
        match seen.recv_timeout(LIMIT).unwrap() {
            Event::Frame(_) => {}
            event => return event,
        }
    };
    assert!(matches!(next(), Event::Connected));
    assert!(matches!(next(), Event::Lost));
    assert!(matches!(next(), Event::Elsewhere { .. }));
    let Event::Failed { why, rests: false } = next() else { panic!("no engine answers, so the window starts its own") };
    assert!(why.starts_with("/no/engine does not start"), "{why}");
}

#[test]
fn the_greeting_leaves_before_the_connection_is_told() {
    let folder = tempfile::tempdir().unwrap();
    let listener = link::listen(folder.path()).unwrap().listener;
    let server = thread::spawn(move || {
        let (mut reader, mut writer) = window(&listener);
        let mut line = Vec::new();
        let first = wire::read::<ToEngine>(&mut reader, &mut line).unwrap();
        wire::write(&mut writer, &FromEngine::Behind).unwrap();
        first
    });
    let (events, seen) = mpsc::channel();
    let greeting = || vec![ToEngine::Follow { seq: 7 }];
    let _out = link::keep(folder.path().into(), "/no/engine".into(), greeting, move |event| drop(events.send(event)));
    assert!(matches!(seen.recv_timeout(LIMIT).unwrap(), Event::Connected));
    assert!(matches!(seen.recv_timeout(LIMIT).unwrap(), Event::Frame(_)));
    assert!(matches!(server.join().unwrap(), Some(ToEngine::Follow { seq: 7 })));
}
