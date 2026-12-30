#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

mod common;

use common::*;
use fake_gitea::{Effect, FakeGitea, Fault, PullSpec, RemarkSpec, demo};
use protocol::{DiffSide, PullState};
use review::{
    CheckState, Forge, ForgeError, Gitea, List, NewPull, PullAt, answer, discussion, everything, parse_diff,
    parse_link, token::Token, watch::fetch,
};

#[tokio::test]
async fn the_user_is_asked_one_time() {
    let server = two_pulls().start().await.unwrap();
    let forge = client(&server);
    assert_eq!(forge.me().await.unwrap(), ME);
    assert_eq!(forge.me().await.unwrap(), ME);
    assert_eq!(server.requests(), ["GET /api/v1/user"]);
}

#[tokio::test]
async fn a_wrong_token_and_a_wrong_address_say_what_to_do() {
    let server = two_pulls().start().await.unwrap();
    let stranger = client_of(&server, "nobody");
    assert_eq!(stranger.search(List::Mine).await, Err(ForgeError::Unauthorized));
    assert!(Gitea::new("forge.test", &Token::new("x")).is_err());
    assert!(Gitea::new(server.url(), &Token::new("a\nb")).is_err());
    let forge = client(&server);
    assert_eq!(forge.pull(&at(404)).await, Err(ForgeError::NotFound));
    assert_eq!(forge.pull(&PullAt::new("team/none", 1)).await, Err(ForgeError::NotFound));
    assert!(matches!(forge.pull(&PullAt::new("no-slash", 1)).await, Err(ForgeError::Invalid(_))));
    assert!(!format!("{forge:?}").contains("token-"));
}

#[tokio::test]
async fn a_read_tries_again_after_an_error_of_the_server_and_after_a_silence() {
    let server = two_pulls().start().await.unwrap();
    let forge = client(&server);
    server.fail(Fault::new("GET", "/search", Effect::Status(502, String::new())).times(2));
    assert_eq!(forge.search(List::Requested).await.unwrap().len(), 1);
    server.fail(Fault::new("GET", "/search", Effect::Silent));
    assert_eq!(forge.search(List::Requested).await.unwrap().len(), 1);
    server.fail(Fault::new("GET", "/search", Effect::Status(503, String::new())).times(3));
    assert_eq!(forge.search(List::Requested).await, Err(ForgeError::Broken(503)));
}

#[tokio::test]
async fn a_pasted_link_gives_the_pull_request_with_its_remarks() {
    let server = two_pulls().start().await.unwrap();
    server.remark(REPO, 7, RemarkSpec::new(ME, "src/a.ts", 2, "Why?").reply("heron", "To be safe"));
    server.remark(REPO, 7, RemarkSpec::new("sorrel", "src/a.ts", 3, "Nice"));
    let forge = client(&server);
    let link = parse_link(&format!("{}/files", server.pull_url(REPO, 7))).unwrap();
    assert!(link.is_on(forge.base()));
    let pull = fetch(&forge, &link.at, None).await.unwrap();
    assert_eq!((pull.number, pull.state, pull.requested), (7, PullState::Open, true));
    assert_eq!(pull.remarks, 1, "only the line where the user wrote counts on the pull request of someone else");

    // Another app answers a line with a review of its own.
    server.remark(REPO, 7, RemarkSpec::new(ME, "src/a.ts", 4, "And here?"));
    assert_eq!(fetch(&forge, &link.at, None).await.unwrap().remarks, 1, "nobody answered");
    server.remark(REPO, 7, RemarkSpec::new("heron", "src/a.ts", 4, "Here too"));
    server.remark(REPO, 7, RemarkSpec::new("sorrel", "src/a.ts", 5, "Nice"));
    assert_eq!(fetch(&forge, &link.at, None).await.unwrap().remarks, 2);
}

#[tokio::test]
async fn a_team_request_survives_a_single_read() {
    let server =
        FakeGitea::builder().pull(PullSpec::new(REPO, 7, "A change", "heron").ask_team(&[ME])).start().await.unwrap();
    let forge = client(&server);
    let mut known = fetch(&forge, &at(7), None).await.unwrap();
    assert!(!known.requested, "Gitea gives the team and not its members");
    known.requested = true;
    assert!(fetch(&forge, &at(7), Some(&known)).await.unwrap().requested);
}

#[tokio::test]
async fn the_diff_replaces_a_missing_clone() {
    let server = two_pulls().start().await.unwrap();
    let files = client(&server).diff(&at(7)).await.unwrap();
    assert_eq!(files, parse_diff(DIFF));
    assert_eq!((files[0].added, files[0].removed), (2, 1));
}

#[tokio::test]
async fn the_commits_come_from_the_oldest_and_the_newest_stay_when_there_are_too_many() {
    let server = two_pulls().pull(PullSpec::new(REPO, 70, "feat: long", "heron").commits(70));
    let server = server.start().await.unwrap();
    let commits = client(&server).commits(&at(70), 60).await.unwrap();
    assert_eq!((commits.list.len(), commits.count), (60, 70));
    let (first, last) = (&commits.list[0], &commits.list[59]);
    assert_eq!((first.message.as_str(), first.author.as_str()), ("feat: part 11\n\nWhy part 11.", "heron"));
    assert_eq!(last.message, "feat: part 70\n\nWhy part 70.");
    assert!(last.at.0 > 0 && last.sha.len() == 40);
}

