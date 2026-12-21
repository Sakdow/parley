//! The Reviews page, a pasted link and the launch of a review.

use protocol::{Answer, Command, DecisionId, MessageId, PullId, Review, ReviewStage, Settings};
use stage::Stage;
use std::time::Duration;
use ui::prelude::{ElementId, Look};
use window::client::Ask as _;

const LOAD: Duration = Duration::from_millis(500);
const ANSWER: Duration = Duration::from_millis(60);
const LINK: &str = "https://git.atelier.test/atelier/pages/pulls/42";

fn open(name: &str) -> Stage {
    let screen = window::screens::all().into_iter().find(|screen| screen.name == name).expect("the screen exists");
    screen.open(Look::default()).expect("the screen opens")
}

/// The click, then the answer of the engine.
fn click(stage: &mut Stage, id: impl Into<ElementId>) {
    stage.click(id);
    stage.wait(ANSWER);
}

fn press(stage: &mut Stage, key: &str) {
    stage.press(key);
    stage.wait(ANSWER);
}

fn review(stage: &mut Stage, pull: &str) -> Review {
    let pull = PullId::from(pull);
    stage.update(|cx| cx.replica().pulls[&pull].review.clone())
}

fn set(stage: &mut Stage, change: impl FnOnce(&mut Settings)) {
    stage.update(|cx| {
        let mut settings = cx.replica().settings.clone();
        change(&mut settings);
        cx.command(Command::UpdateSettings(settings.into()));
    });
    stage.wait(ANSWER);
}

fn segment(id: &'static str, index: u64) -> ElementId {
    ElementId::NamedInteger(id.into(), index)
}

#[test]
fn the_arrows_then_enter_open_a_pull_request() {
    let mut stage = open("reviews");
    press(&mut stage, "down");
    press(&mut stage, "down");
    press(&mut stage, "up");
    press(&mut stage, "enter");
    stage.wait(LOAD);
    assert!(stage.find("pulls").is_none(), "the page of the pull request is open");
    assert!(stage.find("pull").is_some(), "the panel shows the pull request");
}

#[test]
fn the_search_and_the_repository_filter_the_list() {
    let mut stage = open("reviews");
    assert!(stage.find("pull-pr_7").is_some() && stage.find("pull-pr_12").is_some());
    stage.write("#7");
    assert!(stage.find("pull-pr_7").is_some());
    assert!(stage.find("pull-pr_12").is_none());
    press(&mut stage, "escape");
    assert!(stage.find("pull-pr_12").is_some(), "Escape gives the whole list back");

    let repo = stage.update(|cx| cx.replica().pulls[&PullId::from("pr_7")].slug.clone());
    click(&mut stage, segment("repo", 1));
    let shown = |stage: &mut Stage| {
        let all: Vec<_> = stage.update(|cx| cx.replica().pulls.values().cloned().collect());
        all.into_iter().filter(|pull| stage.find(format!("pull-{}", pull.id)).is_some()).collect::<Vec<_>>()
    };
    let only = shown(&mut stage);
    assert!(!only.is_empty() && only.iter().all(|pull| pull.slug == only[0].slug), "one repository stays");
    click(&mut stage, segment("repo", 0));
    assert!(shown(&mut stage).iter().any(|pull| pull.slug == repo));
    assert!(shown(&mut stage).len() > only.len());
}

#[test]
fn a_pasted_link_opens_its_pull_request() {
    let mut stage = open("reviews-link");
    assert!(stage.find("watch").is_some(), "nothing starts before the user asks");
    assert!(stage.update(|cx| cx.replica().pulls.values().all(|pull| pull.url != LINK)));
    press(&mut stage, "enter");
    stage.wait(LOAD);
    stage.wait(LOAD);
    assert!(stage.update(|cx| cx.replica().pulls.values().any(|pull| pull.url == LINK)));
    assert!(stage.find("overview").is_some(), "the page of the pull request is open");
}

#[test]
fn a_bad_link_says_why_on_the_page() {
    let mut stage = open("reviews-link-failed");
    let row = stage.find("pasted").expect("the row of the link stays");
    assert!(row.label().is_some_and(|label| label.contains("Not found on Gitea")), "{row:?}");
    assert!(stage.find("watch").is_some(), "the user can try again");
}

