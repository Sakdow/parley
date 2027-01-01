//! The page of the agents: the user reads one, writes to it and stops it, then makes a profile, a step and a list.

use crate::common::*;
use demo::Demo;
use protocol::{Command, CrewSettings, Detail, Member, StepBody};
use stage::Stage;
use std::time::Duration;
use ui::prelude::*;
use window::{Page, Shell, go::NextDetail, screens};

/// Longer than the time that a text takes to leave.
const TYPED: Duration = Duration::from_millis(600);

fn page(tab: &'static str) -> Stage {
    let mut stage = Stage::new(Look::default()).expect("a stage");
    stage.update(|cx| screens::install(Demo::at_work(), cx));
    stage.open(stage::SIZE, |window, cx| Shell::new(None, Some(Page::Agents), window, cx)).expect("the window opens");
    stage.wait(ANSWER);
    click(&mut stage, tab);
    stage
}

fn click(stage: &mut Stage, id: &str) {
    stage.click(SharedString::from(id.to_string()));
    stage.wait(EFFECT);
}

fn has(stage: &mut Stage, id: &str) -> bool {
    is_there(stage, SharedString::from(id.to_string()))
}

fn crew(stage: &mut Stage) -> CrewSettings {
    replica(stage, |replica| replica.settings.crew.clone())
}

#[test]
fn a_message_goes_to_the_agent_that_the_user_reads_and_answers_its_question() {
    let mut stage = page("tab-work");
    click(&mut stage, "agent-call_qa");
    stage.press("enter");
    stage.write("The two phones of the team.");
    stage.press("enter");
    stage.wait(EFFECT);
    let sent = replica(&mut stage, |replica| {
        let open = &replica.open[&"th_offline".into()];
        open.posts.values().find(|post| post.from == Member::You).cloned()
    });
    let sent = sent.expect("the message is with the team");
    assert_eq!(sent.to, Some(Member::Agent("call_qa".into())));
    assert!(sent.answers.is_some(), "the agent waited for this answer");
}

#[test]
fn one_agent_stops_and_the_others_go_on() {
    let mut stage = page("tab-work");
    click(&mut stage, "agent-call_tester");
    click(&mut stage, "agent-act");
    let stopped = replica(&mut stage, |replica| {
        let steps = replica.open[&"th_offline".into()].steps.values().flat_map(|steps| steps.values());
        let tools = steps.filter_map(|step| match &step.body {
            StepBody::Tool(tool) if tool.stopped => Some(tool.call.clone()),
            _ => None,
        });
        tools.collect::<Vec<_>>()
    });
    assert_eq!(stopped, ["call_tester"]);
}

#[test]
fn a_new_profile_takes_its_id_from_its_name_and_a_deletion_can_come_back() {
    let mut stage = page("tab-profiles");
    click(&mut stage, "new-profile");
    stage.write("Release notes");
    stage.wait(TYPED);
    assert!(crew(&mut stage).profile("release-notes").is_some());
    assert!(has(&mut stage, "profile-release-notes"), "the list shows it");
    click(&mut stage, "can-web");
    assert!(crew(&mut stage).profile("release-notes").is_some_and(|profile| profile.rights.web));
    click(&mut stage, "delete-profile");
    assert!(crew(&mut stage).profile("release-notes").is_none());
    stage.click(("told-act", 1usize));
    stage.wait(EFFECT);
    assert!(crew(&mut stage).profile("release-notes").is_some(), "Undo puts it back");
}

#[test]
fn a_new_profile_without_a_text_leaves_no_trace() {
    let mut stage = page("tab-profiles");
    let before = crew(&mut stage);
    click(&mut stage, "new-profile");
    assert_ne!(crew(&mut stage), before);
    click(&mut stage, "profile-writer");
    assert_eq!(crew(&mut stage), before);
}

#[test]
fn a_profile_of_the_app_goes_back_to_the_original() {
    let mut stage = page("tab-profiles");
    click(&mut stage, "profile-writer");
    assert!(!has(&mut stage, "reset-profile") && !has(&mut stage, "delete-profile"));
    click(&mut stage, "can-run");
    assert!(crew(&mut stage).profile("writer").is_some_and(|writer| !writer.rights.run));
    click(&mut stage, "reset-profile");
    assert!(crew(&mut stage).profile("writer").is_some_and(|writer| writer.rights.run));
}

#[test]
fn a_step_goes_in_a_list_before_the_review_and_leaves_it() {
    let mut stage = page("tab-steps");
    click(&mut stage, "step-qa-guide");
    let steps = |stage: &mut Stage| {
        let lists = crew(stage).lists();
        let list = lists.into_iter().find(|list| list.id == "end-to-end").expect("the list of the app");
        list.steps.into_iter().map(|step| step.step).collect::<Vec<_>>()
    };
    click(&mut stage, "in-end-to-end");
    assert_eq!(steps(&mut stage), ["plan", "code", "tests", "qa-guide", "review", "pr"]);
    click(&mut stage, "in-end-to-end");
    assert_eq!(steps(&mut stage), ["plan", "code", "tests", "review", "pr"]);
}

#[test]
fn a_new_ticket_starts_with_the_list_that_the_user_chose() {
    let mut stage = page("tab-steps");
    click(&mut stage, "list-with-a-guide");
    click(&mut stage, "new-tickets");
    assert_eq!(crew(&mut stage).first_list().id, "with-a-guide");
    click(&mut stage, "new-tickets");
    assert_eq!(crew(&mut stage).first_list().id, "end-to-end");
}

