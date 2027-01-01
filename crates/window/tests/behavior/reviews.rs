//! The Reviews page, a pasted link, the start of a review and what Claude proposes on its comments.

use crate::common::{ANSWER, dispatch, is_there, label, open, replica, text};
use protocol::{Command, MessageId, PullId, Review, ReviewStage, Settings};
use stage::Stage;
use std::time::Duration;
use ui::prelude::ElementId;
use window::{
    client::Ask as _,
    go::{Go, LaunchReview, Target},
};

const LOAD: Duration = Duration::from_millis(500);
const LINK: &str = "https://git.atelier.test/atelier/pages/pulls/42";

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
    replica(stage, |replica| replica.pulls[&pull].review.clone())
}

fn set(stage: &mut Stage, change: impl FnOnce(&mut Settings)) {
    stage.update(|cx| {
        let mut settings = cx.replica().settings.clone();
        change(&mut settings);
        cx.command(Command::UpdateSettings(settings.into()));
    });
    stage.wait(ANSWER);
}

#[test]
fn the_arrows_then_enter_open_a_pull_request() {
    let mut stage = open("reviews");
    press(&mut stage, "down");
    press(&mut stage, "down");
    press(&mut stage, "up");
    press(&mut stage, "enter");
    stage.wait(LOAD);
    assert!(!is_there(&mut stage, "pulls"), "the page of the pull request is open");
    assert!(is_there(&mut stage, "pull"));
}

#[test]
fn the_search_and_the_repository_filter_the_list() {
    let mut stage = open("reviews");
    assert!(is_there(&mut stage, "pull-pr_7") && is_there(&mut stage, "pull-pr_12"));
    stage.write("#7");
    assert!(is_there(&mut stage, "pull-pr_7") && !is_there(&mut stage, "pull-pr_12"));
    press(&mut stage, "escape");
    assert!(is_there(&mut stage, "pull-pr_12"), "Escape gives the whole list back");

    let shown = |stage: &mut Stage| {
        let all: Vec<_> = replica(stage, |replica| replica.pulls.values().cloned().collect());
        all.into_iter().filter(|pull| is_there(stage, format!("pull-{}", pull.id))).collect::<Vec<_>>()
    };
    let all = shown(&mut stage).len();
    click(&mut stage, "choose-repo");
    click(&mut stage, ("repos", 1usize));
    let only = shown(&mut stage);
    assert!(!only.is_empty() && only.iter().all(|pull| pull.slug == only[0].slug), "one repository stays");
    assert!(only.len() < all);
    click(&mut stage, "choose-repo");
    click(&mut stage, ("repos", 0usize));
    assert_eq!(shown(&mut stage).len(), all);
}

#[test]
fn a_search_without_an_answer_can_be_cleared() {
    let mut stage = open("reviews-nothing");
    assert!(!is_there(&mut stage, "pulls"));
    click(&mut stage, "show-all");
    assert!(is_there(&mut stage, "pull-pr_7"));
}

#[test]
fn a_forge_that_does_not_answer_can_be_asked_again() {
    let mut stage = open("reviews-offline");
    assert!(label(&mut stage, "offline").starts_with("Gitea does not answer"));
    assert!(is_there(&mut stage, "pull-pr_7"), "the last list stays");
    click(&mut stage, "retry-forge");
    stage.wait(LOAD);
    assert!(!is_there(&mut stage, "offline"));
}

#[test]
fn the_button_of_a_row_starts_the_review_without_leaving_the_list() {
    let mut stage = open("reviews");
    assert_eq!(label(&mut stage, "act-pr_12"), "Start");
    click(&mut stage, "act-pr_12");
    assert_eq!(review(&mut stage, "pr_12").stage, ReviewStage::Running);
    assert!(is_there(&mut stage, "pulls"));
    assert_eq!(label(&mut stage, "act-pr_12"), "Watch");

    assert_eq!(label(&mut stage, "act-pr_7"), "Read");
    click(&mut stage, "act-pr_7");
    stage.wait(LOAD);
    assert!(is_there(&mut stage, "card-rm_text"), "Read opens the comments");
}