#[test]
fn start_review_launches_one_pass_with_the_words_of_the_user() {
    let mut stage = open("launch-written");
    assert_eq!(review(&mut stage, "pr_12").stage, ReviewStage::New, "nothing starts without the launch");
    click(&mut stage, "launch");
    assert!(stage.find("launch").is_none(), "the dialog closes");
    let review = review(&mut stage, "pr_12");
    assert_eq!(review.stage, ReviewStage::Running);
    assert_eq!(review.intent, "An empty page does not break the import");
    assert_eq!(review.focus, "pages/split.py");
}

#[test]
fn ctrl_enter_launches_from_the_intent_and_enter_writes_a_line() {
    let mut stage = open("launch");
    stage.write("Each page keeps its words");
    press(&mut stage, "enter");
    assert!(stage.find("launch").is_some(), "Enter in the intent starts nothing");
    stage.write("No page is lost");
    press(&mut stage, "ctrl-enter");
    let review = review(&mut stage, "pr_12");
    assert_eq!(review.stage, ReviewStage::Running);
    assert_eq!(review.intent, "Each page keeps its words\nNo page is lost");
}

#[test]
fn enter_in_the_focus_launches() {
    let mut stage = open("launch-written");
    press(&mut stage, "enter");
    assert!(stage.find("launch").is_none());
    assert_eq!(review(&mut stage, "pr_12").focus, "pages/split.py");
}

#[test]
fn the_launch_takes_the_repositories() {
    let mut stage = open("launch");
    click(&mut stage, "launch");
    let all = review(&mut stage, "pr_12").repos.len();
    assert!(all > 0, "Claude can read the other repositories");

    let mut stage = open("launch");
    click(&mut stage, ("repo", 0usize));
    click(&mut stage, "launch");
    assert_eq!(review(&mut stage, "pr_12").repos.len(), all - 1, "the repository that the user left out is not read");
}

#[test]
fn a_new_pass_keeps_the_words_of_the_last_one() {
    let mut stage = open("launch-again");
    let before = review(&mut stage, "pr_7");
    assert!(!before.intent.is_empty() && before.conclusion.is_some());
    click(&mut stage, "launch");
    let after = review(&mut stage, "pr_7");
    assert_eq!(after.stage, ReviewStage::Running);
    assert_eq!((after.intent, after.repos), (before.intent, before.repos));
    assert!(after.conclusion.is_none(), "the end of the last pass goes");
}

fn drafts_of_claude(stage: &mut Stage, pull: &str) -> Vec<MessageId> {
    let pull = PullId::from(pull);
    stage.update(|cx| {
        let drafts = cx.replica().messages_of(&pull).into_iter();
        drafts.filter(|m| m.original.is_some() && m.state.is_editable()).map(|m| m.id.clone()).collect()
    })
}

#[test]
fn start_from_scratch_drops_the_drafts_of_claude_and_opens_a_new_conversation() {
    let mut stage = open("launch-fresh");
    let before = review(&mut stage, "pr_7");
    assert!(!drafts_of_claude(&mut stage, "pr_7").is_empty());
    click(&mut stage, "launch");
    let after = review(&mut stage, "pr_7");
    assert!(after.thread.is_some() && after.thread != before.thread, "a new conversation");
    assert!(drafts_of_claude(&mut stage, "pr_7").is_empty());
    assert!(after.general.is_empty());
}

#[test]
fn start_from_scratch_is_off_and_comes_only_after_a_pass() {
    assert!(open("launch").find("fresh").is_none(), "a first pass has nothing to drop");
    let mut stage = open("launch-again");
    assert_eq!(stage.find("fresh").and_then(|found| found.checked()), Some(false));
    let before = drafts_of_claude(&mut stage, "pr_7");
    click(&mut stage, "launch");
    assert_eq!(drafts_of_claude(&mut stage, "pr_7"), before);
}

#[test]
fn escape_closes_the_dialog_and_starts_nothing() {
    let mut stage = open("launch-written");
    press(&mut stage, "escape");
    assert!(stage.find("launch").is_none());
    assert_eq!(review(&mut stage, "pr_12").stage, ReviewStage::New);
}

