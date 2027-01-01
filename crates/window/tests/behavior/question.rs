//! A question of Claude above the message box: a number key picks a choice, a text answers in words.

use crate::{common::*, engine::Engine, sidebar::opened};
use demo::Demo;
use protocol::{
    Answer, Attachment, Change, Choice, Decision, DecisionId, DecisionKind, Thread, ThreadStatus, Timestamp,
};
use stage::Stage;
use ui::prelude::*;
use window::{
    Page, Shell,
    go::{Attach, FocusMessage, NextDecision},
    screens,
};

fn question(thread: &str, many: bool) -> Change {
    asks(thread, &["The install", "The options", "The examples"], many)
}

fn asks(thread: &str, choices: &[&str], many: bool) -> Change {
    let choice = |label: &&str| Choice { label: (*label).into(), detail: String::new() };
    Change::Decision(Decision {
        id: "dec_ask".into(),
        workspace: "ws_support".into(),
        thread: Some(thread.into()),
        turn: None,
        kind: DecisionKind::Question {
            text: "Which part of the README?".into(),
            choices: choices.iter().map(choice).collect(),
            many,
        },
        created_at: Timestamp(0),
        answer: None,
        answered_at: None,
        expired: false,
        before: Vec::new(),
        next: None,
    })
}

fn asked(many: bool) -> Stage {
    on_thread(question("th_readme", many))
}

fn on_thread(question: Change) -> Stage {
    let mut demo = Demo::new();
    demo.put(question);
    let mut stage = Stage::new(Look::default()).expect("a stage");
    stage.update(|cx| screens::install(demo, cx));
    let page = Page::Thread("th_readme".into());
    stage.open(stage::SIZE, |window, cx| Shell::new(None, Some(page), window, cx)).expect("the window opens");
    stage.wait(ANSWER);
    dispatch(&mut stage, FocusMessage);
    stage
}

fn answer(stage: &mut Stage) -> Option<Answer> {
    replica(stage, |replica| replica.decisions.get(&DecisionId::from("dec_ask")).and_then(|one| one.answer.clone()))
}

#[test]
fn a_number_key_picks_the_choice() {
    let mut stage = asked(false);
    assert!(is_there(&mut stage, "question"));
    stage.press("2");
    stage.wait(EFFECT);
    assert_eq!(answer(&mut stage), Some(Answer::Choose { picked: vec![1], text: None }));
}

#[test]
fn with_many_choices_the_keys_check_and_the_button_answers() {
    let mut stage = asked(true);
    stage.press("1");
    stage.press("3");
    stage.click("answer");
    stage.wait(EFFECT);
    assert_eq!(answer(&mut stage), Some(Answer::Choose { picked: vec![0, 2], text: None }));
}

#[test]
fn a_written_answer_goes_as_text() {
    let mut stage = asked(false);
    stage.write("The options, with an example");
    stage.press("enter");
    stage.wait(EFFECT);
    let text = Some("The options, with an example".to_string());
    assert_eq!(answer(&mut stage), Some(Answer::Choose { picked: Vec::new(), text }));
}

#[test]
fn a_click_in_the_message_lets_a_number_start_the_answer() {
    let mut stage = asked(false);
    stage.click("message");
    stage.wait(EFFECT);
    stage.press("2");
    stage.write(" of the examples");
    stage.press("enter");
    stage.wait(EFFECT);
    let text = Some("2 of the examples".to_string());
    assert_eq!(answer(&mut stage), Some(Answer::Choose { picked: Vec::new(), text }));
}

#[test]
fn escape_gives_the_keys_back_to_the_choices() {
    let mut stage = asked(false);
    stage.click("message");
    stage.press("escape");
    stage.press("1");
    stage.wait(EFFECT);
    assert_eq!(answer(&mut stage), Some(Answer::Choose { picked: vec![0], text: None }));
}