#[test]
fn a_list_without_a_forge_says_that_it_is_old() {
    let mut stage = open("reviews");
    assert!(!is_there(&mut stage, "forge-off"));
    set(&mut stage, |settings| settings.forge.url = None);
    assert!(is_there(&mut stage, "pull-pr_7") && is_there(&mut stage, "forge-off"));
    click(&mut stage, "no-forge");
    assert!(!is_there(&mut stage, "pulls"), "the settings of the reviews are open");
}

#[test]
fn a_start_from_a_list_takes_the_words_of_the_page() {
    let mut stage = open("launch");
    stage.write("Each page keeps its words");
    dispatch(&mut stage, Go(Target::Reviews));
    click(&mut stage, "act-pr_12");
    let review = review(&mut stage, "pr_12");
    assert_eq!(review.stage, ReviewStage::Running);
    assert_eq!(review.intent, "Each page keeps its words");
}

#[test]
fn a_pasted_link_opens_its_pull_request() {
    let mut stage = open("reviews-link");
    assert!(is_there(&mut stage, "watch"), "nothing starts before the user asks");
    assert!(replica(&mut stage, |replica| replica.pulls.values().all(|pull| pull.url != LINK)));
    press(&mut stage, "enter");
    stage.wait(LOAD);
    stage.wait(LOAD);
    assert!(replica(&mut stage, |replica| replica.pulls.values().any(|pull| pull.url == LINK)));
    assert!(is_there(&mut stage, "pull"), "the page of the pull request is open");
}

#[test]
fn a_bad_link_says_why_on_the_page() {
    let mut stage = open("reviews-link-failed");
    let said = label(&mut stage, "pasted");
    assert!(said.contains("Not found on Gitea"), "{said}");
    assert_eq!(label(&mut stage, "watch"), "Retry");
}

/// Opens the choices of the card, then writes where Claude looks first.
fn look_first_at(stage: &mut Stage, text: &str) {
    click(stage, "launch-options");
    click(stage, "look-first");
    stage.write(text);
}

#[test]
fn start_review_launches_one_pass_with_the_words_of_the_user() {
    let mut stage = open("launch-written");
    look_first_at(&mut stage, "pages/split.py");
    assert_eq!(review(&mut stage, "pr_12").stage, ReviewStage::New, "nothing starts without the launch");
    click(&mut stage, "launch");
    assert!(!is_there(&mut stage, "launch") && is_there(&mut stage, "review-runs"), "the card shows the work");
    let review = review(&mut stage, "pr_12");
    assert_eq!(review.stage, ReviewStage::Running);
    assert_eq!(review.intent, "An empty page does not break the import");
    assert_eq!(review.focus, "pages/split.py");
}

#[test]
fn a_review_that_runs_can_stop() {
    let mut stage = open("review-runs");
    assert_eq!(review(&mut stage, "pr_12").stage, ReviewStage::Running);
    click(&mut stage, "stop-review");
    stage.wait(LOAD);
    assert_ne!(review(&mut stage, "pr_12").stage, ReviewStage::Running);
    assert!(!is_there(&mut stage, "stop-review"));
}

#[test]
fn ctrl_enter_launches_from_the_intent_and_enter_writes_a_line() {
    let mut stage = open("launch");
    stage.write("Each page keeps its words");
    press(&mut stage, "enter");
    assert!(is_there(&mut stage, "launch"), "Enter in the intent starts nothing");
    stage.write("No page is lost");
    press(&mut stage, "ctrl-enter");
    let review = review(&mut stage, "pr_12");
    assert_eq!(review.stage, ReviewStage::Running);
    assert_eq!(review.intent, "Each page keeps its words\nNo page is lost");
}

#[test]
fn enter_in_the_focus_launches() {
    let mut stage = open("launch-written");
    look_first_at(&mut stage, "pages/split.py");
    press(&mut stage, "enter");
    assert!(!is_there(&mut stage, "launch"));
    assert_eq!(review(&mut stage, "pr_12").focus, "pages/split.py");
}