#[test]
fn a_high_limit_is_said_before_the_launch() {
    assert!(open("launch").find("cost").is_none());
    assert!(open("launch-limits").find("cost").is_some());
}

#[test]
fn the_user_decides_when_a_limit_is_high() {
    let mut stage = open("launch-limits");
    set(&mut stage, |settings| settings.alerts.limits = 90);
    assert!(stage.find("cost").is_none());
}

#[test]
fn a_new_pull_request_starts_its_review_without_a_change_of_page() {
    let mut stage = open("review-arrived");
    click(&mut stage, "arrived-launch");
    let review = review(&mut stage, "pr_12");
    assert_eq!(review.stage, ReviewStage::Running);
    assert!(!review.repos.is_empty(), "Claude can read the other repositories");
    assert!(stage.find("send").is_some(), "the thread stays on the screen");
    assert!(stage.find("arrived-launch").is_none());
}

#[test]
fn later_closes_the_notification_and_starts_nothing() {
    let mut stage = open("review-arrived");
    click(&mut stage, "arrived-later");
    assert!(stage.find("arrived-launch").is_none());
    assert_eq!(review(&mut stage, "pr_12").stage, ReviewStage::New);
}

#[test]
fn ready_messages_open_their_review() {
    let mut stage = open("review-ready");
    click(&mut stage, "ready-read");
    stage.wait(LOAD);
    assert!(stage.find("check-review").is_some());
    assert!(stage.find("ready-read").is_none());
}

fn has_point(stage: &mut Stage, id: &str) -> bool {
    let id = MessageId::from(id);
    stage.update(|cx| cx.replica().messages.contains_key(&id))
}

#[test]
fn remove_takes_away_the_point_that_claude_withdraws() {
    let mut stage = open("review-withdraw");
    assert!(has_point(&mut stage, "rm_cut"));
    click(&mut stage, "remove-point");
    assert!(!has_point(&mut stage, "rm_cut"), "the point is gone");
    assert!(stage.find("remove-point").is_none(), "the question closes");
    assert!(stage.find(("point", 9usize)).is_some(), "the pass keeps the line of the removed point");
}

#[test]
fn keep_or_a_typed_answer_leaves_the_point() {
    let mut stage = open("review-withdraw");
    click(&mut stage, "keep-point");
    assert!(has_point(&mut stage, "rm_cut"));
    assert!(stage.find("remove-point").is_none());

    let mut stage = open("review-withdraw");
    stage.write("The cut is on purpose");
    press(&mut stage, "enter");
    assert!(has_point(&mut stage, "rm_cut"));
    let answer = stage.update(|cx| cx.replica().decisions[&DecisionId::from("dec_withdraw")].answer.clone());
    assert_eq!(answer, Some(Answer::Deny { reason: Some("The cut is on purpose".into()) }));
}

fn text_of(stage: &mut Stage, id: &str) -> (String, Option<String>) {
    let id = MessageId::from(id);
    stage.update(|cx| cx.replica().messages.get(&id).map(|m| (m.text.clone(), m.original.clone())).unwrap_or_default())
}

#[test]
fn replace_puts_the_new_text_of_claude_in_the_point() {
    let mut stage = open("review-rewrite");
    click(&mut stage, "replace-text");
    let new = "A power cut loses the pages of the last second, with no error. Say it in the docstring.";
    assert_eq!(text_of(&mut stage, "rm_commit"), (new.to_string(), Some(new.to_string())));
    assert!(stage.find("replace-text").is_none(), "the question closes");
}

#[test]
fn keep_mine_leaves_the_text_of_the_point() {
    let mut stage = open("review-rewrite");
    let before = text_of(&mut stage, "rm_commit");
    click(&mut stage, "keep-text");
    assert_eq!(text_of(&mut stage, "rm_commit"), before);
    assert!(stage.find("replace-text").is_none());
}

#[test]
fn each_point_of_claude_has_its_line_in_the_pass() {
    let mut stage = open("review");
    for step in [4usize, 5, 7, 9, 10] {
        assert!(stage.find(("point", step)).is_some(), "the point of step {step} shows");
    }
    assert!(stage.find(("point", 3usize)).is_none(), "a command stays a line of work");
}
