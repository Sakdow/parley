//! The agents that Claude starts in a thread. Their list and the conversation of one of them are in the panel. A question
//! to the user waits above the message box, on the page Questions and in the conversation of the agent.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use crate::common::*;
use protocol::{replica::ThreadGroup, *};
use ui::prelude::*;
use window::{
    go::{OpenQuestions, OpenWork},
    screens,
};

/// The question of the agent Fix to the user, in the scene of the team.
const QUESTION: &str = "post_th_team_5";
const TEAM: &str = "th_team";

/// The posts of the user, with the questions that they answer.
fn posted(stage: &mut stage::Stage) -> Vec<Post> {
    replica(stage, |replica| {
        let posts = replica.open[&TEAM.into()].posts.values();
        posts.filter(|post| post.from == Member::You).cloned().collect()
    })
}

fn agent(call: &str) -> Option<Member> {
    Some(Member::Agent(call.into()))
}

/// The panel on the conversation with one agent, and the keyboard in its box.
fn talk_with(call: &'static str) -> stage::Stage {
    let mut stage = open("chat-team");
    stage.click(call);
    stage.wait(EFFECT);
    stage.press("enter");
    stage
}

fn send(stage: &mut stage::Stage, text: &str) {
    stage.write(text);
    stage.press("enter");
    stage.wait(ANSWER);
}

/// Whether the agent of this call is the one on the screen.
fn is_shown(stage: &mut stage::Stage, call: &'static str) -> bool {
    stage.find(call).is_some_and(|line| line.selected() == Some(true))
}

#[test]
fn a_question_to_the_user_waits_above_the_message_and_its_reply_answers_the_agent() {
    let mut stage = open("chat-team");
    assert_eq!(label(&mut stage, ("team", 0usize)), "4 agents, 1 working, 1 asks you, 2 done");
    stage.click("team-reply");
    stage.wait(EFFECT);
    assert!(is_shown(&mut stage, "agent-call_fix"), "the agent that asks is on the screen");
    send(&mut stage, "Load it in parts.");

    let answer = posted(&mut stage).pop().expect("the answer");
    assert_eq!((answer.kind, answer.text.as_str()), (PostKind::Answer, "Load it in parts."));
    assert_eq!((answer.to, answer.answers), (agent("call_fix"), Some(QUESTION.into())));
    assert!(!is_there(&mut stage, "team-reply"), "nothing asks the user any more");
    assert!(is_shown(&mut stage, "agent-call_fix"), "the user stays with the agent");
}

#[test]
fn a_question_of_an_agent_is_with_all_that_waits_for_the_user() {
    let mut stage = open("chat-team");
    let group = |stage: &mut stage::Stage| replica(stage, |replica| replica.group_of(&replica.threads[&TEAM.into()]));
    assert_eq!(group(&mut stage), ThreadGroup::Yours, "Claude works, and the user has an answer to give");
    dispatch(&mut stage, OpenWork);
    let row = SharedString::from(format!("act-{TEAM}"));
    assert_eq!(label(&mut stage, row), "Answer");
    dispatch(&mut stage, OpenQuestions);
    let question = SharedString::from(format!("question-{QUESTION}"));
    assert!(is_there(&mut stage, question.clone()));
    stage.click(SharedString::from(format!("answer-{QUESTION}")));
    send(&mut stage, "Load it in parts.");
    assert!(!is_there(&mut stage, question), "it waits no more");
    assert_eq!(posted(&mut stage).pop().expect("the answer").answers, Some(QUESTION.into()));
    assert_eq!(group(&mut stage), ThreadGroup::Working);
}

#[test]
fn the_box_writes_to_the_agent_on_the_screen() {
    let mut stage = talk_with("agent-call_tests");
    send(&mut stage, "Measure 100k lines too.");
    let post = posted(&mut stage).pop().expect("the post");
    assert_eq!((post.to, post.text.as_str()), (agent("call_tests"), "Measure 100k lines too."));
    assert!(is_there(&mut stage, SharedString::from(format!("yours-{}", post.id))));
}

#[test]
fn a_name_after_the_sign_at_writes_to_another_agent_and_shows_it() {
    let mut stage = talk_with("agent-call_tests");
    send(&mut stage, "@fix Keep the old reader.");
    let post = posted(&mut stage).pop().expect("the post");
    assert_eq!((post.to, post.text.as_str()), (agent("call_fix"), "Keep the old reader."));
    assert_eq!(post.answers, None, "it is a message, and the question still waits");
    assert!(is_shown(&mut stage, "agent-call_fix"));
}

#[test]
fn a_post_can_go_to_claude_or_to_all_of_them() {
    let mut stage = talk_with("agent-call_tests");
    send(&mut stage, "@claude Stop the bench.");
    let post = posted(&mut stage).pop().expect("the post");
    assert_eq!((&post.to, post.text.as_str()), (&Some(Member::Claude), "Stop the bench."));
    let turn = replica(&mut stage, |replica| {
        let mut turns = replica.open[&TEAM.into()].turns.values();
        turns.find(|turn| turn.origin == Origin::Post { post: post.id.clone() }).map(|turn| turn.text.clone())
    });
    assert_eq!(turn.as_deref(), Some("Stop the bench."), "Claude gets the post as a message");
    send(&mut stage, "@all Do not touch the index.");
    let to_all = posted(&mut stage).into_iter().find(|post| post.to.is_none()).expect("the post to all");
    assert_eq!(to_all.text, "Do not touch the index.");
}

#[test]
fn the_conversation_of_an_agent_shows_its_tasks_and_what_it_says_to_the_others() {
    let screen = screens::all().into_iter().find(|screen| screen.name == "chat-team").expect("the screen");
    let mut stage = screen.open_at(Look::default(), (1440., 1800.)).expect("the screen opens");
    stage.wait(ANSWER);
    stage.click("agent-call_fix");
    stage.wait(EFFECT);
    assert!(is_there(&mut stage, "agent-tasks"));
    assert!(is_there(&mut stage, format!("post-{QUESTION}")));
    stage.click("agent-call_bench");
    stage.wait(EFFECT);
    assert!(!is_there(&mut stage, "agent-tasks"), "this one made no list");
    assert!(!is_there(&mut stage, "post-post_th_team_3"), "its progress is on its line");
    assert!(is_there(&mut stage, "agent-end"), "what it gave back to Claude");
}

#[test]
fn stop_all_stops_the_agents_that_work_and_leaves_once_they_stop() {
    let mut stage = open("chat-team");
    stage.click("stop-agents");
    stage.wait(ANSWER);
    let working = replica(&mut stage, |replica| {
        let open = &replica.open[&TEAM.into()];
        let agents = open.steps.values().flat_map(|steps| steps.values()).filter_map(|step| match &step.body {
            StepBody::Tool(tool) if tool.verb == ToolVerb::Agent && tool.state == ToolState::Running => Some(tool),
            _ => None,
        });
        agents.map(|tool| tool.stopped).collect::<Vec<_>>()
    });
    assert!(!working.is_empty() && working.iter().all(|stopped| *stopped), "{working:?}");
    assert!(!is_there(&mut stage, "stop-agents"), "no agent works any more");
}
