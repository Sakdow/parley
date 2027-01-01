//! The page of a pull request: the comments, their send, the verdict, the merge, the files and the map.

use crate::{
    common::{ANSWER, command, dispatch, frames, is_there, item, label, moves, open, replica},
    engine::{Does, Engine},
};
use demo::Demo;
use protocol::{
    Change, Command, MessageId, MessageKind, MessageState, PullId, PullState, Query, ReviewMessage, ReviewStage,
    SendState, Verdict, wire::ToEngine,
};
use stage::Stage;
use std::time::Duration;
use ui::prelude::ElementId;
use window::{
    Page,
    go::{Go, LaunchReview, Target, TogglePanel, ToggleThread},
    screens::bring,
};

const PULL: &str = "pr_7";
const APPROVED: &str = "pr_approved";
const SECOND: Duration = Duration::from_secs(1);

/// The places of the tabs of the page.
const REVIEW: usize = 1;
const FILES: usize = 2;
const MAP: usize = 3;

/// The click, then the answer of the engine.
fn click(stage: &mut Stage, id: impl Into<ElementId>) {
    stage.click(id);
    stage.wait(ANSWER);
}

fn press(stage: &mut Stage, key: &str) {
    stage.press(key);
    stage.wait(ANSWER);
}

fn message(stage: &mut Stage, id: &str) -> ReviewMessage {
    replica(stage, |replica| replica.messages[&MessageId::from(id)].clone())
}

fn messages(stage: &mut Stage) -> Vec<ReviewMessage> {
    replica(stage, |replica| replica.messages_of(&PullId::from(PULL)).into_iter().cloned().collect())
}

fn pull(stage: &mut Stage, id: &str) -> protocol::Pull {
    replica(stage, |replica| replica.pulls[&PullId::from(id)].clone())
}

fn tab(stage: &mut Stage, index: usize) {
    click(stage, ("pull-tabs", index));
}

fn is_on(stage: &mut Stage, id: impl Into<ElementId>) -> bool {
    stage.find(id).is_some_and(|found| found.selected() == Some(true))
}

/// Opens the check of the review, then sends it.
fn send(stage: &mut Stage) {
    click(stage, "check-review");
    click(stage, "send-review");
}

fn wait(stage: &mut Stage, seconds: u32) {
    for _ in 0..seconds {
        stage.wait(SECOND);
    }
}

#[test]
fn an_edited_message_leaves_with_its_new_text() {
    let mut stage = open("review-comments");
    click(&mut stage, "text-rm_text");
    press(&mut stage, "ctrl-a");
    stage.write("Le node lit encore cette clé.");
    click(&mut stage, "keep-rm_text");
    click(&mut stage, "check-review");
    assert!(is_there(&mut stage, "read-comments"), "the comments that nobody read come first");
    click(&mut stage, "send-rest");
    let sent = message(&mut stage, "rm_text");
    assert_eq!(sent.text, "Le node lit encore cette clé.");
    assert!(matches!(sent.state, MessageState::Held { .. }));

    wait(&mut stage, 7);
    assert!(matches!(message(&mut stage, "rm_text").state, MessageState::Sent { .. }));
    assert_eq!(message(&mut stage, "rm_commit").state, MessageState::Draft, "the user did not keep it");
}

#[test]
fn a_pause_is_enough_to_keep_the_text() {
    let mut stage = open("review-comments");
    click(&mut stage, "text-rm_text");
    press(&mut stage, "ctrl-a");
    stage.write("Plus court.");
    stage.wait(SECOND);
    assert_eq!(message(&mut stage, "rm_text").text, "Plus court.");
    stage.write(" Encore.");
    stage.wait(SECOND);
    assert_eq!(message(&mut stage, "rm_text").text, "Plus court. Encore.", "the cursor keeps its place");
    click(&mut stage, "reset-rm_text");
    let message = message(&mut stage, "rm_text");
    assert_eq!(Some(message.text), message.original, "the text of Claude comes back");
}

