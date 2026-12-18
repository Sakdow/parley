#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

mod common;

use common::*;
use fake_gitea::{Effect, FakeGitea, Fault};
use protocol::{DiffSide, MessageId, Pull, ReviewMessage, ReviewSettings, Verdict};
use review::{
    Event, Forge, ForgeError, Gitea, RemoteState,
    send::{Attempt, Payload, PlanError, SendError, plan, submit_with, take_back},
    watch::fetch,
};
use serde_json::json;
use std::time::Duration;

struct Desk {
    server: FakeGitea,
    forge: Gitea,
    pull: Pull,
}

impl Desk {
    async fn open(number: u32) -> Self {
        let server = two_pulls().start().await.unwrap();
        let forge = client(&server);
        let pull = fetch(&forge, &at(number), None).await.unwrap();
        Self { server, forge, pull }
    }

    fn payload(&self, messages: &[ReviewMessage], verdict: Verdict, general: &str) -> Payload {
        plan(&self.pull, messages, verdict, general, &ReviewSettings::default()).unwrap()
    }

    fn two_notes(&self) -> Payload {
        let notes = [note("m1", &self.pull, 2, "First?"), note("m2", &self.pull, 3, "Second?")];
        self.payload(&notes, Verdict::Comment, "")
    }

    async fn send(&self, payload: &Payload, attempt: Attempt) -> Result<review::send::Receipt, SendError> {
        submit_with(&self.forge, payload, attempt, PACE).await
    }

    fn mine(&self) -> Vec<(String, String, Vec<String>)> {
        self.server.reviews(REPO, self.pull.number, ME)
    }
}

fn texts(all: &[&str]) -> Vec<String> {
    all.iter().map(|t| t.to_string()).collect()
}

const BOTH: [&str; 2] = ["question: First?", "question: Second?"];

#[tokio::test]
async fn one_message_leaves_alone() {
    let desk = Desk::open(7).await;
    let mut old = note("m1", &desk.pull, 2, "Why remove it?");
    old.anchor.side = DiffSide::Old;
    let receipt = desk.send(&desk.payload(&[old], Verdict::Comment, ""), Attempt::First).await.unwrap();

    let [write] = &desk.server.writes()[..] else { panic!() };
    assert_eq!(write.path, "/api/v1/repos/team/app/pulls/7/reviews");
    assert_eq!(
        write.body,
        json!({ "event": "COMMENT", "body": "", "commit_id": desk.pull.head.sha, "comments": [
            { "path": "src/a.ts", "body": "question: Why remove it?", "old_position": 2, "new_position": 0 }
        ] })
    );
    let [(id, Some(remote))] = &receipt.remarks[..] else { panic!("{receipt:?}") };
    assert_eq!(*id, MessageId::from("m1"));
    let remarks = desk.forge.review_remarks(&at(7), receipt.review).await.unwrap();
    assert_eq!((remarks[0].id, remarks[0].place.clone()), (*remote, Some(("src/a.ts".into(), DiffSide::Old, 2))));
    assert!(!receipt.recovered);
}

#[tokio::test]
async fn all_the_messages_leave_in_one_review_with_the_verdict() {
    let desk = Desk::open(7).await;
    let notes =
        [note("m1", &desk.pull, 2, "Same?"), note("m2", &desk.pull, 2, "Same?"), note("m3", &desk.pull, 3, "Other?")];
    let payload = desk.payload(&notes, Verdict::RequestChanges, "Two points to correct.");
    let receipt = desk.send(&payload, Attempt::First).await.unwrap();
    assert_eq!(
        desk.mine(),
        [(
            "REQUEST_CHANGES".to_string(),
            "Two points to correct.".to_string(),
            texts(&["question: Same?", "question: Same?", "question: Other?"])
        )]
    );
    let mut ids: Vec<_> = receipt.remarks.iter().map(|(_, id)| id.unwrap()).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 3, "each message has its own comment");
    assert!(!fetch(&desk.forge, &at(7), None).await.unwrap().requested);
}

#[tokio::test]
async fn an_approval_needs_no_text() {
    let desk = Desk::open(7).await;
    let receipt = desk.send(&desk.payload(&[], Verdict::Approve, ""), Attempt::First).await.unwrap();
    assert_eq!(receipt.remarks, []);
    assert_eq!(desk.mine(), [("APPROVED".to_string(), String::new(), vec![])]);
}

