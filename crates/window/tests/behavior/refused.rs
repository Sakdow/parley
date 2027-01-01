//! What the user wrote stays when the engine refuses it, and when the next question comes at once.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use crate::{
    common::*,
    engine::{Does, Engine},
    sidebar::opened,
};
use demo::Demo;
use protocol::{wire::ToEngine, *};
use stage::Stage;
use std::time::Duration;
use ui::prelude::*;
use window::{
    Page,
    client::Ask as _,
    go::{FocusMessage, Go, Target},
};

/// The message box gives its text to the engine after a pause of the user.
const KEEPS: Duration = Duration::from_millis(900);

fn asks(id: &str, at: i64, many: bool) -> Change {
    let choice = |label: &&str| Choice { label: (*label).into(), detail: String::new() };
    Change::Decision(Decision {
        id: id.into(),
        workspace: "ws_support".into(),
        thread: Some("th_readme".into()),
        turn: None,
        kind: DecisionKind::Question {
            text: format!("Which part, for {id}?"),
            choices: ["The install", "The options", "The examples"].iter().map(choice).collect(),
            many,
        },
        created_at: Timestamp(at),
        answer: None,
        answered_at: None,
        expired: false,
        before: Vec::new(),
        next: None,
    })
}

fn answer(stage: &mut Stage, id: &str) -> Option<Answer> {
    replica(stage, |replica| replica.decisions.get(&DecisionId::from(id)).and_then(|one| one.answer.clone()))
}

fn readme(decisions: impl IntoIterator<Item = Change>) -> Demo {
    let mut demo = Demo::new();
    decisions.into_iter().for_each(|one| demo.put(one));
    demo
}

fn held(demo: Demo, thread: &str) -> (Engine, Stage) {
    let (engine, mut stage) = Engine::open(demo, Page::Thread(thread.into()));
    dispatch(&mut stage, FocusMessage);
    (engine, stage)
}

fn refuses(frame: &ToEngine) -> Does {
    match frame {
        ToEngine::Command { command: Command::Send(_) | Command::AskStep { .. } | Command::Decide { .. }, .. } => {
            Does::Refuses
        }
        _ => Does::Answers,
    }
}

fn said(engine: &Engine, text: &str) -> Vec<Outgoing> {
    let heard = engine.heard.borrow();
    let messages = heard.iter().filter_map(|one| match one {
        Command::Send(message) | Command::AskStep { message, .. } => Some(message.clone()),
        _ => None,
    });
    messages.filter(|message| message.text == text).collect()
}

#[test]
fn a_refused_message_leaves_the_conversation_and_comes_back_in_the_box_with_its_file() {
    let (engine, mut stage) = held(Demo::new(), "th_bug");
    let turns = |stage: &mut Stage| replica(stage, |replica| replica.open[&"th_bug".into()].turns.len());
    let before = turns(&mut stage);
    engine.on.set(refuses);
    stage.carry([Demo::note()], "message");
    stage.drop_on("message");
    stage.write("Add the licence too.");
    stage.press("enter");
    stage.wait(EFFECT);
    assert_eq!(turns(&mut stage), before, "nothing says that Claude reads it");

    engine.on.set(|_| Does::Answers);
    stage.press("enter");
    stage.wait(EFFECT);
    let sent = said(&engine, "Add the licence too.");
    assert_eq!(sent.len(), 2, "Enter sends the words again");
    assert_eq!(sent[1].attachments.len(), 1, "with their file");
}

#[test]
fn a_refused_message_waits_for_the_user_in_a_thread_that_no_page_shows() {
    let (engine, mut stage) = held(Demo::new(), "th_spec");
    engine.on.set(refuses);
    let text = "Add the licence too.".to_string();
    let (turn, when) = (TurnId::new(), SendWhen::Now);
    stage.update(|cx| {
        cx.command(Command::Send(Outgoing { thread: "th_bug".into(), turn, text, attachments: Vec::new(), when }));
    });
    stage.wait(EFFECT);
    engine.on.set(|_| Does::Answers);

    dispatch(&mut stage, Go(Target::Thread("th_bug".into())));
    stage.wait(EFFECT);
    dispatch(&mut stage, FocusMessage);
    stage.press("enter");
    stage.wait(EFFECT);
    assert_eq!(said(&engine, "Add the licence too.").len(), 2);
}

