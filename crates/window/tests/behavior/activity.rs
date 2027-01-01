//! The page Activity of the agents: a lane for each one, a minute under the pointer or the arrows, and what ends.

use crate::{common::*, engine::Engine};
use demo::Demo;
use protocol::{Change, Step, StepBody, ToolState};
use stage::Stage;
use std::time::Duration;
use ui::prelude::*;
use window::Page;

const WRITER: &str = "bars-agent-call_export_writer";

fn activity(demo: Demo) -> Stage {
    held(demo).1
}

fn held(demo: Demo) -> (Engine, Stage) {
    let (engine, mut stage) = Engine::open(demo, Page::Agents);
    stage.click(text("tab-activity"));
    stage.wait(EFFECT);
    (engine, stage)
}

/// What the lane of an agent says to a screen reader.
fn lane(stage: &mut Stage, id: &str) -> String {
    label(stage, text(format!("lane-{id}")))
}

#[test]
fn each_agent_that_worked_has_a_lane_and_the_ones_at_work_come_first() {
    let mut stage = activity(Demo::active(0));
    let top = |stage: &mut Stage, id: &str| stage.find(text(format!("lane-{id}"))).expect("a lane").bounds().top();
    let (now, before) = (top(&mut stage, "agent-call_export_writer"), top(&mut stage, "agent-call_links_reader"));
    assert!(now < before, "the thread that is over comes last");
    let said = lane(&mut stage, "agent-call_export_writer");
    assert!(said.contains("minutes"), "{said}");
}

#[test]
fn the_arrows_go_from_a_minute_to_another_one_and_enter_opens_the_agent() {
    let mut stage = activity(Demo::active(0));
    for key in ["down", "down", "left", "left"] {
        stage.press(key);
    }
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, text("tab-activity")), "left moves in the lane and not between the tabs");
    stage.press("escape");
    // The first lane is the one of Claude.
    stage.press("down");
    stage.press("down");
    stage.press("enter");
    stage.wait(EFFECT);
    assert!(is_there(&mut stage, text("agent-task")), "the agent opens in the tab At work");
}

#[test]
fn a_long_page_builds_the_lanes_that_show_and_reaches_the_others() {
    let mut stage = activity(Demo::active(200));
    let (first, last) = (text("lane-agent-call_export_writer"), text("lane-agent-call_links_writer"));
    assert!(is_there(&mut stage, first.clone()) && !is_there(&mut stage, last.clone()));
    stage.reach("activity", text("lane-agent-call_export_100"));
    assert!(!is_there(&mut stage, first) && !is_there(&mut stage, last.clone()));
    stage.press("up");
    stage.wait(ANSWER);
    assert!(stage.find(last).is_some_and(|lane| lane.visible()), "the last lane shows with its minute");
}

#[test]
fn a_click_on_a_lane_opens_its_agent() {
    let mut stage = activity(Demo::active(0));
    stage.hover(text(WRITER));
    stage.wait(ANSWER);
    stage.click(text("lane-agent-call_export_writer"));
    stage.wait(EFFECT);
    assert!(is_there(&mut stage, text("agent-task")));
}

#[test]
fn a_day_without_work_says_it() {
    let mut stage = activity(Demo::empty());
    assert!(!is_there(&mut stage, text(WRITER)));
    assert!(is_there(&mut stage, text("tab-activity")), "the tabs stay");
}

/// The step of an agent at work.
pub fn writer(stage: &mut Stage) -> Step {
    replica(stage, |replica| {
        let open = &replica.open[&"th_export".into()];
        let mut steps = open.turns.values().flat_map(|turn| open.steps_of(&turn.id));
        let is_it = |body: &StepBody| matches!(body, StepBody::Tool(tool) if tool.call == "call_export_writer");
        steps.find(|step| is_it(&step.body)).cloned().expect("the step of the agent")
    })
}

/// The page has its motion while an agent starts.
#[test]
fn an_agent_that_starts_gets_its_lane_and_the_page_goes_on() {
    let (engine, mut stage) = held(Demo::active(0));
    moves(&mut stage);
    frames(&mut stage, Duration::from_millis(700));
    let mut step = writer(&mut stage);
    (step.id, step.index) = ("new".into(), step.index + 1_000);
    if let StepBody::Tool(tool) = &mut step.body {
        (tool.call, tool.target) = ("call_new".into(), "Write the notes".into());
    }
    engine.put(&mut stage, Change::Step(step));
    // The agents tell each other something every seven seconds.
    frames(&mut stage, Duration::from_secs(8));
    assert!(is_there(&mut stage, text("lane-agent-call_new")));
    assert!(is_there(&mut stage, text(WRITER)), "the other lanes stay");
}

/// The page has its motion, and an agent ends while it is on the screen.
#[test]
fn an_agent_that_ends_sends_its_letter_and_the_page_goes_on() {
    let (engine, mut stage) = held(Demo::active(0));
    moves(&mut stage);
    let mut done = writer(&mut stage);
    if let StepBody::Tool(tool) = &mut done.body {
        (tool.state, tool.ended_at) = (ToolState::Done, Some(demo::NOW));
    }
    engine.put(&mut stage, Change::Step(done));
    frames(&mut stage, Duration::from_millis(800));
    assert!(is_there(&mut stage, text(WRITER)), "the lane stays");
}
