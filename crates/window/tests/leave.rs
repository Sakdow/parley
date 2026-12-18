//! The end of a window and of the app, and two windows on two workspaces.

mod common;

use common::*;
use protocol::{Command, Query, Reply, WorkspaceId};
use stage::Stage;
use std::{cell::RefCell, rc::Rc, time::Duration};
use ui::prelude::*;
use window::{
    client::Ask as _,
    go::{CloseWindow, Go, OpenWorkspace, Quit, Target},
};

const REPO: &str = "repo_nodes";
const LOAD: Duration = Duration::from_millis(400);

fn file(stage: &mut Stage, path: &str) {
    dispatch(stage, Go(Target::File { repo: REPO.into(), path: path.into(), line: None }));
    stage.wait(LOAD);
}

fn disk(stage: &mut Stage, path: &str) -> String {
    let found = Rc::new(RefCell::new(None));
    let (slot, path) = (found.clone(), path.to_string());
    stage.update(|cx| {
        let answer = cx.ask(Query::File { repo: REPO.into(), path, rev: None });
        cx.spawn(async move |_| *slot.borrow_mut() = Some(answer.await)).detach();
    });
    stage.wait(ANSWER);
    match found.take() {
        Some(Ok(Reply::File(file))) => file.text,
        other => panic!("the file does not open: {other:?}"),
    }
}

/// A thread with two texts that are not on the disk.
fn written() -> Stage {
    let mut stage = open("code");
    for path in ["search/db.ts", "search/ingest.ts"] {
        file(&mut stage, path);
        stage.write("// mine ");
    }
    stage
}

fn second(stage: &mut Stage, workspace: &str) -> (AnyWindowHandle, AnyWindowHandle) {
    let first = stage.windows()[0];
    dispatch(stage, OpenWorkspace(WorkspaceId::from(workspace)));
    stage.wait(LOAD);
    let windows = stage.windows();
    assert_eq!(windows.len(), 2);
    (first, windows[1])
}

#[test]
fn the_last_window_closes_at_once_when_all_is_saved() {
    let mut stage = open("code");
    dispatch(&mut stage, Quit);
    assert!(stage.windows().is_empty());
}

#[test]
fn the_app_asks_before_it_loses_a_text() {
    let mut stage = written();
    dispatch(&mut stage, Quit);
    assert_eq!(stage.windows().len(), 1);
    assert_eq!(label(&mut stage, "unsaved-view"), "2 fichiers ne sont pas enregistrés");
    assert!(label(&mut stage, ("unsaved", 0usize)).starts_with("db.ts"));

    stage.click("stay");
    assert!(!is_there(&mut stage, "unsaved-view"));
    dispatch(&mut stage, CloseWindow);
    assert!(is_there(&mut stage, "unsaved-view"), "the last window is the end of the app");
    stage.press("escape");
    assert!(!is_there(&mut stage, "unsaved-view"));
}

#[test]
fn the_user_leaves_without_his_texts() {
    let mut stage = written();
    dispatch(&mut stage, Quit);
    stage.click("leave");
    assert!(stage.windows().is_empty());
    assert!(!disk(&mut stage, "search/db.ts").contains("// mine"));
}

#[test]
fn enter_saves_all_the_texts_then_quits() {
    let mut stage = written();
    dispatch(&mut stage, Quit);
    stage.press("enter");
    stage.wait(LOAD);
    stage.wait(LOAD);
    assert!(stage.windows().is_empty());
    for path in ["search/db.ts", "search/ingest.ts"] {
        assert!(disk(&mut stage, path).starts_with("// mine "), "{path}");
    }
}

#[test]
fn a_text_that_does_not_save_keeps_the_app() {
    let mut stage = open("unsaved-refused");
    assert_eq!(stage.windows().len(), 1);
    assert_eq!(label(&mut stage, "unsaved-view"), "ingest.ts n’est pas enregistré", "the other file is saved");
    assert!(label(&mut stage, ("unsaved", 0usize)).contains("A changé sur le disque"));
    stage.click(("unsaved", 0usize));
    stage.wait(LOAD);
    assert!(label(&mut stage, "path").starts_with("search/ingest.ts"));
    assert!(is_there(&mut stage, "conflict"), "the file shows the two texts");
}

#[test]
fn a_window_of_many_closes_and_its_texts_wait_for_the_end() {
    let mut stage = written();
    let (first, other) = second(&mut stage, "ws_support");
    stage.turn_to(first);
    stage.in_window(|window, cx| window.dispatch_action(Box::new(CloseWindow), cx));
    assert_eq!(stage.windows(), [other]);

    stage.turn_to(other);
    dispatch(&mut stage, Quit);
    assert_eq!(label(&mut stage, "unsaved-view"), "2 fichiers ne sont pas enregistrés");
    stage.click("save-all");
    stage.wait(LOAD);
    stage.wait(LOAD);
    assert!(stage.windows().is_empty());
    assert!(disk(&mut stage, "search/ingest.ts").starts_with("// mine "));
}

#[test]
fn two_windows_keep_their_place_and_share_the_changes() {
    let mut stage = open("code");
    let (first, other) = second(&mut stage, "ws_perso");
    stage.turn_to(other);
    let there = label(&mut stage, "title");
    stage.turn_to(first);
    let here = label(&mut stage, "title");
    assert_ne!(here, there, "each window shows a thread of its workspace");

    dispatch(&mut stage, Go(Target::Reviews));
    stage.turn_to(other);
    assert_eq!(label(&mut stage, "title"), there, "the other window does not move");

    command(&mut stage, Command::Rename { thread: "th_bug".into(), title: "Un autre titre".into() });
    dispatch(&mut stage, Go(Target::Workspace(Some("ws_support".into()))));
    stage.wait(LOAD);
    stage.turn_to(first);
    dispatch(&mut stage, Go(Target::Thread("th_bug".into())));
    assert_eq!(label(&mut stage, "title"), "Un autre titre");
    stage.turn_to(other);
    dispatch(&mut stage, Go(Target::Thread("th_bug".into())));
    assert_eq!(label(&mut stage, "title"), "Un autre titre");

    dispatch(&mut stage, CloseWindow);
    assert_eq!(stage.windows(), [first]);
    stage.turn_to(first);
    file(&mut stage, "search/page.ts");
    assert!(label(&mut stage, "path").starts_with("search/page.ts"), "the first window still works");
}