#[test]
fn a_refused_message_to_a_step_comes_back_in_the_box() {
    let (engine, mut stage) = Engine::open(Demo::on_ticket(demo::Moment::Review), Page::Work);
    let ticket = replica(&mut stage, |replica| replica.works.values().next().unwrap().ticket.clone());
    dispatch(&mut stage, Go(Target::Ticket(ticket)));
    stage.wait(EFFECT);
    stage.click("message");
    stage.write("Use the other table.");
    engine.on.set(refuses);
    stage.press("enter");
    stage.wait(EFFECT);
    stage.press("enter");
    stage.wait(EFFECT);
    assert_eq!(said(&engine, "Use the other table.").len(), 2);
}

#[test]
fn a_refused_answer_keeps_what_the_user_checked() {
    let (engine, mut stage) = held(readme([asks("dec_a", 0, true)]), "th_readme");
    stage.press("1");
    stage.press("3");
    engine.on.set(refuses);
    stage.click("answer");
    stage.wait(EFFECT);
    assert!(is_there(&mut stage, "question"), "the question still waits");
    engine.on.set(|_| Does::Answers);
    stage.click("answer");
    stage.wait(EFFECT);
    let heard = engine.heard.borrow();
    let sent: Vec<&Command> = heard.iter().filter(|one| matches!(one, Command::Decide { .. })).collect();
    let both = Command::Decide { decision: "dec_a".into(), answer: Answer::Choose { picked: vec![0, 2], text: None } };
    assert_eq!(sent, [&both, &both]);
}

#[test]
fn an_answer_in_words_leaves_no_draft() {
    let mut stage = opened(readme([asks("dec_a", 0, false)]), Page::Thread("th_readme".into()));
    dispatch(&mut stage, FocusMessage);
    stage.write("The options, with an example");
    stage.wait(KEEPS);
    stage.press("enter");
    stage.wait(KEEPS);
    assert!(answer(&mut stage, "dec_a").is_some(), "the words are the answer");
    let draft = replica(&mut stage, |replica| replica.threads[&"th_readme".into()].draft.clone());
    assert_eq!(draft, None);
}

#[test]
fn a_second_key_on_a_question_that_goes_away_writes_nothing() {
    let mut stage =
        opened(readme([asks("dec_a", 0, false), asks("dec_b", 1, false)]), Page::Thread("th_readme".into()));
    dispatch(&mut stage, FocusMessage);
    moves(&mut stage);
    stage.press("1");
    frames(&mut stage, Duration::from_millis(100));
    stage.press("2");
    frames(&mut stage, EFFECT);
    assert_eq!(answer(&mut stage, "dec_a"), Some(Answer::Choose { picked: vec![0], text: None }));
    assert_eq!(answer(&mut stage, "dec_b"), None, "the user did not see this question");
    stage.press("3");
    stage.wait(EFFECT);
    assert_eq!(answer(&mut stage, "dec_b"), Some(Answer::Choose { picked: vec![2], text: None }));
}

#[test]
fn the_menu_of_the_phone_closes_when_the_link_is_lost() {
    let (engine, mut stage) = held(Demo::remote(), "th_remote");
    stage.click("remote");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, ("remote-menu", 0usize)));
    let thread = replica(&mut stage, |replica| replica.threads[&"th_remote".into()].clone());
    let lost = Remote::Failed { error: "The phone did not answer".into() };
    engine.put(&mut stage, Change::Thread(Thread { remote: lost, ..thread.clone() }));
    engine.put(&mut stage, Change::Thread(thread));
    assert!(!is_there(&mut stage, ("remote-menu", 0usize)), "nobody opened it again");
}
