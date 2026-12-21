//! The subagents write posts to the team. A question to the user waits above the message box, and its reply answers
//! it in the box of the team.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use crate::common::*;
use protocol::*;

/// The question of the agent Fix to the user, in the scene of the team.
const QUESTION: &str = "post_th_team_5";

fn answers(stage: &mut stage::Stage) -> Vec<Post> {
    replica(stage, |replica| {
        let posts = replica.open[&"th_team".into()].posts.values();
        posts.filter(|post| post.answers == Some(QUESTION.into())).cloned().collect()
    })
}

#[test]
fn a_question_to_the_user_waits_above_the_message_and_its_reply_answers_the_agent() {
    let mut stage = open("chat-team");
    assert_eq!(label(&mut stage, ("team", 0usize)), "4 agents, 2 working, 1 asks you, 2 done");
    assert!(is_there(&mut stage, format!("answer-{QUESTION}")));

    stage.click("team-reply");
    stage.wait(EFFECT);
    assert!(is_there(&mut stage, "post-cancel"), "the box says which question it answers");
    stage.write("Load it in parts.");
    stage.press("enter");
    stage.wait(ANSWER);

    let answer = answers(&mut stage).pop().expect("the answer");
    assert_eq!((answer.from, answer.kind, answer.text.as_str()), (Member::You, PostKind::Answer, "Load it in parts."));
    assert_eq!(answer.to, Some(Member::Agent("call_fix".into())));
    assert!(!is_there(&mut stage, "team-reply"), "nothing asks the user anymore");
    assert!(!is_there(&mut stage, format!("answer-{QUESTION}")));
    assert!(!is_there(&mut stage, "post-cancel"));
}

#[test]
fn a_post_of_the_user_goes_to_the_agent_of_its_first_word_and_shows_at_the_bottom() {
    let screen = window::screens::all().into_iter().find(|screen| screen.name == "chat-team").unwrap();
    let mut stage = screen.open_at(ui::Look::default(), (1440., 600.)).unwrap();
    stage.wait(ANSWER);
    stage.click(("team", 0usize));
    stage.wait(EFFECT);
    stage.click("post-field");
    stage.write("@bench Measure 100k lines too.");
    stage.press("enter");
    stage.wait(ANSWER);

    let post = replica(&mut stage, |replica| {
        let mut posts = replica.open[&"th_team".into()].posts.values();
        posts.find(|post| post.from == Member::You && post.answers.is_none()).cloned()
    });
    let post = post.expect("the post");
    assert_eq!((post.to, post.text.as_str()), (Some(Member::Agent("call_bench".into())), "Measure 100k lines too."));
    stage.wait(ANSWER);
    let page = stage.find("team").unwrap().bounds();
    let row = stage.find(format!("post-{}", post.id)).unwrap().bounds();
    assert!(row.bottom() <= page.bottom(), "the post shows: {row:?} in {page:?}");
}

#[test]
fn the_box_of_the_team_forgets_the_question_on_cancel() {
    let mut stage = open("chat-team");
    stage.click(format!("answer-{QUESTION}"));
    stage.wait(EFFECT);
    stage.click("post-cancel");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "post-cancel"));
    assert!(answers(&mut stage).is_empty());
}

#[test]
fn stop_all_stops_the_agents_that_work_and_leaves_once_they_stop() {
    let mut stage = open("chat-team");
    stage.click(("team", 0usize));
    stage.wait(EFFECT);
    stage.click("stop-agents");
    stage.wait(ANSWER);
    let working = replica(&mut stage, |replica| {
        let open = &replica.open[&"th_team".into()];
        let agents = open.steps.values().flat_map(|steps| steps.values()).filter_map(|step| match &step.body {
            StepBody::Tool(tool) if tool.verb == ToolVerb::Agent && tool.state == ToolState::Running => Some(tool),
            _ => None,
        });
        agents.map(|tool| tool.stopped).collect::<Vec<_>>()
    });
    assert!(!working.is_empty() && working.iter().all(|stopped| *stopped), "{working:?}");
    assert!(!is_there(&mut stage, "stop-agents"), "no agent works anymore");
}
