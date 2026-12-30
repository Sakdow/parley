//! The page of the questions: the user answers the ones that wait, finds an old one and changes its answer.

use crate::{
    common::*,
    engine::{Does, Engine},
};
use demo::Demo;
use protocol::{Answer, Command, DecisionId, wire::ToEngine};
use stage::Stage;
use std::time::Duration;
use ui::prelude::*;
use window::{Page, Shell, screens};

/// Longer than the time to take back a new answer.
const HOLD: Duration = Duration::from_secs(9);

fn page(demo: Demo) -> Stage {
    let mut stage = Stage::new(Look::default()).expect("a stage");
    stage.update(|cx| screens::install(demo, cx));
    stage
        .open(stage::SIZE, |window, cx| Shell::new(None, Some(Page::Questions), window, cx))
        .expect("the window opens");
    stage.wait(ANSWER);
    stage
}

fn id(text: String) -> SharedString {
    text.into()
}

fn row(question: &str) -> SharedString {
    id(format!("question-{question}"))
}

fn choice(question: &str, index: u32) -> SharedString {
    id(format!("choice-{question}-{index}"))
}

fn answer(stage: &mut Stage, question: &str) -> Option<Answer> {
    let question = DecisionId::from(question);
    replica(stage, |replica| replica.decisions.get(&question).and_then(|one| one.shown_answer().cloned()))
}

fn took(picked: &[u32]) -> Option<Answer> {
    Some(Answer::Choose { picked: picked.to_vec(), text: None })
}

#[test]
fn a_question_that_waits_is_open_and_a_click_answers_it() {
    let mut stage = page(Demo::asking());
    stage.click(choice("ask_licence", 1));
    stage.wait(EFFECT);
    assert_eq!(answer(&mut stage, "ask_licence"), took(&[1]));
    assert!(is_there(&mut stage, row("ask_licence")), "it goes to the answered ones");
    assert!(!is_there(&mut stage, choice("ask_licence", 1)), "and it closes");
}

#[test]
fn a_plan_in_the_sidebar_is_not_a_permission() {
    let row = label(&mut open("chat-plan"), "thread-th_plan");
    assert!(row.contains("Plan to approve"), "{row}");
}

#[test]
fn a_question_with_many_choices_waits_for_the_button() {
    let mut stage = page(Demo::asking());
    stage.click(choice("ask_screens", 0));
    stage.click(choice("ask_screens", 2));
    assert_eq!(answer(&mut stage, "ask_screens"), None);
    stage.click(id("send-ask_screens".into()));
    stage.wait(EFFECT);
    assert_eq!(answer(&mut stage, "ask_screens"), took(&[0, 2]));
}

#[test]
fn the_keys_open_an_old_question_and_change_its_answer() {
    let mut stage = page(Demo::new());
    assert!(!is_there(&mut stage, choice("ask_parts", 1)), "an answered question is closed");
    stage.press("down");
    stage.press("enter");
    stage.press("2");
    stage.wait(EFFECT);
    assert_eq!(answer(&mut stage, "ask_parts"), took(&[1]));
    assert!(!is_there(&mut stage, ("told-act", 1usize)), "one way back is enough, and it is on the question");
    stage.click(("told-close", 1usize));
    assert!(!is_there(&mut stage, ("told-close", 1usize)), "the user closes the message");
    stage.click(id("undo-ask_parts".into()));
    stage.wait(EFFECT);
    assert_eq!(answer(&mut stage, "ask_parts"), took(&[0]), "the first answer is back");
}

#[test]
fn a_changed_answer_goes_to_claude_after_the_time_to_take_it_back() {
    let mut stage = page(Demo::new());
    stage.click(row("ask_parts"));
    stage.click(choice("ask_parts", 1));
    stage.wait(HOLD);
    let question = DecisionId::from("ask_parts");
    let (next, before) = replica(&mut stage, |replica| {
        let decision = &replica.decisions[&question];
        (decision.next.clone(), decision.before.len())
    });
    assert_eq!((next, before), (None, 1), "the first answer stays in the history");
}

#[test]
fn a_search_reads_the_answers_and_escape_ends_it() {
    let mut stage = page(Demo::asking());
    stage.press("/");
    stage.write("grey");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, row("ask_offline")));
    assert!(!is_there(&mut stage, row("ask_licence")));
    stage.press("escape");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, row("ask_licence")));
}

/// The user writes an answer to a question that waits.
fn writes(stage: &mut Stage) {
    stage.click(id("answer-ask_licence".into()));
    stage.write("Ask the lawyer first");
    stage.wait(ANSWER);
}

#[test]
fn a_digit_does_nothing_on_a_closed_question() {
    let mut stage = page(Demo::new());
    stage.press("down");
    stage.press("2");
    stage.wait(EFFECT);
    assert_ne!(answer(&mut stage, "ask_parts"), took(&[1]), "the user did not open it");
}

#[test]
fn a_choice_keeps_the_words_that_the_user_wrote() {
    let mut stage = page(Demo::asking());
    writes(&mut stage);
    stage.click(choice("ask_licence", 1));
    stage.wait(EFFECT);
    assert_eq!(answer(&mut stage, "ask_licence"), took(&[1]));
    stage.click(row("ask_licence"));
    stage.wait(ANSWER);
    stage.click(id("send-ask_licence".into()));
    stage.wait(EFFECT);
    let words = Some(Answer::Choose { picked: Vec::new(), text: Some("Ask the lawyer first".into()) });
    assert_eq!(answer(&mut stage, "ask_licence"), words);
}

#[test]
fn a_refused_answer_keeps_its_words() {
    let (engine, mut stage) = Engine::open(Demo::asking(), Page::Questions);
    writes(&mut stage);
    engine.on.set(|frame| match frame {
        ToEngine::Command { command: Command::Decide { .. }, .. } => Does::Refuses,
        _ => Does::Answers,
    });
    stage.click(id("send-ask_licence".into()));
    stage.wait(EFFECT);
    assert_eq!(answer(&mut stage, "ask_licence"), None);

    engine.on.set(|_| Does::Answers);
    stage.click(id("send-ask_licence".into()));
    stage.wait(EFFECT);
    let words = Some(Answer::Choose { picked: Vec::new(), text: Some("Ask the lawyer first".into()) });
    assert_eq!(answer(&mut stage, "ask_licence"), words);
}