#[test]
fn keep_and_leave_out_go_to_the_next_comment() {
    let mut stage = open("review-comments");
    click(&mut stage, "keep-rm_text");
    assert!(message(&mut stage, "rm_text").kept);
    assert!(is_there(&mut stage, "line-rm_text") && is_there(&mut stage, "card-rm_commit"));
    press(&mut stage, "x");
    assert_eq!(message(&mut stage, "rm_commit").state, MessageState::Discarded);
    assert!(!is_there(&mut stage, "card-rm_commit"), "the next one opens");
    press(&mut stage, "y");
    assert_eq!(messages(&mut stage).iter().filter(|message| message.kept).count(), 2);

    click(&mut stage, "line-rm_commit");
    assert_eq!(label(&mut stage, "discard-rm_commit"), "Put back");
    click(&mut stage, "discard-rm_commit");
    assert_eq!(message(&mut stage, "rm_commit").state, MessageState::Draft);
}

#[test]
fn the_key_checks_the_review_then_sends_it() {
    let mut stage = open("review-comments-read");
    click(&mut stage, "line-rm_commit");
    click(&mut stage, "text-rm_commit");
    press(&mut stage, "ctrl-shift-enter");
    assert!(is_there(&mut stage, "send-review"), "the check opens first");
    assert_eq!(message(&mut stage, "rm_commit").state, MessageState::Draft);
    press(&mut stage, "ctrl-shift-enter");
    let all = messages(&mut stage);
    assert!(all.iter().all(|m| !matches!(m.state, MessageState::Draft)), "{all:#?}");
}

#[test]
fn a_comment_left_out_in_the_check_stays_here() {
    let mut stage = open("review-check");
    click(&mut stage, "flip-rm_text");
    assert_eq!(message(&mut stage, "rm_text").state, MessageState::Discarded);
    click(&mut stage, "flip-rm_text");
    assert_eq!(message(&mut stage, "rm_text").state, MessageState::Draft, "the user puts it back");
    click(&mut stage, "flip-rm_text");
    click(&mut stage, "send-review");
    wait(&mut stage, 7);
    assert_eq!(message(&mut stage, "rm_text").state, MessageState::Discarded, "it did not leave");
    assert!(matches!(message(&mut stage, "rm_commit").state, MessageState::Sent { .. }));
}

#[test]
fn the_check_keeps_the_comments_that_the_user_did_not_read() {
    let mut stage = open("review-check-early");
    assert!(messages(&mut stage).iter().all(|message| !message.kept));
    click(&mut stage, "keep-all");
    assert!(messages(&mut stage).iter().all(|message| message.kept));
}

#[test]
fn an_undo_in_the_five_seconds_sends_nothing() {
    let mut stage = open("review-comments-read");
    send(&mut stage);
    wait(&mut stage, 3);
    assert!(matches!(pull(&mut stage, PULL).review.send, SendState::Held { .. }));

    click(&mut stage, "cancel-send");
    wait(&mut stage, 7);
    assert_eq!(pull(&mut stage, PULL).review.send, SendState::Idle);
    let all = messages(&mut stage);
    assert!(all.iter().all(|message| !matches!(message.state, MessageState::Sent { .. } | MessageState::Held { .. })));
    assert!(is_there(&mut stage, "send-review"), "the review can leave again");
}

#[test]
fn a_whole_review_leaves_after_five_seconds() {
    let mut stage = open("review-comments-read");
    send(&mut stage);
    wait(&mut stage, 7);
    let left_out = MessageId::from("rm_cut");
    let all = messages(&mut stage);
    assert!(all.iter().all(|m| m.id == left_out || matches!(m.state, MessageState::Sent { .. })), "{all:#?}");
    assert!(is_there(&mut stage, "see-forge"));
    assert!(is_there(&mut stage, "take-back"), "one review, which the user can take back");
}

#[test]
fn a_failed_send_keeps_the_messages() {
    let mut stage = open("review-failed");
    assert!(matches!(pull(&mut stage, PULL).review.send, SendState::Failed { .. }));
    let text = message(&mut stage, "rm_text");
    assert!(matches!(text.state, MessageState::Failed { .. }) && !text.text.is_empty());
    assert!(is_there(&mut stage, "send-failed") && is_there(&mut stage, "retry-send"), "the user can try again");
}

