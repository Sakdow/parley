//! The review of a pull request: the messages, their send, the verdict, the diff and the map.

use protocol::{MessageId, MessageKind, MessageState, PullId, ReviewMessage, SendState, Verdict};
use stage::Stage;
use std::time::Duration;
use ui::prelude::{ElementId, Look};
use window::client::Ask as _;

const PULL: &str = "pr_7";
const SECOND: Duration = Duration::from_secs(1);
const ANSWER: Duration = Duration::from_millis(60);

fn open(name: &str) -> Stage {
    let screen = window::screens::all().into_iter().find(|screen| screen.name == name).expect("the screen exists");
    screen.open(Look::default()).expect("the screen opens")
}

/// The click, then the answer of the engine.
fn click(stage: &mut Stage, id: impl Into<ElementId>) {
    stage.click(id);
    stage.wait(ANSWER);
}

/// A click on a card of a message, which the list may have below the screen.
fn click_card(stage: &mut Stage, id: &'static str) {
    window::screens::bring(stage, id);
    click(stage, id);
}

fn press(stage: &mut Stage, key: &str) {
    stage.press(key);
    stage.wait(ANSWER);
}

fn message(stage: &mut Stage, id: &str) -> ReviewMessage {
    stage.update(|cx| cx.replica().messages[&MessageId::from(id)].clone())
}

fn messages(stage: &mut Stage) -> Vec<ReviewMessage> {
    stage.update(|cx| cx.replica().messages_of(&PullId::from(PULL)).into_iter().cloned().collect())
}

fn pull(stage: &mut Stage) -> protocol::Pull {
    stage.update(|cx| cx.replica().pulls[&PullId::from(PULL)].clone())
}

fn segment(id: &'static str, index: u64) -> ElementId {
    ElementId::NamedInteger(id.into(), index)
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
    let mut stage = open("review");
    click_card(&mut stage, "text-rm_text");
    press(&mut stage, "ctrl-a");
    stage.write("Le node lit encore cette clé.");
    send(&mut stage);
    let sent = message(&mut stage, "rm_text");
    assert_eq!(sent.text, "Le node lit encore cette clé.");
    assert!(matches!(sent.state, MessageState::Held { .. }));

    wait(&mut stage, 7);
    assert!(matches!(message(&mut stage, "rm_text").state, MessageState::Sent { .. }));
}

#[test]
fn a_pause_is_enough_to_keep_the_text() {
    let mut stage = open("review");
    click_card(&mut stage, "text-rm_text");
    press(&mut stage, "ctrl-a");
    stage.write("Plus court.");
    stage.wait(SECOND);
    assert_eq!(message(&mut stage, "rm_text").text, "Plus court.");
    stage.write(" Encore.");
    stage.wait(SECOND);
    assert_eq!(message(&mut stage, "rm_text").text, "Plus court. Encore.", "the cursor keeps its place");
}

#[test]
fn the_key_checks_the_review_then_sends_it() {
    let mut stage = open("review");
    click_card(&mut stage, "text-rm_commit");
    press(&mut stage, "ctrl-shift-enter");
    assert!(stage.find("send-review").is_some(), "the check opens first");
    assert!(matches!(message(&mut stage, "rm_commit").state, MessageState::Draft));
    press(&mut stage, "ctrl-shift-enter");
    let all = messages(&mut stage);
    assert!(all.iter().all(|m| !m.state.is_editable() || m.state == MessageState::Lost), "{all:#?}");
}

#[test]
fn a_comment_left_out_in_the_check_stays_here() {
    let mut stage = open("review");
    click(&mut stage, "check-review");
    click(&mut stage, "check-rm_text");
    assert_eq!(message(&mut stage, "rm_text").state, MessageState::Discarded);
    click(&mut stage, "check-rm_text");
    assert_eq!(message(&mut stage, "rm_text").state, MessageState::Draft, "the user puts it back");
    click(&mut stage, "check-rm_text");
    click(&mut stage, "send-review");
    wait(&mut stage, 7);
    assert_eq!(message(&mut stage, "rm_text").state, MessageState::Discarded, "it did not leave");
    assert!(matches!(message(&mut stage, "rm_commit").state, MessageState::Sent { .. }));
}

