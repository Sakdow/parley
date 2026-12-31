//! The agents of a turn share one line in the conversation. A click shows their list in the panel, beside the
//! conversation of one of them: its task, its steps and what it found.

use crate::common::*;
use demo::Demo;
use protocol::fixtures::{thread, turn};
use protocol::*;
use stage::Stage;
use ui::prelude::*;
use window::{Page, Shell, screens};

fn with_an_agent(running: bool) -> Stage {
    let mut demo = Demo::new();
    let thread = Thread {
        workspace: "ws_support".into(),
        subjects: vec![Subject::Repo { repo: "repo_nodes".into() }],
        status: if running { ThreadStatus::Working } else { ThreadStatus::Idle },
        ..thread("th_agent")
    };
    let state = if running { TurnState::Running } else { TurnState::Done };
    let turn = Turn { state, ..turn("tu_agent", &thread, 0) };
    let tool = |call: &str, verb, target: &str, parent: Option<&str>, input| ToolStep {
        call: call.into(),
        name: "Tool".into(),
        verb,
        target: target.into(),
        input,
        output: Some(Blob::inline("Found the key in search.ts")),
        state: if running && parent.is_none() { ToolState::Running } else { ToolState::Done },
        ended_at: None,
        parent: parent.map(String::from),
        cause: None,
        background: false,
        stopped: false,
        resumes: None,
    };
    let prompt =
        (1..=20).map(|n| format!("{n}. Look in the file number {n} for the key.")).collect::<Vec<_>>().join("\n");
    let task = serde_json::json!({ "description": "Find the key", "prompt": prompt, "subagent_type": "Explore" });
    let bodies = [
        StepBody::Say { text: "I ask a subagent.".into(), parent: None },
        StepBody::Tool(tool("call_agent", ToolVerb::Agent, "Find the key", None, task)),
        StepBody::Say { text: "I look in the node.".into(), parent: Some("call_agent".into()) },
        StepBody::Tool(tool("call_read", ToolVerb::Read, "search.ts", Some("call_agent"), serde_json::Value::Null)),
        StepBody::Tool(tool("call_run", ToolVerb::Run, "rg key", Some("call_agent"), serde_json::Value::Null)),
    ];
    demo.put(Change::Thread(thread.clone()));
    demo.put(Change::Turn(turn.clone()));
    for (index, body) in bodies.into_iter().enumerate() {
        let id = format!("st_agent_{index}").into();
        let step =
            Step { id, thread: thread.id.clone(), turn: turn.id.clone(), index: index as u32, at: Timestamp(0), body };
        demo.put(Change::Step(step));
    }
    let mut stage = Stage::new(Look::default()).expect("a stage");
    stage.update(|cx| screens::install(demo, cx));
    let page = Page::Thread("th_agent".into());
    stage.open(stage::SIZE, |window, cx| Shell::new(None, Some(page), window, cx)).expect("the window opens");
    stage.wait(ANSWER);
    stage
}

#[test]
fn the_line_of_the_agents_opens_their_list_and_the_conversation_of_one() {
    let mut stage = with_an_agent(false);
    assert_eq!(label(&mut stage, ("team", 0usize)), "1 agent, Find the key, done");
    assert!(!is_there(&mut stage, "agent-call_agent"));
    stage.click(("team", 0usize));
    stage.wait(EFFECT);
    assert!(label(&mut stage, "agent-call_agent").starts_with("Find the key"));
    assert!(is_there(&mut stage, "agent-task"), "the only agent is on the screen");
    assert!(is_there(&mut stage, "agent-end"), "what it gave back to Claude");
}

#[test]
fn the_tools_of_an_agent_open_and_show_what_they_gave_back() {
    let mut stage = with_an_agent(false);
    stage.click(("team", 0usize));
    stage.wait(EFFECT);
    assert!(!is_there(&mut stage, ("step", 4usize)), "many tools are one line");
    stage.click("tools-st_agent_3");
    stage.wait(EFFECT);
    assert!(!is_there(&mut stage, text("output-st_agent_4")));
    stage.click(("step", 4usize));
    stage.wait(EFFECT);
    assert!(is_there(&mut stage, text("output-st_agent_4")));
    stage.click(("step", 4usize));
    stage.wait(EFFECT);
    assert!(!is_there(&mut stage, text("output-st_agent_4")));
}

#[test]
fn the_cross_of_the_agents_shows_the_next_subject_and_the_line_brings_them_back() {
    let mut stage = with_an_agent(false);
    stage.click(("team", 0usize));
    stage.wait(EFFECT);
    assert_eq!(label(&mut stage, ("subject", 1usize)), "Agents");
    stage.hover(("subject", 1usize));
    stage.click(("close-subject", 1usize));
    stage.wait(EFFECT);
    assert!(!is_there(&mut stage, ("subject", 1usize)));
    assert_eq!(label(&mut stage, "lens-title"), "Code", "the next subject takes the place of the agents");
    stage.click(("team", 0usize));
    stage.wait(EFFECT);
    assert_eq!(label(&mut stage, ("subject", 1usize)), "Agents");
    assert!(is_there(&mut stage, "agent-call_agent"));
}

#[test]
fn a_long_task_folds_and_opens() {
    let mut stage = with_an_agent(false);
    stage.click(("team", 0usize));
    stage.wait(EFFECT);
    assert_eq!(label(&mut stage, "whole-task"), "Show all");
    stage.click("whole-task");
    stage.wait(ANSWER);
    assert_eq!(label(&mut stage, "whole-task"), "Show less");
}

#[test]
fn the_agents_at_work_show_under_the_message() {
    let mut stage = with_an_agent(true);
    assert_eq!(label(&mut stage, "agents"), "1 agent working, show the agents");
    stage.click("agents");
    stage.wait(EFFECT);
    assert!(is_there(&mut stage, "agent-call_agent"));
}

#[test]
fn without_an_agent_at_work_there_is_no_chip() {
    let mut stage = with_an_agent(false);
    assert!(!is_there(&mut stage, "agents"));
}