#[test]
fn a_sent_message_can_be_taken_back() {
    let mut stage = open("review-sent");
    click(&mut stage, ("round-track", 1usize));
    click(&mut stage, "line-rm_commit");
    assert_eq!(label(&mut stage, "again-rm_commit"), "Take back", "the forge did not give the comment back yet");
}

#[test]
fn the_verdict_goes_to_the_engine() {
    let mut stage = open("review-check");
    for (index, verdict) in [Verdict::Approve, Verdict::Comment, Verdict::RequestChanges].into_iter().enumerate() {
        click(&mut stage, ("verdict", index));
        assert_eq!(pull(&mut stage, PULL).review.verdict, verdict);
    }
}

#[test]
fn the_user_cannot_approve_their_own_pull_request() {
    let mut stage = open("review-mine");
    tab(&mut stage, REVIEW);
    click(&mut stage, ("round-track", 2usize));
    assert_eq!(label(&mut stage, ("verdict", 0usize)), "Comment");
    assert!(!is_there(&mut stage, ("verdict", 1usize)));
}

#[test]
fn a_merge_waits_five_seconds_and_undo_stops_it() {
    let mut stage = open("review-merge");
    click(&mut stage, "merge");
    wait(&mut stage, 3);
    assert!(pull(&mut stage, APPROVED).review.end.is_some());
    click(&mut stage, "cancel-end");
    wait(&mut stage, 7);
    assert_eq!(pull(&mut stage, APPROVED).state, PullState::Open);
    assert!(is_there(&mut stage, "merge"), "the user can merge later");
}

#[test]
fn not_yet_closes_the_question_and_the_merge_stays_on_the_page() {
    let mut stage = open("review-merge");
    let asks = |stage: &mut Stage| replica(stage, |replica| replica.asks(&replica.pulls[&PullId::from(APPROVED)]));
    assert!(asks(&mut stage));
    click(&mut stage, "merge-later");
    assert!(!asks(&mut stage) && !is_there(&mut stage, "merge-later"));
    assert_eq!(pull(&mut stage, APPROVED).state, PullState::Open);
    click(&mut stage, "merge");
    assert!(pull(&mut stage, APPROVED).review.end.is_some(), "the user merges it later");
}

#[test]
fn a_merge_goes_to_the_forge() {
    let mut stage = open("review-merged");
    assert_eq!(pull(&mut stage, APPROVED).state, PullState::Merged);
    assert!(!is_there(&mut stage, "merge"));
}

#[test]
fn a_page_has_the_commits_of_its_branch() {
    let mut stage = open("review-commits");
    let first = label(&mut stage, ("commit", 0usize));
    assert!(first.split(", ").count() >= 3, "a title, a name and a date: {first}");
    assert!(!is_there(&mut stage, "commit-base"), "the branch is not in its base");
    let mut stage = open("review-commits-merged");
    assert_eq!(label(&mut stage, "commit-base"), "Merged into main");
}

#[test]
fn commits_that_do_not_come_can_be_asked_again() {
    let mut stage = open("review-commits-failed");
    assert!(is_there(&mut stage, "commits-failed") && !is_there(&mut stage, ("commit", 0usize)));
    click(&mut stage, "commits-retry");
    assert!(is_there(&mut stage, "commits-failed"), "the forge still refuses");
}

#[test]
fn a_merge_on_the_page_takes_the_commits_down_then_says_it() {
    let mut stage = open("review-commits");
    moves(&mut stage);
    stage.click("merge");
    let step = Duration::from_millis(20);
    let is_open = |stage: &mut Stage| pull(stage, APPROVED).state == PullState::Open;
    for _ in 0..500 {
        if is_open(&mut stage) {
            stage.wait(step);
        }
    }
    assert!(!is_open(&mut stage), "the forge merged it");
    stage.wait(step);
    assert_eq!(label(&mut stage, "commit-base"), "", "the commits are on their way");
    assert!(is_there(&mut stage, ("commit", 0usize)));
    frames(&mut stage, Duration::from_secs(1));
    assert_eq!(label(&mut stage, "commit-base"), "Merged into main");
}