#[test]
fn a_cancel_in_the_five_seconds_sends_nothing() {
    let mut stage = open("review");
    send(&mut stage);
    wait(&mut stage, 3);
    assert!(matches!(pull(&mut stage).review.send, SendState::Held { .. }));

    click(&mut stage, "cancel-send");
    wait(&mut stage, 7);
    assert_eq!(pull(&mut stage).review.send, SendState::Idle);
    let all = messages(&mut stage);
    assert!(all.iter().all(|message| !matches!(message.state, MessageState::Sent { .. } | MessageState::Held { .. })));
    assert!(stage.find("check-review").is_some(), "the review can leave again");
}

#[test]
fn a_whole_review_leaves_after_five_seconds() {
    let mut stage = open("review");
    send(&mut stage);
    wait(&mut stage, 7);
    let all = messages(&mut stage);
    assert!(all.iter().all(|m| matches!(m.state, MessageState::Sent { .. })));
    assert!(stage.find("see-forge").is_some());
    assert!(stage.find("take-back").is_some(), "one review, which the user can take back");
}

#[test]
fn a_failed_send_keeps_the_messages() {
    let mut stage = open("review-failed");
    assert!(matches!(pull(&mut stage).review.send, SendState::Failed { .. }));
    let text = message(&mut stage, "rm_text");
    assert!(matches!(text.state, MessageState::Failed { .. }) && !text.text.is_empty());
    assert!(stage.find("send-review").is_some(), "the user can try again");
}

#[test]
fn the_verdict_goes_to_the_engine() {
    let mut stage = open("review");
    click(&mut stage, "check-review");
    click(&mut stage, segment("verdict", 2));
    assert_eq!(pull(&mut stage).review.verdict, Verdict::RequestChanges);
    click(&mut stage, segment("verdict", 0));
    assert_eq!(pull(&mut stage).review.verdict, Verdict::Comment);
}

#[test]
fn the_user_cannot_approve_their_own_pull_request() {
    let mut stage = open("review-mine");
    click(&mut stage, "see-diff");
    click(&mut stage, "check-review");
    click(&mut stage, segment("verdict", 1));
    let verdict = stage.update(|cx| cx.replica().pulls[&PullId::from("pr_4")].review.verdict);
    assert_eq!(verdict, Verdict::Comment);
}

#[test]
fn a_review_joins_a_thread_then_leaves_it() {
    let mut stage = open("review");
    click(&mut stage, "join");
    click(&mut stage, segment("join-menu", 1));
    let joined = pull(&mut stage).review.joined.expect("a thread has the review");
    assert!(stage.update(|cx| cx.replica().threads.contains_key(&joined)));

    click(&mut stage, "join");
    click(&mut stage, "detach");
    assert_eq!(pull(&mut stage).review.joined, None);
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
    assert!(stage.find("add-message").is_none(), "the empty card closes");
}

#[test]
fn a_kind_changes_in_the_menu() {
    let mut stage = open("review");
    let before = message(&mut stage, "rm_text").kind;
    assert_eq!(before, MessageKind::Blocking);
    click_card(&mut stage, "kind-rm_text");
    click(&mut stage, segment("kinds-rm_text", 2));
    assert_ne!(message(&mut stage, "rm_text").kind, before);
}

#[test]
fn the_map_opens_the_diff_at_the_file() {
    let mut stage = open("review-map");
    assert!(stage.find("map-board").is_some());
    assert!(stage.find("diff").is_none());
    click(&mut stage, ("point", 0usize));
    click(&mut stage, "map-line");
    stage.wait(SECOND);
    assert!(stage.find("map-board").is_none());
    assert!(stage.find("diff").is_some());
    assert!(stage.find("text-rm_text").is_some(), "the line of the point is on the screen");
}

