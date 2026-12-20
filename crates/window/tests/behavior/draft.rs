//! A message that the user did not send stays with its thread, and the list of threads shows it.

use crate::common::*;
use protocol::{Origin, ThreadId};
use stage::Stage;
use std::time::Duration;

/// The message box gives its text to the engine after a pause of the user.
const PAUSE: Duration = Duration::from_millis(900);

fn draft(stage: &mut Stage, thread: &str) -> Option<String> {
    let thread = ThreadId::from(thread);
    replica(stage, |replica| replica.threads[&thread].draft.as_ref().map(|draft| draft.text.clone()))
}

#[test]
fn the_text_of_the_message_box_goes_to_the_thread_after_a_pause() {
    let mut stage = open("thread");
    stage.write("Corrige aussi la page 2");
    assert_eq!(draft(&mut stage, "th_bug"), None, "the engine waits for a pause");
    stage.wait(PAUSE);
    assert_eq!(draft(&mut stage, "th_bug").as_deref(), Some("Corrige aussi la page 2"));

    stage.press("enter");
    stage.wait(ANSWER);
    assert_eq!(draft(&mut stage, "th_bug"), None, "the message takes its draft");
    stage.wait(PAUSE);
    assert_eq!(draft(&mut stage, "th_bug"), None, "the empty box does not bring it back");
}

#[test]
fn a_thread_gives_back_its_draft() {
    let mut stage = open("chat-draft");
    assert!(is_there(&mut stage, "draft-note"), "the box says where its text comes from");
    stage.write("Merci. ");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "draft-note"), "the note goes once the user changes the text");
    stage.wait(PAUSE);
    let text = draft(&mut stage, "th_readme").unwrap_or_default();
    assert!(text.contains("Merci.") && text.contains("Garde le ton du reste du README."), "{text}");
}

#[test]
fn the_list_shows_the_draft_of_a_thread_that_is_not_open() {
    let mut stage = open("chat-draft-waits");
    let row = label(&mut stage, "thread-th_readme");
    assert_eq!(row, "README du node, Brouillon : Ajoute aussi un cas avec un curseur.");
    let open = label(&mut stage, "thread-th_bug");
    assert!(!open.contains("Brouillon"), "{open}");
}

#[test]
fn the_up_key_in_an_empty_box_takes_the_last_message() {
    let mut stage = open("thread");
    let last = replica(&mut stage, |replica| {
        let turns = replica.open[&ThreadId::from("th_bug")].turns.values();
        turns
            .filter(|turn| matches!(turn.origin, Origin::You))
            .max_by_key(|turn| turn.index)
            .map(|turn| turn.text.clone())
    });
    stage.press("up");
    stage.wait(PAUSE);
    assert_eq!(draft(&mut stage, "th_bug"), last, "the box has the last message of the user");

    stage.press("ctrl-a");
    stage.write("Autre chose");
    stage.press("up");
    stage.wait(PAUSE);
    assert_eq!(draft(&mut stage, "th_bug").as_deref(), Some("Autre chose"), "a text stays");
}