#[test]
fn a_refused_merge_says_why_and_the_user_decides() {
    let mut stage = open("review-merge-failed");
    assert_eq!(pull(&mut stage, APPROVED).state, PullState::Open);
    let said = label(&mut stage, "pull-now");
    assert!(said.contains("Your token cannot merge on this repo"), "{said}");
    assert!(is_there(&mut stage, "retry-end"));
    click(&mut stage, "drop-end");
    assert!(pull(&mut stage, APPROVED).review.end.is_none());
    assert!(is_there(&mut stage, "merge"));
}

#[test]
fn the_user_asks_someone_to_review_their_pull_request() {
    let mut stage = open("review-mine");
    let asked = |stage: &mut Stage| pull(stage, "pr_4").reviewers.len();
    let before = asked(&mut stage);
    click(&mut stage, "ask-someone");
    click(&mut stage, ("readers", 0usize));
    stage.wait(SECOND);
    assert_eq!(asked(&mut stage), before + 1);
}

#[test]
fn a_review_joins_a_thread() {
    let mut stage = open("review-pull");
    click(&mut stage, "join");
    click(&mut stage, ("join-menu", 1usize));
    let joined = pull(&mut stage, PULL).review.joined.expect("a thread has the review");
    assert!(replica(&mut stage, |replica| replica.threads.contains_key(&joined)));
}

#[test]
fn a_review_leaves_its_thread() {
    let mut stage = open("review-joined");
    assert!(pull(&mut stage, PULL).review.joined.is_some());
    click(&mut stage, "detach");
    assert_eq!(pull(&mut stage, PULL).review.joined, None);
}

#[test]
fn a_message_on_a_line_starts_from_the_diff() {
    let mut stage = open("review-write");
    let before = messages(&mut stage).len();
    press(&mut stage, "ctrl-enter");
    let all = messages(&mut stage);
    assert_eq!(all.len(), before + 1);
    let new = all.iter().find(|message| message.text == "Why keep this line?").expect("the message exists");
    assert!(new.anchor.line > 0 && !new.anchor.text.is_empty(), "the message knows its line");
    assert!(!is_there(&mut stage, "add-message"), "the empty card closes");
}

/// Sends a message, then gives the paths that went with it.
fn attached(stage: &mut Stage, words: &str) -> String {
    stage.wait(ANSWER);
    stage.write(words);
    press(stage, "enter");
    let turn = replica(stage, |replica| {
        let turns = replica.open.values().flat_map(|open| open.turns.values());
        turns.filter(|turn| turn.text.contains(words)).map(|turn| format!("{:?}", turn.attachments)).next()
    });
    turn.expect("the message is in the conversation")
}

#[test]
fn the_user_asks_claude_about_a_comment() {
    let mut stage = open("review-comments");
    let path = message(&mut stage, "rm_text").anchor.path;
    click(&mut stage, "more-rm_text");
    let ask = item(&mut stage, "more-menu-rm_text", "Ask Claude");
    click(&mut stage, ask);
    stage.wait(ANSWER);
    let sent = attached(&mut stage, "Is it still true with an empty page?");
    assert!(sent.contains(&path) && sent.contains("comment: Some(rm_text)"), "{sent}");
}

#[test]
fn the_user_asks_claude_about_a_line() {
    let mut stage = open("review-write");
    click(&mut stage, "ask-line");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "add-message"), "a text stays in its box");
    let sent = attached(&mut stage, "Who reads this line?");
    assert!(sent.starts_with("[Lines"), "{sent}");
}

#[test]
fn a_second_click_on_fix_starts_no_second_thread() {
    let (engine, mut stage) = Engine::open(Demo::new(), Page::Review(PULL.into()));
    tab(&mut stage, REVIEW);
    engine.on.set(|frame| match frame {
        ToEngine::Command { command: Command::Fix { .. }, .. } => Does::Waits,
        _ => Does::Answers,
    });
    click(&mut stage, "fix-rm_text");
    let new = item(&mut stage, "fix-in-rm_text", "New thread");
    click(&mut stage, new);
    stage.click("fix-rm_text");
    stage.wait(ANSWER);
    assert!(stage.find(ElementId::NamedInteger("fix-in-rm_text".into(), 0)).is_none(), "the button waits");
    let count = engine.heard.borrow().iter().filter(|command| matches!(command, Command::Fix { .. })).count();
    assert_eq!(count, 1);
}