#[tokio::test]
async fn my_own_pull_request_accepts_a_comment_only() {
    let desk = Desk::open(9).await;
    let refused = plan(&desk.pull, &[], Verdict::Approve, "Good", &ReviewSettings::default());
    assert_eq!(refused, Err(PlanError::OwnPull));
    assert!(desk.server.writes().is_empty());

    let mut forced = desk.payload(&[], Verdict::Comment, "Good");
    forced.review.event = Event::Approve;
    let error = desk.send(&forced, Attempt::First).await.unwrap_err();
    assert_eq!(error, SendError::NotSent(ForgeError::Refused("approve your own pull is not allowed".into())));
    desk.send(&desk.payload(&[], Verdict::Comment, "Good"), Attempt::First).await.unwrap();
    assert_eq!(desk.mine().len(), 1);
}

#[tokio::test]
async fn a_refusal_gives_the_words_of_the_forge_and_sends_nothing() {
    let desk = Desk::open(7).await;
    desk.server.fail(Fault::new("POST", "/reviews", Effect::Status(422, "the line is too long".into())));
    let error = desk.send(&desk.two_notes(), Attempt::First).await.unwrap_err();
    assert_eq!(error, SendError::NotSent(ForgeError::Refused("the line is too long".into())));
    assert_eq!(desk.server.writes().len(), 1, "a write never tries again alone");
    assert!(desk.mine().is_empty());

    desk.send(&desk.two_notes(), Attempt::Again).await.unwrap();
    assert_eq!(desk.mine().len(), 1);
}

#[tokio::test]
async fn a_review_that_the_forge_accepted_without_an_answer_is_found() {
    let desk = Desk::open(7).await;
    desk.server.fail(Fault::new("POST", "/reviews", Effect::Lost));
    let receipt = desk.send(&desk.two_notes(), Attempt::First).await.unwrap();
    assert!(receipt.recovered);
    assert!(receipt.remarks.iter().all(|(_, id)| id.is_some()));
    assert_eq!(desk.mine(), [("COMMENT".to_string(), String::new(), texts(&BOTH))]);
}

#[tokio::test]
async fn a_retry_after_a_crash_does_not_send_two_times() {
    let desk = Desk::open(7).await;
    let payload = desk.two_notes();
    let sent = desk.send(&payload, Attempt::First).await.unwrap();

    let stored = serde_json::to_string(&payload).unwrap();
    let again = desk.send(&serde_json::from_str(&stored).unwrap(), Attempt::Again).await.unwrap();
    assert_eq!((again.review, again.remarks, again.recovered), (sent.review, sent.remarks, true));
    assert_eq!(desk.server.writes().len(), 1);
}

#[tokio::test]
async fn a_retry_without_a_trace_on_the_forge_sends() {
    let desk = Desk::open(7).await;
    desk.server.fail(Fault::new("POST", "/reviews", Effect::Silent));
    let payload = desk.two_notes();
    assert!(matches!(desk.send(&payload, Attempt::First).await, Err(SendError::Unsure(_))));
    assert!(desk.mine().is_empty());
    assert!(!desk.send(&payload, Attempt::Again).await.unwrap().recovered);
    assert_eq!(desk.mine().len(), 1);
}

#[tokio::test]
async fn two_approvals_of_two_versions_are_two_reviews() {
    let mut desk = Desk::open(7).await;
    let first = desk.payload(&[], Verdict::Approve, "");
    desk.send(&first, Attempt::First).await.unwrap();
    assert!(desk.send(&first, Attempt::Again).await.unwrap().recovered);

    desk.server.push(REPO, 7, DIFF);
    desk.pull = fetch(&desk.forge, &at(7), None).await.unwrap();
    let second = desk.payload(&[], Verdict::Approve, "");
    assert!(!desk.send(&second, Attempt::Again).await.unwrap().recovered);
    assert_eq!(desk.mine().len(), 2);
}

#[tokio::test]
async fn the_same_text_can_leave_again_when_the_user_asks() {
    let desk = Desk::open(7).await;
    desk.send(&desk.two_notes(), Attempt::First).await.unwrap();
    assert!(!desk.send(&desk.two_notes(), Attempt::First).await.unwrap().recovered);
    assert_eq!(desk.mine().len(), 2);
}