fn label(stage: &mut Stage, id: impl Into<ElementId>) -> String {
    stage.find(id).and_then(|found| found.label().map(Into::into)).unwrap_or_default()
}

#[test]
fn every_file_of_the_pull_request_is_in_the_tree_of_its_folders() {
    let mut stage = open("review-file");
    assert!(stage.find(("tree", 0usize)).is_none(), "the diff takes the whole panel");
    click(&mut stage, "toggle-files");
    let rows: Vec<_> = (0..7usize).map(|row| label(&mut stage, ("tree", row))).collect();
    let tree = ["pages, open", "pages/query.py", "pages/split.py", "pages/store.py", "tests, open"];
    assert_eq!(rows[..5], tree);
    assert_eq!(rows[5..], ["tests/test_split.py", "README.md"]);
    click(&mut stage, ("tree", 0usize));
    assert_eq!(label(&mut stage, ("tree", 0usize)), "pages, closed");
    assert_eq!(label(&mut stage, ("tree", 1usize)), "tests, open", "a closed folder hides its files");
}

#[test]
fn the_panel_of_a_review_opens_on_its_sections() {
    let mut stage = open("review-sections");
    assert!(stage.find("diff").is_none(), "the sections are the first page");
    assert_eq!(label(&mut stage, "pull-state"), "Open");
    let people: Vec<_> = (0..3usize).map(|row| label(&mut stage, ("reviewer", row))).collect();
    let said = ["sacha requested changes, before last push", "you review pending", "camille approved"];
    assert_eq!(people, said);
    assert_eq!(label(&mut stage, ("check", 1usize)), "tests");
    assert!(stage.find("pull-body").is_some());
    assert_eq!(label(&mut stage, ("pull-file", 0usize)), "pages/query.py");

    click(&mut stage, ("pull-file", 0usize));
    assert!(stage.find("pull-sections").is_none());
    assert!(stage.find("diff").is_some());
    click(&mut stage, "lens-back");
    assert!(stage.find("pull-sections").is_some(), "Back goes to the sections before the panel history");
    assert_eq!(label(&mut stage, "lens-title"), "PR #7");
}

#[test]
fn the_sections_open_the_map_and_all_the_comments() {
    let mut stage = open("review-sections");
    click(&mut stage, "pull-map");
    assert!(stage.find("map-board").is_some());
    click(&mut stage, "lens-back");
    click(&mut stage, "pull-comments");
    assert_eq!(label(&mut stage, "pull-page"), "Comments");
    assert!(stage.find(segment("comments-filter", 0)).is_some());
}

#[test]
fn the_pager_and_its_keys_walk_the_files() {
    let mut stage = open("review-file");
    assert_eq!(label(&mut stage, "pull-pager-place"), "3 of 5");
    press(&mut stage, "f7");
    assert_eq!(label(&mut stage, "pull-pager-place"), "4 of 5");
    click(&mut stage, "pull-pager-previous");
    assert_eq!(label(&mut stage, "pull-pager-place"), "3 of 5");
    click(&mut stage, "lens-back");
    assert!(stage.find("pull-sections").is_some(), "the steps between the files stay on the same page");
}

#[test]
fn back_leaves_the_check_for_the_page_before_it() {
    let mut stage = open("review-file");
    click(&mut stage, "check-review");
    assert_eq!(label(&mut stage, "pull-page"), "Check before the send");
    click(&mut stage, "lens-back");
    assert!(stage.find("diff").is_some());
}

#[test]
fn a_sent_message_stays_in_the_list_until_the_forge_gives_it_back() {
    let mut stage = open("review");
    send(&mut stage);
    wait(&mut stage, 7);
    assert!(matches!(message(&mut stage, "rm_commit").state, MessageState::Sent { .. }));

    click(&mut stage, segment("comments-filter", 0));
    window::screens::bring(&mut stage, "again-rm_commit");
    assert_eq!(label(&mut stage, "again-rm_commit"), "Take back", "the forge did not give the comment back yet");
}
