//! A question of Claude above the message box: a number key picks a choice, a text answers in words. Once answered,
//! the question stays in the conversation with the answer.

use crate::common::*;
use demo::Demo;
use protocol::{Answer, Change, Choice, Decision, DecisionId, DecisionKind, Timestamp};
use stage::Stage;
use ui::prelude::*;
use window::{Page, Shell, go::FocusMessage, screens};

fn asked(many: bool) -> Stage {
    let mut demo = Demo::new();
    let choice = |label: &str| Choice { label: label.into(), detail: String::new() };
    demo.put(Change::Decision(Decision {
        id: "dec_ask".into(),
        workspace: "ws_support".into(),
        thread: Some("th_readme".into()),
        turn: None,
        kind: DecisionKind::Question {
            text: "Which part of the README?".into(),
            choices: vec![choice("The install"), choice("The options"), choice("The examples")],
            many,
        },
        created_at: Timestamp(0),
        answer: None,
        answered_at: None,
        expired: false,
    }));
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
fn other_puts_the_cursor_in_the_message_and_lets_a_number_start_the_answer() {
    let mut stage = asked(false);
    stage.click(("choice", 3usize));
    stage.wait(EFFECT);
    assert_eq!(answer(&mut stage), None, "the user did not write yet");
    stage.press("2");
    stage.write(" of the examples");
    stage.press("enter");
    stage.wait(EFFECT);
    let text = Some("2 of the examples".to_string());
    assert_eq!(answer(&mut stage), Some(Answer::Choose { picked: Vec::new(), text }));
}

#[test]
fn escape_leaves_other_for_the_choices() {
    let mut stage = asked(false);
    stage.press("4");
    stage.press("escape");
    stage.press("1");
    stage.wait(EFFECT);
    assert_eq!(answer(&mut stage), Some(Answer::Choose { picked: vec![0], text: None }));
}

#[test]
fn with_many_choices_the_button_sends_the_checks_and_the_text() {
    let mut stage = asked(true);
    stage.press("1");
    stage.press("4");
    stage.write("The licence");
    stage.click("answer");
    stage.wait(EFFECT);
    let text = Some("The licence".to_string());
    assert_eq!(answer(&mut stage), Some(Answer::Choose { picked: vec![0], text }));
}

#[test]
fn an_answered_question_stays_in_the_conversation_with_the_answer() {
    let mut stage = open("working");
    let said = label(&mut stage, ("asked", 0usize));
    assert_eq!(
        said,
        "Which examples go in the README? Answer: A search by title, A search with filters, and one with a limit"
    );
}