#[test]
fn a_second_click_on_address_sends_nothing() {
    let (engine, mut stage) = Engine::open(Demo::new(), Page::Review("pr_4".into()));
    engine.on.set(|frame| match frame {
        ToEngine::Command { command: Command::AddressPull { .. }, .. } => Does::Waits,
        _ => Does::Answers,
    });
    click(&mut stage, "address");
    click(&mut stage, "address");
    let count = engine.heard.borrow().iter().filter(|command| matches!(command, Command::AddressPull { .. })).count();
    assert_eq!(count, 1);
}

/// A comment of the user that did not leave.
fn draft_of_the_user(pull: &str) -> ReviewMessage {
    let mut known = open("review-comments");
    let message = message(&mut known, "rm_text");
    ReviewMessage {
        id: "rm_mine".into(),
        pull: pull.into(),
        original: None,
        wrote: None,
        state: MessageState::Draft,
        ..message
    }
}

#[test]
fn a_comment_of_the_user_does_not_hide_the_ones_of_the_others() {
    let mut demo = Demo::new();
    demo.put(Change::Message(draft_of_the_user("pr_4")));
    let (_engine, mut stage) = Engine::open(demo, Page::Review("pr_4".into()));
    assert_eq!(label(&mut stage, "address"), "Address");
}

#[test]
fn a_review_that_stopped_says_it_beside_a_comment_of_the_user() {
    let mut known = open("review-comments");
    let mut stopped = pull(&mut known, PULL);
    let all: Vec<_> = messages(&mut known).into_iter().map(|message| message.id).collect();
    stopped.review.conclusion = None;
    let mut demo = Demo::new();
    demo.put(Change::Pull(Box::new(stopped)));
    for message in all {
        demo.put(Change::MessageGone(PULL.into(), message));
    }
    let mine = |state| Change::Message(ReviewMessage { state, ..draft_of_the_user(PULL) });
    demo.put(mine(MessageState::Discarded));
    let (engine, mut stage) = Engine::open(demo, Page::Review(PULL.into()));
    for state in [MessageState::Discarded, MessageState::Draft] {
        engine.put(&mut stage, mine(state));
        assert!(label(&mut stage, "pull-now").contains("Claude did not finish"));
        assert!(is_there(&mut stage, "start-review"), "Claude can read it again");
    }
}

#[test]
fn the_page_of_the_send_has_a_way_back_with_nothing_to_send() {
    let mut demo = Demo::new();
    let mut known = open("review-comments");
    let mut silent = pull(&mut known, PULL);
    for message in messages(&mut known) {
        demo.put(Change::MessageGone(PULL.into(), message.id));
    }
    silent.review.verdict = Verdict::Comment;
    silent.review.general = String::new();
    demo.put(Change::Pull(Box::new(silent)));
    let (_engine, mut stage) = Engine::open(demo, Page::Review(PULL.into()));
    click(&mut stage, "check-review");
    assert!(!is_there(&mut stage, "send-review"));
    click(&mut stage, "review-back");
    assert!(!is_there(&mut stage, "review-back"));
}

#[test]
fn a_kind_changes_in_the_menu() {
    let mut stage = open("review-comments");
    let before = message(&mut stage, "rm_text").kind;
    assert_eq!(before, MessageKind::Blocking);
    click(&mut stage, "kind-rm_text");
    click(&mut stage, ("kinds-rm_text", 2usize));
    assert_ne!(message(&mut stage, "rm_text").kind, before);
}

#[test]
fn the_filter_leaves_one_author() {
    let mut stage = open("review-comments");
    assert!(is_there(&mut stage, "card-rm_text"));
    click(&mut stage, "comments-filter");
    click(&mut stage, ("comments-filter-menu", 2usize));
    assert!(!is_there(&mut stage, "card-rm_text") && !is_there(&mut stage, "line-rm_text"), "the user wrote nothing");
    click(&mut stage, "comments-filter");
    click(&mut stage, ("comments-filter-menu", 0usize));
    assert!(is_there(&mut stage, "line-rm_commit"));
}

