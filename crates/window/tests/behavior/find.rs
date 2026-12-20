//! Ctrl F in a thread finds the words of the messages of the user and of the texts of Claude.

use crate::common::*;
use protocol::ThreadId;
use stage::Stage;
use std::time::Duration;

/// The message box gives its text to the engine after a pause of the user.
const PAUSE: Duration = Duration::from_millis(900);

fn find(stage: &mut Stage, words: &str) -> String {
    stage.press("ctrl-f");
    stage.write(words);
    stage.wait(ANSWER);
    label(stage, "find-count")
}

/// The rank of the hit that the log shows, and the number of hits.
fn place(count: &str) -> (usize, usize) {
    let (here, total) = count.split_once(" sur ").unwrap_or_default();
    (here.parse().unwrap_or_default(), total.parse().unwrap_or_default())
}

#[test]
fn the_bar_counts_the_words_in_the_messages_and_in_the_texts() {
    let mut stage = open("thread");
    let (here, total) = place(&find(&mut stage, "page"));
    assert_eq!(total, 3, "one message of the user and two words in a text of Claude");
    stage.press("enter");
    stage.wait(ANSWER);
    assert_eq!(place(&label(&mut stage, "find-count")), (here % 3 + 1, 3), "enter goes to the next hit");
    stage.press("shift-enter");
    stage.wait(ANSWER);
    assert_eq!(place(&label(&mut stage, "find-count")), (here, 3), "shift enter goes back");
    stage.click("find-next");
    stage.wait(ANSWER);
    assert_eq!(place(&label(&mut stage, "find-count")).0, here % 3 + 1, "the button does the same");
}

#[test]
fn the_bar_says_when_nothing_is_found() {
    let mut stage = open("thread");
    assert_eq!(find(&mut stage, "kubernetes"), "Aucun résultat");
}

#[test]
fn ctrl_f_again_selects_the_text_of_the_bar() {
    let mut stage = open("thread");
    find(&mut stage, "page");
    assert_eq!(place(&find(&mut stage, "node")).1, 2, "the new words take the place of the old ones");
}

#[test]
fn escape_closes_the_bar_and_gives_the_focus_back_to_the_message_box() {
    let mut stage = open("thread");
    find(&mut stage, "page");
    stage.press("escape");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "find-bar"));
    stage.write("Merci");
    stage.wait(PAUSE);
    let draft = replica(&mut stage, |replica| {
        replica.threads[&ThreadId::from("th_bug")].draft.as_ref().map(|draft| draft.text.clone())
    });
    assert_eq!(draft.as_deref(), Some("Merci"));
}
