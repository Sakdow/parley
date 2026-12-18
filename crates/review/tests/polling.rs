#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

mod common;

use common::*;
use fake_gitea::{Effect, FakeGitea, Fault, PullSpec, RemarkSpec};
use protocol::{Pull, PullState, ReviewStage};
use review::{
    ForgeError, Gitea, merge_remote,
    watch::{Notice, NoticeKind, Poll, PollOptions, poll},
};

/// What the engine does with the answers.
struct Engine {
    forge: Gitea,
    known: Option<Vec<Pull>>,
}

impl Engine {
    async fn started(server: &FakeGitea) -> Self {
        let mut engine = Self { forge: client(server), known: None };
        engine.poll().await;
        engine
    }

    async fn ask(&self, options: PollOptions<'_>) -> Result<Poll, ForgeError> {
        poll(&self.forge, self.known.as_deref(), options, NOW).await
    }

    fn keep(&mut self, poll: &Poll) {
        let known = self.known.get_or_insert_default();
        for new in &poll.changed {
            match known.iter_mut().find(|p| p.id == new.id) {
                Some(old) => *old = merge_remote(Some(old), new.clone()),
                None => known.push(new.clone()),
            }
        }
    }

    async fn poll(&mut self) -> Vec<NoticeKind> {
        self.poll_with(PollOptions::default()).await
    }

    async fn poll_with(&mut self, options: PollOptions<'_>) -> Vec<NoticeKind> {
        let poll = self.ask(options).await.unwrap();
        assert_eq!(poll.failed, []);
        self.keep(&poll);
        poll.notices.into_iter().map(|n: Notice| n.kind).collect()
    }

    fn pull(&mut self, number: u32) -> &mut Pull {
        self.known.as_mut().unwrap().iter_mut().find(|p| p.number == number).unwrap()
    }
}

#[tokio::test]
async fn the_first_poll_reads_everything_and_gives_one_summary() {
    let server = two_pulls()
        .pull(PullSpec::new("team/site", 3, "Other", "heron").ask_team(&[ME]).draft())
        .start()
        .await
        .unwrap();
    let mut engine = Engine { forge: client(&server), known: None };
    assert_eq!(engine.poll().await, [NoticeKind::Baseline { requested: 2, mine: 1 }]);

    let pull = engine.pull(7).clone();
    assert_eq!((pull.author.as_str(), pull.requested, pull.mine), ("heron", true, false));
    assert_eq!((pull.added, pull.removed, pull.files, pull.commits), (2, 1, 1, 1));
    assert_eq!(pull.url, server.pull_url(REPO, 7));
    assert!(engine.pull(9).mine);
    let team = engine.pull(3).clone();
    assert!(team.requested && team.draft && !team.conflict);
}

#[tokio::test]
async fn a_quiet_poll_costs_two_requests() {
    let server = two_pulls().start().await.unwrap();
    let mut engine = Engine::started(&server).await;
    server.forget_requests();
    assert_eq!(engine.poll().await, []);
    assert_eq!(server.requests(), ["GET /api/v1/repos/issues/search"; 2]);
}

#[tokio::test]
async fn a_new_request_of_review_is_a_notice() {
    let server = two_pulls().start().await.unwrap();
    let mut engine = Engine::started(&server).await;
    server.add_pull(PullSpec::new(REPO, 12, "New", "sorrel").ask(ME).age_minutes(0));
    let notices = engine.poll().await;
    let id = engine.pull(12).id.clone();
    assert_eq!(notices, [NoticeKind::Requested { pull: id, again: false }]);
    assert_eq!(engine.poll().await, []);
}

#[tokio::test]
async fn the_remarks_on_my_pull_request_are_counted_until_i_answer() {
    let server = two_pulls().start().await.unwrap();
    let mut engine = Engine::started(&server).await;
    let id = engine.pull(9).id.clone();

    let first = server.remark(REPO, 9, RemarkSpec::new("heron", "src/a.ts", 2, "Rename this"));
    server.remark(REPO, 9, RemarkSpec::new("heron", "src/a.ts", 3, "Why?").reply(ME, "Because"));
    server.say(REPO, 9, "heron", "Can you rebase?");
    assert_eq!(engine.poll().await, [NoticeKind::Remarks { pull: id, count: 2 }]);
    assert_eq!(engine.pull(9).remarks, 2);

    server.say(REPO, 9, ME, "Done");
    server.resolve(REPO, 9, first, "heron");
    assert_eq!(engine.poll().await, []);
    assert_eq!(engine.pull(9).remarks, 0);
}

#[tokio::test]
async fn a_full_poll_sees_what_gitea_does_not_date() {
    let server = two_pulls().start().await.unwrap();
    let mut engine = Engine::started(&server).await;
    server.set_conflict(REPO, 9, true);
    engine.poll().await;
    assert!(!engine.pull(9).conflict);
    engine.poll_with(PollOptions { full: true, ..Default::default() }).await;
    assert!(engine.pull(9).conflict);

    server.set_conflict(REPO, 9, false);
    engine.poll().await;
    assert!(!engine.pull(9).conflict, "a conflict is read again at each poll");
}