#[test]
fn the_map_opens_the_diff_at_the_file() {
    let mut stage = open("review-map");
    assert!(is_there(&mut stage, "map-board") && !is_there(&mut stage, "diff"));
    click(&mut stage, ("point", 0usize));
    click(&mut stage, "map-line");
    stage.wait(SECOND);
    assert!(is_on(&mut stage, ("pull-tabs", FILES)) && !is_there(&mut stage, "map-board"));
    bring(&mut stage, "card-rm_text");
    assert!(is_there(&mut stage, "card-rm_text"), "the comment is under its line");
}

#[test]
fn every_file_of_the_pull_request_is_in_the_tree_of_its_folders() {
    let mut stage = open("review-file");
    let rows: Vec<_> = (0..8usize).map(|row| label(&mut stage, ("tree", row))).collect();
    let tree = ["pages", "pages/query.py", "pages/split.py", "pages/store.py", "tests", "tests/test_split.py"];
    assert_eq!(rows[..6], tree);
    assert_eq!(rows[7], "README.md");
    click(&mut stage, ("tree", 0usize));
    assert_eq!(label(&mut stage, ("tree", 1usize)), "tests", "a closed folder hides its files");
    click(&mut stage, "toggle-files");
    assert!(!is_there(&mut stage, ("tree", 0usize)), "the file takes the whole page");
    click(&mut stage, "toggle-files");
    assert!(is_there(&mut stage, ("tree", 0usize)));
}

#[test]
fn the_pager_and_its_keys_walk_the_files() {
    let mut stage = open("review-file");
    assert_eq!(label(&mut stage, "pull-pager-place"), "3 of 5");
    press(&mut stage, "f7");
    assert_eq!(label(&mut stage, "pull-pager-place"), "4 of 5");
    click(&mut stage, "pull-pager-previous");
    assert_eq!(label(&mut stage, "pull-pager-place"), "3 of 5");
    assert!(is_on(&mut stage, ("pull-tabs", FILES)));
}

#[test]
fn the_page_opens_where_the_work_is_and_each_tab_shows_its_part() {
    let mut stage = open("review");
    assert!(is_on(&mut stage, ("pull-tabs", REVIEW)), "Claude has comments to read");
    tab(&mut stage, 0);
    let people: Vec<_> = (0..3usize).map(|row| label(&mut stage, ("reviewer", row))).collect();
    assert!(people[0].starts_with("Sacha") && people[1].starts_with("You"), "{people:?}");
    assert_eq!(label(&mut stage, ("check", 1usize)), "tests, Passed");
    assert!(is_there(&mut stage, "pull-body"));
    click(&mut stage, "read-them");
    assert!(is_there(&mut stage, "card-rm_text"));
    tab(&mut stage, MAP);
    assert!(is_there(&mut stage, "map-board"));
}

#[test]
fn back_leaves_the_check_for_the_comments() {
    let mut stage = open("review-check");
    click(&mut stage, "review-back");
    assert!(!is_there(&mut stage, "send-review") && is_there(&mut stage, "check-review"));
}

#[test]
fn the_conversation_opens_beside_the_page_and_can_take_its_place() {
    let mut stage = open("review");
    assert!(!is_there(&mut stage, "send"), "the conversation starts closed");
    dispatch(&mut stage, TogglePanel);
    assert!(is_there(&mut stage, "send") && is_there(&mut stage, "pull"));
    dispatch(&mut stage, TogglePanel);
    assert!(!is_there(&mut stage, "send"));

    dispatch(&mut stage, ToggleThread);
    assert!(is_there(&mut stage, "send") && !is_there(&mut stage, "pull"), "it takes all the width at once");
    dispatch(&mut stage, ToggleThread);
    assert!(is_there(&mut stage, "send") && is_there(&mut stage, "pull"));
    click(&mut stage, "talk-close");
    assert!(!is_there(&mut stage, "send") && is_there(&mut stage, "pull"));
}

