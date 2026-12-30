//! The plan that Claude proposes: its buttons are under it, Enter runs it and a text corrects it.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use crate::common::*;
use protocol::{Answer, DecisionId};

fn answer(stage: &mut stage::Stage) -> Option<Answer> {
    replica(stage, |replica| replica.decisions[&DecisionId::from("dec_plan")].answer.clone())
}

#[test]
fn the_plan_runs_from_its_card_and_escape_does_nothing() {
    let mut stage = open("chat-plan");
    assert!(is_there(&mut stage, "plan-run") && is_there(&mut stage, "plan-fix"));
    assert!(!is_there(&mut stage, "deny"), "no banner repeats the plan above the message box");

    stage.press("escape");
    stage.wait(EFFECT);
    assert_eq!(answer(&mut stage), None, "Escape refuses nothing");

    stage.click("plan-run");
    stage.wait(EFFECT);
    assert_eq!(answer(&mut stage), Some(Answer::Allow { always: false }));
    assert!(!is_there(&mut stage, "plan-run"), "the buttons go with the wait");
}

#[test]
fn a_text_in_the_message_box_corrects_the_plan() {
    let mut stage = open("chat-plan");
    stage.click("plan-fix");
    stage.write("Garde la carte d’échec telle quelle.");
    stage.press("enter");
    stage.wait(EFFECT);
    let reason = Some("Garde la carte d’échec telle quelle.".to_string());
    assert_eq!(answer(&mut stage), Some(Answer::Deny { reason }));
    assert_eq!(label(&mut stage, "plan-words"), "You wrote: Garde la carte d’échec telle quelle.");
}