#[test]
fn the_arrows_move_between_the_tabs_and_the_lines() {
    let mut stage = page("tab-work");
    stage.press("right");
    stage.wait(EFFECT);
    assert!(has(&mut stage, "tab-activity") && !has(&mut stage, "agent-page"), "the activity takes the whole page");
    stage.press("right");
    stage.wait(EFFECT);
    assert!(has(&mut stage, "profile-page"));
    assert!(has(&mut stage, "delete-profile"), "the profile of the user shows first");
    stage.press("down");
    stage.wait(EFFECT);
    assert!(!has(&mut stage, "delete-profile"), "then the first one of the app");
    stage.press("enter");
    stage.press("escape");
    stage.press("right");
    stage.wait(EFFECT);
    assert!(has(&mut stage, "list-page"), "Escape leaves the prompt for the list");
}

#[test]
fn a_change_of_the_settings_keeps_the_one_that_is_on_its_way() {
    let mut stage = page("tab-profiles");
    click(&mut stage, "profile-writer");
    let web = |stage: &mut Stage| crew(stage).profile("writer").expect("the profile").rights.web;
    let before = web(&mut stage);
    // The window reads the first answer at once, and the next ones after a few milliseconds.
    stage.in_window(|window, cx| window.dispatch_action(Box::new(NextDetail), cx));
    stage.click("can-web");
    stage.in_window(|window, cx| window.dispatch_action(Box::new(NextDetail), cx));
    stage.wait(EFFECT);
    assert_ne!(web(&mut stage), before, "the change of the profile is not lost");
    assert_eq!(replica(&mut stage, |replica| replica.settings.detail), Detail::Full);
}

/// The user writes to an agent that works.
fn writing() -> Stage {
    let mut stage = page("tab-work");
    click(&mut stage, "agent-call_tester");
    stage.press("enter");
    stage.write("Try a slow network too.");
    stage.wait(ANSWER);
    stage
}

fn posted(stage: &mut Stage) -> Vec<Option<Member>> {
    replica(stage, |replica| {
        let posts = replica.open[&"th_offline".into()].posts.values();
        posts.filter(|post| post.text == "Try a slow network too.").map(|post| post.to.clone()).collect()
    })
}

#[test]
fn a_message_for_an_agent_that_ends_stays_and_can_leave() {
    let mut stage = writing();
    let ended = Command::StopAgents { thread: "th_offline".into(), agent: Some("call_tester".into()) };
    command(&mut stage, ended);
    stage.wait(EFFECT);
    assert!(label(&mut stage, "agent-ended").ends_with("ended. Claude gets this message."));
    stage.press("enter");
    stage.wait(EFFECT);
    assert_eq!(posted(&mut stage), [Some(Member::Agent("call_tester".into()))]);
    assert!(!is_there(&mut stage, "agent-ended"), "the box goes once it is empty");
}

#[test]
fn a_message_for_an_agent_waits_while_the_user_reads_another_one() {
    let mut stage = writing();
    click(&mut stage, "agent-call_writer");
    click(&mut stage, "agent-call_tester");
    stage.press("enter");
    stage.press("enter");
    stage.wait(EFFECT);
    assert_eq!(posted(&mut stage), [Some(Member::Agent("call_tester".into()))]);
}

/// The leader of the four agents is on the side, with a line for each agent.
fn with_the_leader() -> Stage {
    let mut stage = page("tab-work");
    stage.in_window(|window, cx| window.dispatch_action(Box::new(NextDetail), cx));
    stage.wait(EFFECT);
    click(&mut stage, "lead-th_offline");
    stage.wait(ANSWER);
    stage
}

#[test]
fn an_agent_in_the_conversation_of_its_leader_opens_on_the_same_page() {
    let mut stage = with_the_leader();
    let line = (0..40usize).find(|at| {
        let line = stage.find(("step", *at)).and_then(|row| row.label().map(|label| label.to_string()));
        line.is_some_and(|label| label.ends_with("Keep the last pages"))
    });
    stage.click(("step", line.expect("the line of the writer")));
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "agent-task"), "the page shows its conversation");
    assert!(is_there(&mut stage, "tab-work"), "it is still the page of the agents");
}

#[test]
fn a_folded_conversation_hides_its_agents_and_keeps_the_side() {
    let mut stage = page("tab-work");
    click(&mut stage, "agent-call_tester");
    click(&mut stage, "fold-th_offline");
    assert!(!has(&mut stage, "agent-call_tester") && !has(&mut stage, "lead-th_offline"));
    assert!(has(&mut stage, "room-th_offline") && has(&mut stage, "lead-th_waits"), "the other one stays open");
    assert!(has(&mut stage, "agent-task"), "the side still shows the agent");
    assert_eq!(label(&mut stage, "fold-th_offline"), "Unfold Read the pages without a network");
    click(&mut stage, "fold-th_offline");
    assert!(has(&mut stage, "agent-call_tester"));
}

#[test]
fn the_arrows_pass_over_a_folded_conversation() {
    let mut stage = page("tab-work");
    click(&mut stage, "agent-call_tester");
    click(&mut stage, "fold-th_offline");
    click(&mut stage, "tab-work");
    stage.press("down");
    stage.wait(EFFECT);
    let on = |stage: &mut Stage| stage.find("lead-th_readme").is_some_and(|row| row.selected() == Some(true));
    assert!(on(&mut stage), "the first line that shows");
}
