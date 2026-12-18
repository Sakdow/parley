#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use interprocess::local_socket::{GenericFilePath, ListenerOptions, prelude::*};
use link::Event;
use protocol::wire::{self, ClientKind, FromEngine, ToEngine, VERSION};
use std::{path::PathBuf, sync::mpsc, thread, time::Duration};

const LIMIT: Duration = Duration::from_secs(10);

/// Answers one client as an engine of this build, sends back one frame for each frame, then closes.
fn serve(listener: &interprocess::local_socket::Listener, frames: usize) {
    let (mut reader, mut writer) = link::split(listener.accept().unwrap());
    let mut line = Vec::new();
    let hello = wire::read::<ToEngine>(&mut reader, &mut line).unwrap();
    assert!(matches!(hello, Some(ToEngine::Hello { version: VERSION, .. })));
    wire::write(&mut writer, &FromEngine::Welcome { version: VERSION, engine: link::BUILD.into(), pid: 1 }).unwrap();
    for _ in 0..frames {
        wire::read::<ToEngine>(&mut reader, &mut line).unwrap();
        wire::write(&mut writer, &FromEngine::Behind).unwrap();
    }
}

#[test]
fn a_second_engine_sees_the_first_one() {
    let folder = tempfile::tempdir().unwrap();
    let first = link::listen(folder.path()).unwrap();
    let server = thread::spawn(move || serve(&first.listener, 0));
    let error = link::listen(folder.path()).map(drop).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::AddrInUse);
    server.join().unwrap();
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
                Event::Lost => {}
                Event::Outdated => panic!("the version is the same"),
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
        let (_reader, mut writer) = link::split(listener.accept().unwrap());
        wire::write(&mut writer, &FromEngine::Welcome { version: VERSION + 1, engine: "test".into(), pid: 1 }).unwrap();
    });
    let error = link::connect(folder.path(), ClientKind::Tool).map(drop).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::Unsupported);
    server.join().unwrap();
}

#[test]
fn an_engine_of_another_version_is_asked_to_stop() {
    let folder = tempfile::tempdir().unwrap();
    let listener = link::listen(folder.path()).unwrap().listener;
    let server = thread::spawn(move || {
        loop {
            let (mut reader, mut writer) = link::split(listener.accept().unwrap());
            let mut line = Vec::new();
            wire::read::<ToEngine>(&mut reader, &mut line).unwrap();
            let welcome = FromEngine::Welcome { version: VERSION + 1, engine: "old".into(), pid: 1 };
            wire::write(&mut writer, &welcome).unwrap();
            if let Ok(Some(ToEngine::Shutdown { when_idle })) = wire::read(&mut reader, &mut line) {
                return when_idle;
            }
        }
    });
    let (events, seen) = mpsc::channel();
    let _out = link::keep(folder.path().into(), "/no/engine".into(), Vec::new, move |event| drop(events.send(event)));
    assert!(matches!(seen.recv_timeout(LIMIT).unwrap(), Event::Outdated));
    assert!(server.join().unwrap(), "the turns that run end first");
}

#[test]
fn an_engine_of_another_build_works_until_its_end() {
    let folder = tempfile::tempdir().unwrap();
    let listener = link::listen(folder.path()).unwrap().listener;
    let server = thread::spawn(move || {
        let mut asked = Vec::new();
        for _ in 0..2 {
            let (mut reader, mut writer) = link::split(listener.accept().unwrap());
            let mut line = Vec::new();
            wire::read::<ToEngine>(&mut reader, &mut line).unwrap();
            let welcome = FromEngine::Welcome { version: VERSION, engine: "other".into(), pid: 1 };
            wire::write(&mut writer, &welcome).unwrap();
            asked.push(wire::read::<ToEngine>(&mut reader, &mut line).unwrap());
        }
        asked
    });
    let (events, seen) = mpsc::channel();
    let out = link::keep(folder.path().into(), "/no/engine".into(), Vec::new, move |event| drop(events.send(event)));
    let mut connections = 0;
    while connections < 2 {
        if let Event::Connected = seen.recv_timeout(LIMIT).unwrap() {
            connections += 1;
        }
    }
    out.send(ToEngine::Follow { seq: 1 });
    let asked = server.join().unwrap();
    assert_eq!(asked[0], Some(ToEngine::Shutdown { when_idle: true }));
    assert_eq!(asked[1], Some(ToEngine::Follow { seq: 1 }), "it is asked one time");
}

#[test]
fn the_greeting_leaves_before_the_connection_is_told() {
    let folder = tempfile::tempdir().unwrap();
    let listener = link::listen(folder.path()).unwrap().listener;
    let server = thread::spawn(move || {
        let (mut reader, mut writer) = link::split(listener.accept().unwrap());
        let mut line = Vec::new();
        wire::read::<ToEngine>(&mut reader, &mut line).unwrap();
        wire::write(&mut writer, &FromEngine::Welcome { version: VERSION, engine: link::BUILD.into(), pid: 1 })
            .unwrap();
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