#[test]
fn the_launch_takes_the_repositories() {
    let mut stage = open("launch");
    click(&mut stage, "launch");
    let all = review(&mut stage, "pr_12").repos.len();
    assert!(all > 0, "Claude can read the other repositories");

    let mut stage = open("launch-options");
    click(&mut stage, "repo-0");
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
    replica(stage, |replica| {
        let drafts = replica.messages_of(&pull).into_iter();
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
    assert!(!is_there(&mut open("launch-options"), "fresh"), "a first pass has nothing to drop");
    let mut stage = open("launch-again");
    click(&mut stage, "launch-options");
    assert_eq!(stage.find("fresh").and_then(|found| found.checked()), Some(false));
    let before = drafts_of_claude(&mut stage, "pr_7");
    click(&mut stage, "launch");
    assert_eq!(drafts_of_claude(&mut stage, "pr_7"), before);
}

#[test]
fn escape_leaves_another_review_and_starts_nothing() {
    let mut stage = open("launch-again");
    press(&mut stage, "escape");
    assert!(!is_there(&mut stage, "launch"));
    assert!(is_there(&mut stage, "pull"), "the page stays");
    assert_ne!(review(&mut stage, "pr_7").stage, ReviewStage::Running);
}

#[test]
fn a_high_limit_is_said_before_the_launch() {
    assert_eq!(label(&mut open("launch"), "round-foot"), "");
    let mut stage = open("launch-limits");
    assert_eq!(label(&mut stage, "round-foot"), "5-hour limit at 82%");
    set(&mut stage, |settings| settings.alerts.limits = 90);
    assert_eq!(label(&mut stage, "round-foot"), "", "the user decides when a limit is high");
}

#[test]
fn a_new_pull_request_starts_its_review_without_a_change_of_page() {
    let mut stage = open("review-arrived");
    click(&mut stage, "arrived-launch");
    let review = review(&mut stage, "pr_12");
    assert_eq!(review.stage, ReviewStage::Running);
    assert!(!review.repos.is_empty(), "Claude can read the other repositories");
    assert!(is_there(&mut stage, "send"), "the thread stays on the screen");
    assert!(!is_there(&mut stage, "arrived-launch"));
}

#[test]
fn later_closes_the_notification_and_starts_nothing() {
    let mut stage = open("review-arrived");
    click(&mut stage, "arrived-later");
    assert!(!is_there(&mut stage, "arrived-launch"));
    assert_eq!(review(&mut stage, "pr_12").stage, ReviewStage::New);
}

#[test]
fn a_call_that_the_user_turned_off_shows_no_card() {
    let mut stage = open("review-arrived");
    set(&mut stage, |settings| settings.notify.pull_arrived = false);
    assert!(!is_there(&mut stage, "arrived-launch"));
    let mut stage = open("review-ready");
    set(&mut stage, |settings| settings.notify.messages_ready = false);
    assert!(!is_there(&mut stage, "ready-read"));
}

#[test]
fn ready_messages_open_their_review() {
    let mut stage = open("review-ready");
    click(&mut stage, "ready-read");
    stage.wait(LOAD);
    assert!(is_there(&mut stage, "check-review"));
    assert!(!is_there(&mut stage, "ready-read"));
}

#[test]
fn a_review_that_the_user_opened_has_no_card_any_more() {
    let mut stage = open("review-ready");
    assert!(is_there(&mut stage, "ready-read"));
    dispatch(&mut stage, Go(Target::Review("pr_7".into())));
    dispatch(&mut stage, Go(Target::Work));
    assert!(!is_there(&mut stage, "ready-read"));

    let mut stage = open("review-arrived");
    dispatch(&mut stage, Go(Target::Review("pr_12".into())));
    dispatch(&mut stage, Go(Target::Work));
    assert!(!is_there(&mut stage, "arrived-launch"));
}

#[test]
fn the_key_opens_the_card_of_a_new_review() {
    let mut stage = open("review-pull");
    dispatch(&mut stage, LaunchReview);
    assert!(is_there(&mut stage, "launch-view"));
    click(&mut stage, "launch-cancel");
    assert!(!is_there(&mut stage, "launch-view"));
}

fn has_point(stage: &mut Stage, id: &str) -> bool {
    let id = MessageId::from(id);
    replica(stage, |replica| replica.messages.contains_key(&id))
}

#[test]
fn remove_takes_away_the_point_that_claude_withdraws() {
    let mut stage = open("review-withdraw");
    assert!(has_point(&mut stage, "rm_cut"));
    click(&mut stage, "remove-rm_cut");
    assert!(!has_point(&mut stage, "rm_cut"));
    assert!(!is_there(&mut stage, "card-rm_cut"));
}

#[test]
fn keep_leaves_the_point_that_claude_withdraws() {
    let mut stage = open("review-withdraw");
    click(&mut stage, "keep-point-rm_cut");
    assert!(has_point(&mut stage, "rm_cut"));
    assert!(replica(&mut stage, |replica| replica.withdraw_of(&"rm_cut".into()).is_none()), "Claude has its answer");
    assert!(replica(&mut stage, |replica| replica.messages[&MessageId::from("rm_cut")].kept));
}

fn text_of(stage: &mut Stage, id: &str) -> (String, Option<String>) {
    let id = MessageId::from(id);
    replica(stage, |replica| {
        replica.messages.get(&id).map(|m| (m.text.clone(), m.original.clone())).unwrap_or_default()
    })
}

#[test]
fn replace_puts_the_new_text_of_claude_in_the_point() {
    let mut stage = open("review-rewrite");
    click(&mut stage, "replace-rm_commit");
    let new = "A power cut loses the pages of the last second, with no error. Say it in the docstring.";
    assert_eq!(text_of(&mut stage, "rm_commit"), (new.to_string(), Some(new.to_string())));
    assert!(!is_there(&mut stage, "replace-rm_commit"), "the offer closes");
}

#[test]
fn keep_mine_leaves_the_text_of_the_point() {
    let mut stage = open("review-rewrite");
    let before = text_of(&mut stage, "rm_commit");
    click(&mut stage, "keep-mine-rm_commit");
    assert_eq!(text_of(&mut stage, "rm_commit"), before);
    assert!(!is_there(&mut stage, "replace-rm_commit"));
}

#[test]
fn the_conversation_beside_the_review_starts_with_the_question_of_the_user() {
    let mut stage = open("review-talk");
    assert!(is_there(&mut stage, "talk-past"), "one line says what Claude did");
    assert!(is_there(&mut stage, "log-silent"));
    assert!(!is_there(&mut stage, ("point", 4usize)), "the tab of the review has the points");
    stage.write("Which of them blocks the merge?");
    click(&mut stage, "send");
    assert!(!is_there(&mut stage, "log-silent"));
    assert!(is_there(&mut stage, "log"));
}

#[test]
fn a_ninth_pull_request_keeps_the_page_where_the_user_wrote() {
    let mut stage = open("reviews-many");
    let go = |stage: &mut Stage, pull: &str| {
        dispatch(stage, Go(Target::Review(pull.into())));
        stage.wait(LOAD);
    };
    let write = |stage: &mut Stage| {
        stage.scroll("pull-about", 900.);
        click(stage, "write-comment");
    };
    go(&mut stage, "pr_4");
    write(&mut stage);
    stage.write("Ready for the release.");
    (0..9).for_each(|index| go(&mut stage, &format!("many_{index}")));
    go(&mut stage, "pr_4");
    write(&mut stage);
    press(&mut stage, "ctrl-enter");
    stage.wait(LOAD);
    let is_sent = |stage: &mut Stage, id: usize| {
        stage.find(("remark", id)).is_some_and(|remark| remark.label() == Some("you wrote: Ready for the release."))
    };
    assert!((9_500..9_520usize).any(|id| is_sent(&mut stage, id)), "the words were still in the box");
}

#[test]
fn the_page_work_knows_the_comments_from_the_start() {
    let mut stage = open("work");
    let row = label(&mut stage, text("work-pull-pr_7"));
    assert!(row.contains("5 comments"), "{row}");
    assert!(!row.contains("Claude found nothing"), "{row}");
}
