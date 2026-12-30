//! A permission waits above the message box: Enter allows on an empty box, and words refuse with their reason.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use crate::common::*;
use demo::Demo;
use protocol::{Answer, Change, Decision, DecisionId, DecisionKind, Timestamp, ToolVerb, Turn};
use stage::Stage;
use ui::prelude::*;
use window::{Page, Shell, screens};

/// A turn runs, and Claude waits for the permission to run a command.
fn asked() -> Stage {
    let mut demo = Demo::live();
    demo.put(Change::Decision(Decision {
        id: "dec_run".into(),
        workspace: "ws_support".into(),
        thread: Some("th_live".into()),
        turn: None,
        kind: DecisionKind::Permission {
            call: "call_run".into(),
            tool: "Bash".into(),
            verb: ToolVerb::Run,
            target: "rm -rf build".into(),
            input: serde_json::json!({ "command": "rm -rf build" }),
            rule: None,
        },
        created_at: Timestamp(0),
        answer: None,
        answered_at: None,
        expired: false,
        before: Vec::new(),
        next: None,
    }));
    let mut stage = Stage::new(Look::default()).unwrap();
    stage.update(|cx| screens::install(demo, cx));
    let page = Page::Thread("th_live".into());
    stage.open(stage::SIZE, |window, cx| Shell::new(None, Some(page), window, cx)).unwrap();
    stage.wait(ANSWER);
    stage
}

fn answer(stage: &mut Stage) -> Option<Answer> {
    replica(stage, |replica| replica.decisions.get(&DecisionId::from("dec_run")).and_then(|one| one.answer.clone()))
}

fn turns(stage: &mut Stage) -> Vec<Turn> {
    replica(stage, |replica| replica.open[&"th_live".into()].turns.values().cloned().collect())
}

#[test]
fn enter_allows_only_with_an_empty_box() {
    let mut stage = asked();
    stage.press("enter");
    stage.wait(EFFECT);
    assert_eq!(answer(&mut stage), Some(Answer::Allow { always: false }));
}

#[test]
fn words_refuse_the_permission_and_go_with_the_refusal() {
    let mut stage = asked();
    let before = turns(&mut stage).len();
    stage.write("no wait, not that folder");
    stage.press("enter");
    stage.press("enter");
    stage.wait(EFFECT);
    let reason = Some("no wait, not that folder".to_string());
    assert_eq!(answer(&mut stage), Some(Answer::Deny { reason }));
    assert_eq!(turns(&mut stage).len(), before, "the words are the answer and not a message");
}

#[test]
fn decline_sends_the_words_of_the_box() {
    let mut stage = asked();
    stage.write("use the folder of the tests");
    stage.click("deny");
    stage.wait(EFFECT);
    let reason = Some("use the folder of the tests".to_string());
    assert_eq!(answer(&mut stage), Some(Answer::Deny { reason }));
    stage.write("free");
    stage.press("enter");
    stage.wait(ANSWER);
    assert_eq!(turns(&mut stage).last().unwrap().text, "free", "the box was empty after the refusal");
}

#[test]
fn claude_can_stop_while_its_permission_waits() {
    let mut stage = asked();
    assert!(is_there(&mut stage, "stop"));
    stage.click("stop");
    stage.wait(EFFECT);
    assert!(!is_there(&mut stage, "stop") && !is_there(&mut stage, "deny"));
}

#[test]
fn a_message_for_after_the_turn_answers_nothing() {
    let mut stage = asked();
    stage.write("then run the tests");
    stage.press("alt-enter");
    stage.wait(ANSWER);
    assert_eq!(answer(&mut stage), None);
    assert!(!turns(&mut stage).last().unwrap().sent, "the message waits");
}
