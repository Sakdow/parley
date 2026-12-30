//! The menu of a message: the message changes and leaves again, the conversation goes back to it, or a new thread
//! continues it.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use crate::{common::*, engine::Engine};
use demo::Demo;
use protocol::{Command, Live, Refusal, RefusalCode, ThreadId, Turn};
use window::Page;

/// The thread of the main screen: two messages, and the second one changed three files.
const THREAD: &str = "th_bug";

fn turns(stage: &mut stage::Stage) -> Vec<Turn> {
    replica(stage, |replica| replica.open[&THREAD.into()].turns.values().cloned().collect())
}

/// A click goes to the middle of the message, so the middle must be in the log and not under its header.
fn into_view(stage: &mut stage::Stage, at: usize) {
    for _ in 0..60 {
        let log = stage.find("log").map(|log| log.bounds());
        let found = stage.find(("you", at)).filter(|found| found.visible());
        if found.zip(log).is_some_and(|(found, log)| log.contains(&found.bounds().center())) {
            return;
        }
        stage.scroll("log", -5.);
    }
    panic!("the message {at} never shows");
}

#[test]
fn a_changed_message_leaves_in_place_of_the_old_one_and_of_what_follows() {
    let mut stage = open("thread");
    into_view(&mut stage, 0);
    stage.right_click(("you", 0usize));
    stage.press("e");
    assert!(is_there(&mut stage, ("edit-message", 0usize)), "the text area replaces the message");
    assert!(is_there(&mut stage, "back-files"), "the turn after it changed files");
    let names = label(&mut stage, "back-names");
    assert!(names.contains(".ts") && names.ends_with("Your own changes in them go too."), "{names}");
    stage.write(" Regarde d’abord le déploiement.");
    stage.press("ctrl-enter");
    stage.wait(EFFECT);
    stage.wait(ANSWER);
    let turns = turns(&mut stage);
    assert!(!is_there(&mut stage, ("edit-message", 0usize)));
    assert!(turns.iter().all(|turn| !turn.id.as_str().starts_with("th_bug_t")), "{turns:?}");
    let first = turns.first().unwrap();
    assert!(first.text.ends_with("Regarde d’abord le déploiement."), "{:?}", first.text);
}

#[test]
fn a_changed_message_that_the_engine_refuses_goes_to_the_message_box() {
    let trouble = || {
        let refusal = Refusal::new(RefusalCode::WrongState, "Claude read two messages together here.");
        Live::Trouble { thread: Some(THREAD.into()), refusal }
    };
    let (engine, mut stage) = Engine::open(Demo::new(), Page::Thread(THREAD.into()));
    let edit = |stage: &mut stage::Stage| {
        into_view(stage, 0);
        stage.right_click(("you", 0usize));
        stage.press("e");
        stage.press("ctrl-a");
        stage.write("Read the logs first");
        stage.press("ctrl-enter");
        stage.wait(ANSWER);
    };
    // What leaves from the message box.
    let sent = |engine: &Engine, stage: &mut stage::Stage| {
        stage.press("enter");
        stage.wait(ANSWER);
        let heard = engine.heard.borrow();
        let texts = heard.iter().filter_map(|command| match command {
            Command::Send(message) => Some(message.text.clone()),
            _ => None,
        });
        texts.collect::<Vec<_>>()
    };
    edit(&mut stage);
    assert!(sent(&engine, &mut stage).is_empty());
    engine.live(&mut stage, trouble());
    assert_eq!(sent(&engine, &mut stage), ["Read the logs first"]);
    engine.live(&mut stage, trouble());
    assert_eq!(sent(&engine, &mut stage).len(), 1, "it comes back one time");

    let (engine, mut stage) = Engine::open(Demo::new(), Page::Thread(THREAD.into()));
    edit(&mut stage);
    engine.pass(&mut stage, EFFECT);
    assert!(turns(&mut stage).iter().any(|turn| turn.text == "Read the logs first"));
    engine.live(&mut stage, trouble());
    assert!(sent(&engine, &mut stage).is_empty(), "the message left, so another trouble does not bring it back");
}

#[test]
fn escape_closes_the_text_area_only_while_nothing_changed() {
    let mut stage = open("thread");
    into_view(&mut stage, 0);
    stage.right_click(("you", 0usize));
    stage.press("e");
    stage.write(" Vite.");
    stage.press("escape");
    assert!(is_there(&mut stage, ("edit-message", 0usize)), "a change is never lost");
    stage.click("edit-cancel");
    assert!(!is_there(&mut stage, ("edit-message", 0usize)));
    assert_eq!(turns(&mut stage).len(), 2, "nothing left");
}

#[test]
fn going_back_to_a_message_forgets_the_turns_after_it() {
    let mut stage = open("thread");
    into_view(&mut stage, 0);
    stage.hover(("you", 0usize));
    stage.click(("message-menu", 0usize));
    stage.press("r");
    assert!(is_there(&mut stage, ("resume-card", 0usize)));
    stage.press("enter");
    stage.wait(EFFECT);
    let turns = turns(&mut stage);
    assert_eq!(turns.iter().map(|turn| turn.id.as_str()).collect::<Vec<_>>(), ["th_bug_t0"]);
    assert!(!is_there(&mut stage, ("resume-card", 0usize)));
}

#[test]
fn a_new_thread_from_a_message_opens_and_names_its_origin() {
    let mut stage = open("thread");
    into_view(&mut stage, 0);
    stage.right_click(("you", 0usize));
    stage.press("n");
    stage.wait(EFFECT);
    assert!(is_there(&mut stage, "branched-from"), "the new thread shows where it comes from");
    let threads =
        replica(&mut stage, |replica| replica.threads.values().filter(|thread| thread.branched_from.is_some()).count());
    assert_eq!(threads, 1);
    assert_eq!(turns(&mut stage).len(), 2, "the old thread keeps its turns");
    stage.click("branched-from");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, ("you", 1usize)), "the old thread opens again");
}

#[test]
fn the_menu_waits_while_claude_works() {
    let mut stage = open("chat-live");
    stage.right_click(("you", 0usize));
    assert!(is_there(&mut stage, ("message-actions", 0usize)), "the menu opens");
    stage.press("e");
    assert!(!is_there(&mut stage, ("edit-message", 0usize)), "a change waits for the end of the work");
    let live: ThreadId = "th_live".into();
    let turns = replica(&mut stage, |replica| replica.open[&live].turns.len());
    assert_eq!(turns, 1);
}