#[test]
fn a_sent_review_shows_the_answer_of_the_user_among_the_reviewers() {
    let mut stage = open("review-sent-pull");
    let people: Vec<_> = (0..3usize).map(|row| label(&mut stage, ("reviewer", row))).collect();
    assert_eq!(people[0], "Sacha, Asked for changes, before the last push");
    assert!(people[1].starts_with("You, ") && !people[1].contains("Not yet"), "{people:?}");
}

#[test]
fn the_facts_say_what_the_forge_does_not_know_yet() {
    let mut stage = open("review");
    dispatch(&mut stage, Go(Target::Review("pr_31".into())));
    stage.wait(SECOND);
    assert_eq!(label(&mut stage, "conflict"), "Conflict not known yet");
    assert_eq!(label(&mut stage, ("team", 0usize)), "Platform, Not yet");
    assert_eq!(label(&mut stage, ("dismissed", 0usize)), "Alix, Dismissed");
}

#[test]
fn the_form_of_the_next_pass_has_no_bar_under_it() {
    let mut stage = open("review");
    assert!(is_there(&mut stage, "check-review"));
    dispatch(&mut stage, LaunchReview);
    assert!(is_there(&mut stage, "launch-view"));
    assert!(!is_there(&mut stage, "read-comments") && !is_there(&mut stage, "check-review"));
}

#[test]
fn the_arrows_of_the_page_open_the_next_pull_request() {
    let mut stage = open("review");
    let before = label(&mut stage, "review-pager-place");
    click(&mut stage, "review-pager-next");
    stage.wait(SECOND);
    assert_ne!(label(&mut stage, "review-pager-place"), before);
    assert!(!is_there(&mut stage, "card-rm_text"));
}

#[test]
fn the_check_takes_the_comment_that_is_still_in_its_box() {
    let mut stage = open("review-write");
    let new = |stage: &mut Stage| messages(stage).into_iter().find(|message| message.text == "Why keep this line?");
    click(&mut stage, "check-review");
    assert!(new(&mut stage).is_some(), "the check lists it");
    click(&mut stage, "keep-all");
    click(&mut stage, "send-review");
    wait(&mut stage, 7);
    let new = new(&mut stage).expect("the comment is in the review");
    assert!(matches!(new.state, MessageState::Sent { .. }), "{new:?}");
}

#[test]
fn a_comment_that_the_engine_refuses_stays_in_its_box_and_nothing_leaves() {
    let (engine, mut stage) = Engine::open(Demo::new(), Page::Review(PULL.into()));
    tab(&mut stage, FILES);
    click(&mut stage, ("tree", 3usize));
    let line = (3..80usize).find(|row| stage.find(("line", *row)).is_some_and(|found| found.visible()));
    let line = line.expect("a line is on the screen") + 2;
    stage.hover(("line", line));
    stage.click(("write", line));
    stage.write("Why keep this line?");
    engine.on.set(|frame| match frame {
        ToEngine::Command { command: Command::AddMessage { .. }, .. } => Does::Refuses,
        _ => Does::Answers,
    });
    click(&mut stage, "check-review");
    assert!(messages(&mut stage).iter().all(|message| message.text != "Why keep this line?"));
    tab(&mut stage, FILES);
    bring(&mut stage, "add-message");
    engine.on.set(|_| Does::Answers);
    click(&mut stage, "add-message");
    assert!(messages(&mut stage).iter().any(|message| message.text == "Why keep this line?"), "the words stayed");
}

#[test]
fn undo_stops_the_review_that_leaves_after_a_merge_that_failed() {
    let mut stage = open("review-merge-failed");
    let general = Some("One more thing.".to_string());
    command(&mut stage, Command::EditReview { pull: APPROVED.into(), general, verdict: None });
    command(&mut stage, Command::SendReview { pull: APPROVED.into() });
    assert!(matches!(pull(&mut stage, APPROVED).review.send, SendState::Held { .. }));
    tab(&mut stage, FILES);
    click(&mut stage, "cancel-send");
    wait(&mut stage, 7);
    let review = pull(&mut stage, APPROVED).review;
    assert_eq!((review.send, review.sent_at), (SendState::Idle, None), "it did not leave");
}