#[tokio::test]
async fn a_push_a_merge_and_a_close_are_notices() {
    let server = two_pulls().pull(PullSpec::new(REPO, 8, "Third", "heron").ask(ME)).start().await.unwrap();
    let mut engine = Engine::started(&server).await;
    let (before, seven, eight, nine) = (
        engine.pull(7).head.sha.clone(),
        engine.pull(7).id.clone(),
        engine.pull(8).id.clone(),
        engine.pull(9).id.clone(),
    );

    server.push(REPO, 7, "");
    let notices = engine.poll().await;
    let after = engine.pull(7).head.sha.clone();
    assert_ne!(before, after);
    assert_eq!(notices, [NoticeKind::Pushed { pull: seven, from: before, to: after }]);

    server.merge(REPO, 9);
    server.close(REPO, 8);
    let notices = engine.poll().await;
    assert_eq!(notices.len(), 2);
    assert!(notices.contains(&NoticeKind::Merged { pull: nine }));
    assert!(notices.contains(&NoticeKind::Closed { pull: eight }));
    assert_eq!(engine.pull(9).state, PullState::Merged);

    server.forget_requests();
    assert_eq!(engine.poll().await, []);
    assert_eq!(server.requests().len(), 2, "a closed pull request is never read again");
}

#[tokio::test]
async fn what_the_user_did_in_the_app_stays() {
    let server = two_pulls().start().await.unwrap();
    let mut engine = Engine::started(&server).await;
    let pull = engine.pull(7);
    (pull.review.stage, pull.review.general, pull.repo) = (ReviewStage::Sent, "Thanks".into(), Some("repo_1".into()));
    server.say(REPO, 7, "heron", "A word");
    assert_eq!(engine.poll().await, [], "a pull request that I reviewed stays in the search and says nothing");
    let pull = engine.pull(7);
    assert_eq!((pull.review.stage, pull.review.general.as_str()), (ReviewStage::Sent, "Thanks"));
    assert_eq!(pull.repo, Some("repo_1".into()));
}

#[tokio::test]
async fn a_request_that_ends_keeps_the_pull_request() {
    let server = two_pulls().start().await.unwrap();
    let mut engine = Engine::started(&server).await;
    server.withdraw(REPO, 7, ME);
    let id = engine.pull(7).id.clone();
    assert_eq!(engine.poll().await, [NoticeKind::Withdrawn { pull: id }]);
    assert!(!engine.pull(7).requested);
    assert_eq!(engine.pull(7).state, PullState::Open);
}

#[tokio::test]
async fn more_than_one_page_is_read() {
    let mut builder = FakeGitea::builder().user(ME);
    for number in 1..=123 {
        builder = builder.pull(PullSpec::new(REPO, number, "Many", "heron").ask(ME));
    }
    let server = builder.start().await.unwrap();
    let mut engine = Engine { forge: client(&server), known: None };
    assert_eq!(engine.poll().await, [NoticeKind::Baseline { requested: 123, mine: 0 }]);
    let mut numbers: Vec<_> = engine.known.as_ref().unwrap().iter().map(|p| p.number).collect();
    numbers.sort_unstable();
    assert_eq!(numbers, (1..=123).collect::<Vec<_>>());
}

#[tokio::test]
async fn a_muted_repository_is_never_read() {
    let server = two_pulls().pull(PullSpec::new("team/noise", 1, "Noise", "heron").ask(ME)).start().await.unwrap();
    let mut engine = Engine { forge: client(&server), known: None };
    let muted = ["Team/Noise".to_string()];
    let notices = engine.poll_with(PollOptions { muted: &muted, full: true }).await;
    assert_eq!(notices, [NoticeKind::Baseline { requested: 1, mine: 1 }]);
    assert!(!server.requests().iter().any(|r| r.contains("noise")));
}

#[tokio::test]
async fn one_pull_request_that_fails_does_not_hide_the_others() {
    let server = two_pulls().start().await.unwrap();
    let mut engine = Engine::started(&server).await;
    server.say(REPO, 7, "heron", "A word");
    server.push(REPO, 9, "");
    server.fail(Fault::new("GET", "/pulls/7", Effect::Status(500, String::new())).times(20));
    let poll = engine.ask(PollOptions::default()).await.unwrap();
    assert_eq!(poll.failed, [(at(7), ForgeError::Broken(500))]);
    assert!(matches!(poll.notices[..], [Notice { kind: NoticeKind::Pushed { .. }, .. }]));
    engine.keep(&poll);
    assert!(engine.pull(7).requested);
}

#[tokio::test]
async fn a_forge_that_is_down_is_an_error_and_not_an_empty_list() {
    let server = two_pulls().start().await.unwrap();
    let engine = Engine::started(&server).await;
    drop(server);
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert!(matches!(engine.ask(PollOptions::default()).await, Err(ForgeError::Offline(_))));
}
