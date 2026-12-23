//! The subagents of a turn share one line in the conversation. A click shows the swarm in the panel, a click on an
//! agent opens it in place, and its button shows its task, its steps and what it found.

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
fn the_line_of_the_swarm_opens_the_swarm_then_an_agent_in_place_then_its_page_and_back() {
    let mut stage = with_an_agent(false);
    assert_eq!(label(&mut stage, ("team", 0usize)), "1 agent, Find the key, done");
    assert!(!is_there(&mut stage, "agent-call_agent"));
    stage.click(("team", 0usize));
    stage.wait(EFFECT);
    assert_eq!(label(&mut stage, "agent-call_agent"), "Find the key, Done");
    stage.click("agent-call_agent");
    stage.wait(EFFECT);
    assert!(!is_there(&mut stage, "agent-task-whole"), "the agent opens in place first");
    stage.click("agent-open-call_agent");
    stage.wait(EFFECT);
    assert!(is_there(&mut stage, "agent-task-whole"));
    stage.click("lens-back");
    stage.wait(EFFECT);
    assert!(is_there(&mut stage, "agent-call_agent"));
    assert!(!is_there(&mut stage, "agent-task-whole"));
}

#[test]
fn a_tool_of_an_agent_shows_what_it_gave_back() {
    let mut stage = with_an_agent(false);
    stage.click(("team", 0usize));
    stage.wait(EFFECT);
    for id in ["agent-call_agent", "agent-open-call_agent"] {
        stage.click(id);
        stage.wait(EFFECT);
    }
    assert!(!is_there(&mut stage, text("output-st_agent_4")));
    stage.click(("step", 4usize));
    stage.wait(EFFECT);
    assert!(is_there(&mut stage, text("output-st_agent_4")));
    stage.click(("step", 4usize));
    stage.wait(EFFECT);
    assert!(!is_there(&mut stage, text("output-st_agent_4")));
}

#[test]
fn the_cross_of_the_swarm_shows_the_next_subject_and_the_line_brings_the_swarm_back() {
    let mut stage = with_an_agent(false);
    stage.click(("team", 0usize));
    stage.wait(EFFECT);
    assert_eq!(label(&mut stage, ("subject", 1usize)), "Swarm");
    stage.click(("close-subject", 1usize));
    stage.wait(EFFECT);
    assert!(!is_there(&mut stage, ("subject", 1usize)));
    assert_eq!(label(&mut stage, "lens-title"), "Code", "the next subject takes the place of the swarm");
    stage.click(("team", 0usize));
    stage.wait(EFFECT);
    assert_eq!(label(&mut stage, ("subject", 1usize)), "Swarm");
    assert!(is_there(&mut stage, "agent-call_agent"));
}

#[test]
fn a_long_task_folds_and_opens() {
    let mut stage = with_an_agent(false);
    stage.click(("team", 0usize));
    stage.wait(EFFECT);
    stage.click("agent-call_agent");
    stage.wait(EFFECT);
    stage.click("agent-open-call_agent");
    stage.wait(EFFECT);
    assert_eq!(label(&mut stage, "agent-task-whole"), "Full task");
    stage.click("agent-task-whole");
    stage.wait(ANSWER);
    assert_eq!(label(&mut stage, "agent-task-whole"), "Collapse");
}

#[test]
fn the_subagents_at_work_show_under_the_message() {
    let mut stage = with_an_agent(true);
    assert_eq!(label(&mut stage, "agents"), "1 subagent working, show the swarm");
    stage.click("agents");
    stage.wait(EFFECT);
    assert_eq!(label(&mut stage, "agent-call_agent"), "Find the key, Working");
}

#[test]
fn without_a_subagent_at_work_there_is_no_chip() {
    let mut stage = with_an_agent(false);
    assert!(!is_there(&mut stage, "agents"));
}
