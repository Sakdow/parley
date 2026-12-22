//! The subagents write posts to the swarm. A question to the user waits above the message box, and its reply answers
//! it in the box of the swarm. The box writes to all, or to the member that its button or `@` picks.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use crate::common::*;
use protocol::*;

/// The question of the agent Fix to the user, in the scene of the team.
const QUESTION: &str = "post_th_team_5";

/// The posts of the user that answer nothing.
fn posted(stage: &mut stage::Stage) -> Vec<Post> {
    replica(stage, |replica| {
        let posts = replica.open[&"th_team".into()].posts.values();
        posts.filter(|post| post.from == Member::You && post.answers.is_none()).cloned().collect()
    })
}

/// The swarm in the panel, on its posts.
fn posts_of_the_swarm() -> stage::Stage {
    let mut stage = open("chat-team");
    stage.click(("swarm-view", 2usize));
    stage.wait(EFFECT);
    stage
}

fn answers(stage: &mut stage::Stage) -> Vec<Post> {
    replica(stage, |replica| {
        let posts = replica.open[&"th_team".into()].posts.values();
        posts.filter(|post| post.answers == Some(QUESTION.into())).cloned().collect()
    })
}

#[test]
fn a_question_to_the_user_waits_above_the_message_and_its_reply_answers_the_agent() {
    let mut stage = posts_of_the_swarm();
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
fn a_post_of_the_user_goes_to_the_agent_of_its_first_word_and_shows_first() {
    let screen = window::screens::all().into_iter().find(|screen| screen.name == "chat-team").unwrap();
    let mut stage = screen.open_at(ui::Look::default(), (1440., 600.)).unwrap();
    stage.wait(ANSWER);
    stage.click(("team", 0usize));
    stage.wait(EFFECT);
    stage.click("post-field");
    stage.write("@bench Measure 100k lines too.");
    stage.press("enter");
    stage.wait(ANSWER);

    let post = posted(&mut stage).pop().expect("the post");
    assert_eq!((post.to, post.text.as_str()), (Some(Member::Agent("call_bench".into())), "Measure 100k lines too."));
    stage.wait(ANSWER);
    let page = stage.find("team").unwrap().bounds();
    let row = stage.find(format!("post-{}", post.id)).unwrap().bounds();
    assert!(row.bottom() <= page.bottom(), "the post shows: {row:?} in {page:?}");
}

#[test]
fn the_sign_at_lists_the_members_and_enter_picks_the_first_one() {
    let mut stage = posts_of_the_swarm();
    stage.click("post-field");
    stage.write("@");
    stage.wait(EFFECT);
    assert!(is_there(&mut stage, ("post-to-menu", 0usize)), "the members show above the box");
    stage.write("ben");
    stage.press("enter");
    stage.wait(EFFECT);
    assert!(!is_there(&mut stage, ("post-to-menu", 0usize)));
    assert!(label(&mut stage, "post-to").starts_with("Bench"), "{}", label(&mut stage, "post-to"));
    stage.write("Measure 100k lines too.");
    stage.press("enter");
    stage.wait(ANSWER);
    let post = posted(&mut stage).pop().expect("the post");
    assert_eq!((post.to, post.text.as_str()), (Some(Member::Agent("call_bench".into())), "Measure 100k lines too."));
}

#[test]
fn the_button_of_the_box_picks_claude_and_the_post_goes_to_it() {
    let mut stage = posts_of_the_swarm();
    stage.click("post-to");
    stage.wait(EFFECT);
    assert!(is_there(&mut stage, ("post-to-menu", 0usize)));
    stage.click(("post-to-menu", 1usize));
    stage.wait(EFFECT);
    assert_eq!(label(&mut stage, "post-to"), "Claude");
    stage.click("post-field");
    stage.write("Stop the bench.");
    stage.press("enter");
    stage.wait(ANSWER);
    let post = posted(&mut stage).pop().expect("the post");
    assert_eq!((post.to, post.text.as_str()), (Some(Member::Claude), "Stop the bench."));
    let turn = replica(&mut stage, |replica| {
        let mut turns = replica.open[&"th_team".into()].turns.values();
        turns.find(|turn| turn.origin == Origin::Post { post: post.id.clone() }).map(|turn| turn.text.clone())
    });
    assert_eq!(turn.as_deref(), Some("Stop the bench."), "Claude gets the post as a message");
}

#[test]
fn an_agent_opens_in_place_and_its_button_writes_to_it() {
    let mut stage = open("chat-team");
    stage.click("agent-call_bench");
    stage.wait(EFFECT);
    assert!(is_there(&mut stage, "agent-open-call_bench"));
    stage.click("agent-write-call_bench");
    stage.wait(EFFECT);
    assert!(label(&mut stage, "post-to").starts_with("Bench"), "{}", label(&mut stage, "post-to"));
    stage.write("Measure 100k lines too.");
    stage.press("enter");
    stage.wait(ANSWER);
    let post = posted(&mut stage).pop().expect("the post");
    assert_eq!(post.to, Some(Member::Agent("call_bench".into())));
}

#[test]
fn the_progress_of_an_agent_stays_on_its_row_and_out_of_the_posts() {
    let mut stage = posts_of_the_swarm();
    assert!(is_there(&mut stage, "post-post_th_team_0"), "a fact");
    assert!(!is_there(&mut stage, "post-post_th_team_3"), "the progress of Bench");
}

#[test]
fn the_tasks_show_the_list_of_claude_and_of_each_agent() {
    let mut stage = open("chat-team");
    stage.click(("swarm-view", 1usize));
    stage.wait(EFFECT);
    assert!(is_there(&mut stage, ("tasks", 0usize)), "the tasks of Claude");
    assert!(is_there(&mut stage, ("tasks", 1usize)), "the tasks of an agent");
}

#[test]
fn the_box_of_the_swarm_forgets_the_question_on_cancel() {
    let mut stage = posts_of_the_swarm();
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