#[test]
fn with_many_choices_the_button_sends_the_checks_and_the_text() {
    let mut stage = asked(true);
    stage.press("1");
    stage.click("message");
    stage.write("2 more: the licence");
    stage.click("answer");
    stage.wait(EFFECT);
    let text = Some("2 more: the licence".to_string());
    assert_eq!(answer(&mut stage), Some(Answer::Choose { picked: vec![0], text }));
}

#[test]
fn a_number_starts_the_answer_of_a_question_without_choices() {
    let mut stage = on_thread(asks("th_readme", &[], false));
    stage.press("4");
    stage.write(" lines at most");
    stage.press("enter");
    stage.wait(EFFECT);
    let text = Some("4 lines at most".to_string());
    assert_eq!(answer(&mut stage), Some(Answer::Choose { picked: Vec::new(), text }));
}

#[test]
fn nothing_says_that_claude_works_while_its_question_waits() {
    let mut stage = open("chat-question");
    assert_eq!(label(&mut stage, ("choice", 0usize)), "Near the lake", "the mark of Claude is not in the words");
    assert!((0..6_usize).all(|index| !is_there(&mut stage, ("work", index))));
}

#[test]
fn a_file_stays_in_the_box_when_an_answer_cannot_take_it() {
    let mut stage = asked(false);
    let file = Attachment::File { repo: "repo_nodes".into(), path: "search/db.ts".into() };
    dispatch(&mut stage, Attach(file));
    dispatch(&mut stage, FocusMessage);
    stage.press("enter");
    stage.wait(EFFECT);
    assert_eq!(answer(&mut stage), None, "a file alone is no answer");
    assert!(is_there(&mut stage, ("chip", 0usize)));

    stage.write("The options");
    stage.press("enter");
    stage.wait(EFFECT);
    let text = Some("The options".to_string());
    assert_eq!(answer(&mut stage), Some(Answer::Choose { picked: Vec::new(), text }));
    assert!(is_there(&mut stage, ("chip", 0usize)), "the file waits for the next message");
}

/// The page Work, with one question in this thread and none older.
fn waits_in(thread: &str) -> Stage {
    let mut demo = Demo::on_tickets();
    demo.put(question(thread, false));
    let mut stage = opened(demo, Page::Work);
    dispatch(&mut stage, NextDecision);
    stage.wait(EFFECT);
    stage
}

#[test]
fn the_next_question_stays_in_the_workspace_of_the_window() {
    let mut demo = Demo::on_tickets();
    let Change::Decision(asked) = question("th_notes", false) else { unreachable!() };
    demo.put(Change::Decision(Decision { workspace: "ws_perso".into(), created_at: Timestamp(0), ..asked }));
    let mut stage = opened(demo, Page::Work);
    dispatch(&mut stage, NextDecision);
    stage.wait(EFFECT);
    assert_eq!(label(&mut stage, "workspace"), "Workspace Support, switch");
}

#[test]
fn the_next_question_opens_the_page_of_its_ticket() {
    let mut stage = waits_in("th_STORE-201");
    assert!(is_there(&mut stage, ("work-tabs", 0usize)), "the steps are on the page");
    assert!(is_there(&mut stage, "question"));
}

#[test]
fn the_next_question_opens_the_page_of_its_review() {
    let mut stage = waits_in("th_review");
    assert!(is_there(&mut stage, ("pull-tabs", 0usize)), "the pull request is on the page");
    assert!(is_there(&mut stage, "question"), "its conversation is open");
}

#[test]
fn claude_stops_while_its_question_waits_and_the_user_writes() {
    let mut demo = Demo::live();
    demo.put(question("th_live", false));
    let (engine, mut stage) = Engine::open(demo, Page::Thread("th_live".into()));
    let thread = replica(&mut stage, |replica| replica.threads[&"th_live".into()].clone());
    engine.put(&mut stage, Change::Thread(Thread { status: ThreadStatus::Waiting, ..thread }));
    dispatch(&mut stage, FocusMessage);
    assert!(is_there(&mut stage, "stop"));
    stage.write("The options, with");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "stop") && is_there(&mut stage, "send"));
}
