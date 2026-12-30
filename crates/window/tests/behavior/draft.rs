//! A message that the user did not send stays with its thread, and the list of threads shows it.

use crate::{common::*, sidebar::opened};
use demo::Demo;
use protocol::{Attachment, Origin, ThreadId};
use stage::Stage;
use std::time::Duration;
use window::{
    Page,
    go::{Attach, FocusMessage, Go, Target},
};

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
    assert!(text.contains("Merci.") && text.contains("Keep the tone of the rest of the README."), "{text}");
}

#[test]
fn the_list_shows_the_draft_of_a_thread_that_is_not_open() {
    let mut stage = open("chat-draft-waits");
    let row = label(&mut stage, "thread-th_readme");
    assert_eq!(row, "README for the node, Draft: Add a case with a cursor too.");
    let open = label(&mut stage, "thread-th_bug");
    assert!(!open.contains("Draft"), "{open}");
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

/// A file that the user adds to the message.
fn file() -> Attach {
    Attach(Attachment::File { repo: "repo_nodes".into(), path: "search/db.ts".into() })
}

#[test]
fn the_page_of_a_ticket_gives_back_the_message_and_its_files() {
    let ticket = |key: &str| Target::Ticket(format!("ticket_{key}").as_str().into());
    let mut stage = opened(Demo::on_tickets(), Page::Ticket("ticket_STORE-214".into()));
    dispatch(&mut stage, FocusMessage);
    stage.write("Look at this file");
    dispatch(&mut stage, file());
    assert!(is_there(&mut stage, ("chip", 0usize)));
    dispatch(&mut stage, Go(ticket("STORE-221")));
    assert!(!is_there(&mut stage, ("chip", 0usize)), "the file is not for this ticket");
    assert_eq!(draft(&mut stage, "th_work").as_deref(), Some("Look at this file"), "the text needs no pause");

    dispatch(&mut stage, Go(ticket("STORE-214")));
    assert!(is_there(&mut stage, ("chip", 0usize)), "the file is back");
    dispatch(&mut stage, FocusMessage);
    stage.press("enter");
    stage.wait(ANSWER);
    let sent = replica(&mut stage, |replica| {
        let work = replica.work_on(&"ticket_STORE-214".into()).expect("a work");
        let turns = replica.open[&ThreadId::from("th_work")].turns.values().map(|turn| (&turn.text, &turn.attachments));
        let notes = work.steps.iter().flat_map(|step| &step.notes).map(|note| (&note.text, &note.attachments));
        turns.chain(notes).filter(|(text, _)| *text == "Look at this file").map(|(_, files)| files.len()).sum::<usize>()
    });
    assert_eq!(sent, 1, "the message leaves with its file");
}
