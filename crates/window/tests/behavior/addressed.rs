//! A message that the user starts on a step of a work is for this step, from every tab.

use crate::{common::*, sidebar::opened};
use demo::{Demo, Moment};
use protocol::{ThreadId, Work, WorkStep};
use stage::Stage;
use ui::prelude::*;
use window::{Page, go::FocusMessage};

/// The tabs of the ticket: its text, the plan, the code.
const PLAN: usize = 1;
const CODE: usize = 2;

fn on_the_code() -> Stage {
    let mut stage = opened(Demo::on_ticket(Moment::Review), Page::Ticket("ticket_STORE-214".into()));
    tab(&mut stage, CODE);
    dispatch(&mut stage, FocusMessage);
    stage.write("Name the query after what it reads.");
    stage
}

fn tab(stage: &mut Stage, index: usize) {
    stage.click(("work-tabs", index));
    stage.wait(ANSWER);
}

fn send(stage: &mut Stage) {
    dispatch(stage, FocusMessage);
    stage.press("enter");
    stage.wait(EFFECT);
}

/// The steps that got the message, as a note or as a turn.
fn got(stage: &mut Stage) -> Vec<String> {
    replica(stage, |replica| {
        let work: &Work = replica.work_on(&"ticket_STORE-214".into()).expect("the ticket has a work");
        let open = &replica.open[&ThreadId::from("th_work")];
        let is_it = |text: &str| text == "Name the query after what it reads.";
        let turn = open.turns.values().find(|turn| is_it(&turn.text)).map(|turn| &turn.id);
        let has = |step: &&WorkStep| {
            step.notes.iter().any(|note| is_it(&note.text)) || turn.is_some_and(|turn| step.turns.contains(turn))
        };
        work.steps.iter().filter(has).map(|step| step.key.clone()).collect()
    })
}

#[test]
fn a_message_goes_to_the_step_where_the_user_began_it() {
    let mut stage = on_the_code();
    assert!(!is_there(&mut stage, "message-for"), "the step on the screen needs no name");
    tab(&mut stage, PLAN);
    assert_eq!(label(&mut stage, "message-for"), "For the step Code");
    send(&mut stage);
    assert_eq!(got(&mut stage), ["code"]);
    assert!(!is_there(&mut stage, "message-for"));
}

#[test]
fn the_user_can_turn_the_message_to_the_step_on_the_screen() {
    let mut stage = on_the_code();
    tab(&mut stage, PLAN);
    stage.click("send-here");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "message-for"));
    send(&mut stage);
    assert_eq!(got(&mut stage), ["plan"]);
}

#[test]
fn the_line_goes_when_the_user_comes_back_to_the_step() {
    let mut stage = on_the_code();
    tab(&mut stage, PLAN);
    tab(&mut stage, CODE);
    assert!(!is_there(&mut stage, "message-for"));
    send(&mut stage);
    assert_eq!(got(&mut stage), ["code"]);
}