#[tokio::test]
async fn an_older_review_with_the_same_text_is_not_the_answer() {
    let desk = Desk::open(7).await;
    desk.send(&desk.two_notes(), Attempt::First).await.unwrap();
    desk.server.fail(Fault::new("POST", "/reviews", Effect::Silent));
    assert!(matches!(desk.send(&desk.two_notes(), Attempt::First).await, Err(SendError::Unsure(_))));
    assert_eq!(desk.mine().len(), 1);
}

#[tokio::test]
async fn a_failure_in_the_middle_leaves_no_trace() {
    let desk = Desk::open(7).await;
    desk.server.fail(Fault::new("POST", "/reviews", Effect::Half(1)));
    let payload = desk.two_notes();
    assert_eq!(desk.send(&payload, Attempt::First).await, Err(SendError::NotSent(ForgeError::Broken(500))));
    assert!(desk.mine().is_empty());
    desk.send(&payload, Attempt::Again).await.unwrap();
    assert_eq!(desk.mine(), [("COMMENT".to_string(), String::new(), texts(&BOTH))]);
}

#[tokio::test]
async fn a_crash_in_the_middle_does_not_publish_a_comment_two_times() {
    let desk = Desk::open(7).await;
    desk.server.fail(Fault::new("POST", "/reviews", Effect::Half(1)));
    let payload = desk.two_notes();
    assert!(desk.forge.submit(&payload.at, &payload.review).await.is_err());
    assert_eq!(desk.mine()[0].0, "PENDING");

    desk.send(&payload, Attempt::Again).await.unwrap();
    assert_eq!(desk.mine(), [("COMMENT".to_string(), String::new(), texts(&BOTH))]);
}

#[tokio::test]
async fn a_slow_forge_finishes_its_work() {
    let desk = Desk::open(7).await;
    desk.server.fail(Fault::new("POST", "/reviews", Effect::Slow(1, Duration::from_millis(550))));
    let receipt = desk.send(&desk.two_notes(), Attempt::First).await.unwrap();
    assert!(receipt.recovered);
    assert_eq!(desk.mine(), [("COMMENT".to_string(), String::new(), texts(&BOTH))]);
}

#[tokio::test]
async fn an_unfinished_review_of_the_user_is_never_published() {
    let desk = Desk::open(7).await;
    let mut other = desk.two_notes();
    other.review.remarks[0].body = "Written on the site".into();
    desk.server.fail(Fault::new("POST", "/reviews", Effect::Half(1)));
    assert!(desk.forge.submit(&other.at, &other.review).await.is_err());

    let error = desk.send(&desk.two_notes(), Attempt::First).await.unwrap_err();
    assert!(matches!(error, SendError::Unfinished { .. }));
    assert_eq!(desk.mine(), [("PENDING".to_string(), String::new(), texts(&["Written on the site"]))]);
}

#[tokio::test]
async fn a_review_is_taken_back_with_all_its_messages() {
    let desk = Desk::open(7).await;
    let alone = desk.payload(&[note("m0", &desk.pull, 2, "Alone?")], Verdict::Comment, "");
    desk.send(&alone, Attempt::First).await.unwrap();
    let receipt = desk.send(&desk.two_notes(), Attempt::First).await.unwrap();
    let ids: Vec<_> = receipt.remarks.iter().map(|(_, id)| id.unwrap()).collect();

    assert_eq!(take_back(&desk.forge, &at(7), ids[1]).await.unwrap(), ids);
    assert_eq!(desk.mine().len(), 1);
    assert_eq!(take_back(&desk.forge, &at(7), ids[1]).await.unwrap(), Vec::<u64>::new());
}

#[tokio::test]
async fn only_my_reviews_can_be_deleted() {
    let desk = Desk::open(7).await;
    desk.send(&desk.two_notes(), Attempt::First).await.unwrap();
    let review = desk.forge.reviews(&at(7)).await.unwrap();
    let mine = review.iter().find(|r| r.state == RemoteState::Published(Event::Comment)).unwrap();
    let other = client_of(&desk.server, "heron");
    assert!(matches!(other.delete_review(&at(7), mine.id).await, Err(ForgeError::Forbidden(_))));
    desk.forge.delete_review(&at(7), mine.id).await.unwrap();
    assert!(desk.mine().is_empty());
}