#[test]
fn a_point_that_the_user_keeps_no_longer_asks_to_leave() {
    let mut stage = open("review-withdraw");
    let asks = |stage: &mut Stage| {
        replica(stage, |replica| replica.withdraw_of(&MessageId::from("rm_cut")).is_some_and(|one| one.is_open()))
    };
    assert!(asks(&mut stage));
    click(&mut stage, "check-review");
    stage.scroll("pull", 900.);
    click(&mut stage, "flip-rm_cut");
    assert!(message(&mut stage, "rm_cut").kept);
    assert!(!asks(&mut stage), "the answer of the user is in the check");
}

#[test]
fn a_text_that_the_user_writes_stays_when_claude_changes_the_comment() {
    let mut stage = open("review-comments");
    click(&mut stage, "text-rm_text");
    press(&mut stage, "ctrl-a");
    stage.write("Mine.");
    let theirs = Command::EditMessage { message: "rm_text".into(), text: Some("Theirs.".into()), kind: None };
    command(&mut stage, theirs);
    stage.write(" Still mine.");
    stage.wait(SECOND);
    assert_eq!(message(&mut stage, "rm_text").text, "Mine. Still mine.");
}

/// The author pushes, and the forge does not answer for the new commit.
fn pushed(refuses: fn(&ToEngine) -> Does, at: usize) -> (Engine, Stage) {
    let (engine, mut stage) = Engine::open(Demo::new(), Page::Review(PULL.into()));
    tab(&mut stage, at);
    stage.wait(SECOND);
    assert!(!is_there(&mut stage, "pull-late"));
    engine.on.set(refuses);
    let mut pull = pull(&mut stage, PULL);
    pull.head.sha = "d".repeat(40);
    engine.put(&mut stage, Change::Pull(Box::new(pull)));
    (engine, stage)
}

#[test]
fn the_files_say_that_they_are_from_an_older_commit() {
    let refuses = |frame: &ToEngine| match frame {
        ToEngine::Query { query: Query::PullDiff { .. }, .. } => Does::Refuses,
        _ => Does::Answers,
    };
    let (engine, mut stage) = pushed(refuses, FILES);
    assert_eq!(label(&mut stage, "pull-late"), "These files are from an older commit");
    assert!(is_there(&mut stage, "diff"), "the user can still read them");
    engine.on.set(|_| Does::Answers);
    click(&mut stage, "late-again");
    assert!(!is_there(&mut stage, "pull-late"));
}

#[test]
fn the_map_says_that_it_is_from_an_older_commit() {
    let refuses = |frame: &ToEngine| match frame {
        ToEngine::Query { query: Query::PullMap { .. }, .. } => Does::Refuses,
        _ => Does::Answers,
    };
    let (engine, mut stage) = pushed(refuses, MAP);
    assert_eq!(label(&mut stage, "pull-late"), "This map is from an older commit");
    engine.on.set(|_| Does::Answers);
    click(&mut stage, "late-again");
    assert!(!is_there(&mut stage, "pull-late") && is_there(&mut stage, "map-board"));
}

#[test]
fn the_card_that_starts_a_review_takes_a_workspace_that_comes_later() {
    let (workspace, pull) = replica(&mut open("review-new"), |replica| {
        (replica.workspaces.values().next().cloned(), replica.pulls[&PullId::from("pr_12")].clone())
    });
    let mut demo = Demo::empty();
    demo.put(Change::Pull(Box::new(pull)));
    let (engine, mut stage) = Engine::open(demo, Page::Review("pr_12".into()));
    tab(&mut stage, REVIEW);
    let starts = |stage: &mut Stage| {
        click(stage, "launch");
        self::pull(stage, "pr_12").review.stage != ReviewStage::New
    };
    assert!(!starts(&mut stage), "Claude has no folder to read from");
    engine.put(&mut stage, Change::Workspace(workspace.expect("the demo has a workspace")));
    assert!(starts(&mut stage));
}
