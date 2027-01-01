//! Each tool has one line. A click opens it on what Claude gave to the tool and what the tool gave back.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use crate::{common::*, engine::Engine};
use protocol::{Change, Command, Step, Thread, ThreadStatus, Turn, TurnState};
use stage::Stage;

const SEARCH: usize = 1;
const READ: usize = 2;
const EDIT: usize = 5;
const TESTS: usize = 7;
const LINT: usize = 8;

fn parts(stage: &mut Stage, step: usize) -> [bool; 3] {
    ["input", "change", "output"].map(|part| is_there(stage, text(format!("{part}-th_tools_t0_s{step}"))))
}

#[test]
fn a_line_says_what_the_tool_did_and_what_it_gave() {
    let mut stage = open("chat-tools");
    assert_eq!(label(&mut stage, ("step", SEARCH)), "Searched orbit.post, 2 matches");
    assert_eq!(label(&mut stage, ("step", READ)), "Read client.ts, 5 lines");
}

#[test]
fn a_click_opens_the_input_and_the_output_and_a_second_click_folds_them() {
    let mut stage = open("chat-tools");
    assert_eq!(parts(&mut stage, SEARCH), [false; 3]);
    stage.click(("step", SEARCH));
    stage.wait(EFFECT);
    assert_eq!(parts(&mut stage, SEARCH), [true, false, true]);
    stage.click(("step", SEARCH));
    assert_eq!(parts(&mut stage, SEARCH), [false; 3]);
}

#[test]
fn an_edit_opens_on_its_lines() {
    let mut stage = open("chat-tools");
    stage.click(("step", EDIT));
    stage.wait(EFFECT);
    assert_eq!(parts(&mut stage, EDIT), [true, true, false]);
}

#[test]
fn a_command_that_runs_shows_its_input_before_its_output() {
    let mut stage = open("chat-tools");
    stage.click(("step", LINT));
    stage.wait(EFFECT);
    assert_eq!(parts(&mut stage, LINT), [true, false, false]);
}

#[test]
fn two_lines_stay_open_at_the_same_time() {
    let mut stage = open("chat-tools");
    stage.click(("step", SEARCH));
    stage.click(("step", TESTS));
    stage.wait(EFFECT);
    assert!(parts(&mut stage, SEARCH)[0]);
    assert!(parts(&mut stage, TESTS)[0]);
}

#[test]
fn the_setting_folds_the_lines_into_one() {
    let mut stage = open("chat-tools");
    let mut settings = replica(&mut stage, |replica| replica.settings.clone());
    settings.group_tools = true;
    command(&mut stage, Command::UpdateSettings(settings.into()));
    assert!(!is_there(&mut stage, ("step", SEARCH)));
    stage.click(("work", 1usize));
    stage.wait(EFFECT);
    assert!(is_there(&mut stage, ("step", SEARCH)), "the line opens on its tools");
    stage.click(("step", SEARCH));
    stage.wait(EFFECT);
    assert_eq!(parts(&mut stage, SEARCH), [true, false, true]);
}

#[test]
fn the_keyboard_opens_and_folds_a_line() {
    let mut stage = open("chat-tools");
    stage.click(("step", SEARCH));
    stage.press("enter");
    stage.wait(EFFECT);
    assert_eq!(parts(&mut stage, SEARCH), [false; 3]);
    stage.press("enter");
    stage.wait(EFFECT);
    assert_eq!(parts(&mut stage, SEARCH), [true, false, true]);
}

#[test]
fn a_tool_that_gave_nothing_says_so() {
    let (engine, mut stage) = Engine::open(demo::Demo::tools(), window::Page::Thread("th_tools".into()));
    let step = replica(&mut stage, |replica| {
        let open = &replica.open[&"th_tools".into()];
        let steps = open.steps_of(&open.turns.values().last().expect("a turn").id);
        steps.into_iter().nth(SEARCH).cloned().expect("a step")
    });
    let protocol::StepBody::Tool(tool) = step.body.clone() else { panic!("a tool") };
    let body = protocol::StepBody::Tool(protocol::ToolStep { output: None, ..tool });
    engine.put(&mut stage, Change::Step(Step { body, ..step }));
    stage.click(("step", SEARCH));
    stage.wait(EFFECT);
    assert!(is_there(&mut stage, text(format!("no-output-th_tools_t0_s{SEARCH}"))));
}

#[test]
fn a_group_of_many_steps_opens_on_the_last_ones_and_gives_the_older_ones() {
    let (engine, mut stage) = Engine::open(demo::Demo::tools(), window::Page::Thread("th_tools".into()));
    let turn = replica(&mut stage, |replica| {
        let open = &replica.open[&"th_tools".into()];
        open.turns.values().last().cloned().expect("a turn")
    });
    let model = replica(&mut stage, |replica| {
        let steps = replica.open[&"th_tools".into()].steps_of(&turn.id);
        steps.into_iter().nth(SEARCH).cloned().expect("a step")
    });
    let more =
        (9..300u32).map(|index| Change::Step(Step { id: format!("more{index}").into(), index, ..model.clone() }));
    engine.put_all(&mut stage, more.collect());
    let thread = replica(&mut stage, |replica| replica.threads[&"th_tools".into()].clone());
    let ended = Turn { state: TurnState::Done, ended_at: Some(demo::NOW), ..turn };
    engine.put_all(
        &mut stage,
        vec![Change::Turn(ended), Change::Thread(Thread { status: ThreadStatus::Idle, ..thread })],
    );
    stage.click(("work", 1usize));
    stage.wait(EFFECT);
    assert!(!is_there(&mut stage, ("step", SEARCH)));
    stage.scroll("log", -10_000.);
    stage.wait(ANSWER);
    assert_eq!(label(&mut stage, ("older", 1usize)), "100 earlier steps");
    stage.click(("older", 1usize));
    stage.wait(EFFECT);
    assert!(is_there(&mut stage, ("step", SEARCH)) && !is_there(&mut stage, ("older", 1usize)));
}