#[tokio::test]
async fn the_reviews_and_the_discussions_have_their_lines() {
    let server = two_pulls().start().await.unwrap();
    server.remark(REPO, 9, RemarkSpec::new("heron", "src/a.ts", 2, "Keep it").on_old_line());
    server.remark(REPO, 9, RemarkSpec::new("heron", "src/a.ts", 3, "Done?").resolved_by(ME));
    let found = discussion(&client(&server), &at(9), true).await.unwrap();
    assert_eq!(found.talks[0].place, Some(("src/a.ts".into(), DiffSide::Old, 2)));
    assert_eq!(found.talks.iter().map(|t| (t.resolved, t.waits)).collect::<Vec<_>>(), [(false, true), (true, false)]);
}

#[tokio::test]
async fn an_answer_goes_under_its_talk() {
    let server = two_pulls().start().await.unwrap();
    server.remark(REPO, 7, RemarkSpec::new("sorrel", "src/a.ts", 3, "Why this name?"));
    server.say(REPO, 7, "heron", "Ready for a look");
    let forge = client(&server);
    let head = forge.pull(&at(7)).await.unwrap().head.sha;
    let before = everything(&forge, &at(7), false).await.unwrap().shown(&head);
    assert_eq!(before.len(), 2, "the reviews of other people are read too");
    assert!(before.iter().all(|talk| !talk.waits), "the user joined no talk yet");

    let line = before[0].place.clone().unwrap();
    answer(&forge, &at(7), Some(&line), "It says what it holds.", &head).await.unwrap();
    answer(&forge, &at(7), None, "@heron I read it.", &head).await.unwrap();
    let after = everything(&forge, &at(7), false).await.unwrap().shown(&head);
    let authors = |talk: &protocol::Talk| talk.remarks.iter().map(|r| r.author.clone()).collect::<Vec<_>>();
    assert_eq!(after.len(), 3);
    assert_eq!(authors(&after[0]), ["sorrel", ME]);
    assert_eq!((after[2].remarks[0].body.as_str(), after[2].waits), ("@heron I read it.", false));
}

#[tokio::test]
async fn more_than_50_reviews_are_read() {
    let server = two_pulls().start().await.unwrap();
    for index in 0..70 {
        server.remark(REPO, 9, RemarkSpec::new("heron", "src/a.ts", index + 1, &format!("Remark {index}")));
    }
    let forge = client(&server);
    let published = forge.reviews(&at(9)).await.unwrap().iter().filter(|r| r.remarks == 1).count();
    assert_eq!(published, 70);
    assert_eq!(fetch(&forge, &at(9), None).await.unwrap().remarks, 70);
}

#[tokio::test]
async fn a_pull_request_is_opened_one_time() {
    let server = two_pulls().repo("team/site").start().await.unwrap();
    let forge = client(&server);
    let new = NewPull {
        title: "feat: a thing".into(),
        body: "Why".into(),
        head: "feat/a-thing".into(),
        base: "release/2".into(),
    };
    let first = forge.open("team/site", &new).await.unwrap();
    assert!(!first.existed && first.pull.mine);
    assert_eq!((first.pull.title.as_str(), first.pull.head.branch.as_str()), ("feat: a thing", "feat/a-thing"));
    let second = forge.open("team/site", &new).await.unwrap();
    assert!(second.existed);
    assert_eq!(second.pull.number, first.pull.number);

    let same = NewPull { head: "main".into(), base: "main".into(), ..new };
    assert!(matches!(forge.open("team/site", &same).await, Err(ForgeError::Refused(_))));
}

#[tokio::test]
async fn a_pull_request_that_is_open_without_an_answer_is_found() {
    let server = two_pulls().start().await.unwrap();
    server.fail(Fault::new("POST", "/pulls", Effect::Lost));
    let new = NewPull { title: "t".into(), body: String::new(), head: "fix/a".into(), base: "main".into() };
    let opened = client(&server).open(REPO, &new).await.unwrap();
    assert_eq!((opened.pull.number, opened.existed), (10, false));
    assert_eq!(server.writes().len(), 1);
}

#[tokio::test]
async fn the_demonstration_data_is_coherent() {
    let server = demo::builder().start().await.unwrap();
    let forge = client_of(&server, demo::ME);
    let poll = review::watch::poll(&forge, None, Default::default(), NOW).await.unwrap();
    assert_eq!((poll.changed.len(), poll.failed.len()), (8, 0));
    for pull in &poll.changed {
        let files = forge.diff(&pull.into()).await.unwrap();
        let sum = |f: fn(&protocol::FileDiff) -> u32| files.iter().map(f).sum::<u32>();
        assert_eq!((sum(|f| f.added), sum(|f| f.removed), files.len() as u32), (pull.added, pull.removed, pull.files));
        for talk in discussion(&forge, &pull.into(), true).await.unwrap().talks {
            let Some((path, side, line)) = talk.place else { continue };
            assert_eq!(side, DiffSide::New);
            let file = files.iter().find(|f| f.path == path).unwrap();
            assert!(file.hunks.iter().flat_map(|h| &h.lines).any(|l| l.new == Some(line)), "{path}:{line}");
        }
    }
    let waiting: Vec<_> = poll.changed.iter().filter(|p| p.mine).map(|p| p.remarks).collect();
    assert_eq!(waiting.iter().sum::<u32>(), 3);
    let broken = poll.changed.iter().find(|p| p.number == 91).unwrap();
    assert_eq!(forge.checks(&broken.slug, &broken.head.sha).await.unwrap().state, Some(CheckState::Failure));
}
