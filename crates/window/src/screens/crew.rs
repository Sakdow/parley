//! The questions of Claude, and the agents that work.

use super::{Page, Screen};
use demo::Demo;
use stage::Stage;
use std::time::Duration;
use ui::prelude::SharedString;

const PAUSE: Duration = Duration::from_millis(60);
const LOAD: Duration = Duration::from_millis(400);

pub fn all() -> Vec<Screen> {
    let questions = |name, scene: fn() -> Demo, steps: fn(&mut Stage)| Screen {
        scene,
        steps,
        ..Screen::new(name, || Page::Questions, Vec::new())
    };
    vec![
        questions("questions", Demo::asking, |stage| stage.wait(LOAD)),
        questions("questions-open", Demo::new, |stage| {
            stage.wait(LOAD);
            turn(stage, "ask_parts");
        }),
        questions("questions-changed", Demo::new, |stage| {
            stage.wait(LOAD);
            turn(stage, "ask_parts");
            stage.click(SharedString::from("choice-ask_parts-1"));
            stage.wait(PAUSE);
        }),
        questions("questions-find", Demo::asking, |stage| {
            stage.wait(LOAD);
            stage.press("/");
            stage.write("stack");
            stage.wait(LOAD);
        }),
        questions("questions-nothing", Demo::asking, |stage| {
            stage.wait(LOAD);
            stage.press("/");
            stage.write("invoice");
            stage.wait(LOAD);
        }),
        questions("questions-empty", Demo::empty, |stage| stage.wait(LOAD)),
        agents("agents", |stage| stage.wait(LOAD)),
        agents("agents-asks", |stage| pick(stage, None, "agent-call_qa")),
        agents("agents-lead", |stage| pick(stage, None, "lead-th_offline")),
        Screen { scene: Demo::on_tickets, ..agents("agents-paused", |stage| pick(stage, None, "pause-all")) },
        activity("agents-activity", || Demo::active(0), |stage| pick(stage, None, "tab-activity")),
        activity(
            "agents-activity-look",
            || Demo::active(0),
            |stage| {
                pick(stage, None, "tab-activity");
                stage.press("down");
                stage.press("down");
                for _ in 0..12 {
                    stage.press("left");
                }
                stage.wait(PAUSE);
            },
        ),
        activity("agents-activity-many", || Demo::active(200), |stage| pick(stage, None, "tab-activity")),
        activity("agents-activity-empty", Demo::empty, |stage| pick(stage, None, "tab-activity")),
        agents("agents-ended", |stage| pick(stage, None, "agent-call_measure")),
        agents("agents-profiles", |stage| pick(stage, None, "tab-profiles")),
        agents("agents-profile-app", |stage| pick(stage, Some("tab-profiles"), "profile-writer")),
        agents("agents-profile-new", |stage| pick(stage, Some("tab-profiles"), "new-profile")),
        agents("agents-steps", |stage| pick(stage, None, "tab-steps")),
        agents("agents-list", |stage| pick(stage, Some("tab-steps"), "list-with-a-guide")),
        agents("agents-step", |stage| pick(stage, Some("tab-steps"), "step-qa-guide")),
        agents("agents-step-app", |stage| pick(stage, Some("tab-steps"), "step-review")),
        agents("agents-step-new", |stage| pick(stage, Some("tab-steps"), "new-step")),
        Screen {
            steps: |stage| stage.wait(LOAD),
            scene: Demo::empty,
            ..Screen::new("agents-empty", || Page::Agents, Vec::new())
        },
    ]
}

fn agents(name: &'static str, steps: fn(&mut Stage)) -> Screen {
    Screen { scene: Demo::at_work, steps, ..Screen::new(name, || Page::Agents, Vec::new()) }
}

fn activity(name: &'static str, scene: fn() -> Demo, steps: fn(&mut Stage)) -> Screen {
    Screen { scene, ..agents(name, steps) }
}

/// Goes to a tab, then clicks a line of its list.
fn pick(stage: &mut Stage, tab: Option<&'static str>, line: &'static str) {
    stage.wait(LOAD);
    if let Some(tab) = tab {
        stage.click(SharedString::from(tab));
        stage.wait(PAUSE);
    }
    stage.click(SharedString::from(line));
    stage.wait(LOAD);
}

/// Opens a question or closes it.
fn turn(stage: &mut Stage, id: &str) {
    stage.click(SharedString::from(format!("question-{id}")));
    stage.wait(PAUSE);
}
