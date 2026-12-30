//! The parts of a pull request that can be old, missing or somewhere else: the remarks of an older commit, a read that
//! fails, the logs of the checks and the files of the comments.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

mod common;

use common::*;
use fake_gitea::{Effect, FakeGitea, Fault, PullSpec, RemarkSpec};
use review::{CheckState, Checks, Discussion, Forge, LogText, answer, discussion, everything, watch::fetch};

/// The same file as [`DIFF`], with other code on the line 3.
const NEXT: &str = "diff --git a/src/a.ts b/src/a.ts\n--- a/src/a.ts\n+++ b/src/a.ts\n@@ -1,3 +1,4 @@\n import x;\n-const old = 1;\n+const first = 1;\n+const third = 3;\n export {};\n";

fn broken(path: &str) -> Fault {
    Fault::new("GET", path, Effect::Status(403, "no right".into())).times(100)
}

fn texts(found: &Discussion) -> Vec<Vec<&str>> {
    found.talks.iter().map(|talk| talk.messages.iter().map(|message| message.body.as_str()).collect()).collect()
}

fn unread(found: &Discussion) -> Vec<&str> {
    found.unread.iter().map(|(part, _)| part.as_str()).collect()
}

#[tokio::test]
async fn a_remark_of_an_older_commit_and_a_new_one_on_its_line_are_two_discussions() {
    let server = two_pulls().start().await.unwrap();
    server.remark(REPO, 9, RemarkSpec::new("heron", "src/a.ts", 3, "Why 2?").resolved_by(ME));
    server.remark(REPO, 9, RemarkSpec::new("heron", "src/a.ts", 2, "Why 1?"));
    let forge = client(&server);
    let old = forge.pull(&at(9)).await.unwrap().head.sha;
    server.push(REPO, 9, NEXT);
    server.remark(REPO, 9, RemarkSpec::new("sorrel", "src/a.ts", 3, "Why 3?"));
    server.remark(REPO, 9, RemarkSpec::new("sorrel", "src/a.ts", 2, "And why first?"));
    let head = forge.pull(&at(9)).await.unwrap().head.sha;

    let found = discussion(&forge, &at(9), true).await.unwrap();
    assert_eq!(texts(&found), [vec!["Why 2?"], vec!["Why 1?", "And why first?"], vec!["Why 3?"]]);
    assert_eq!(
        found.talks.iter().map(|talk| (talk.resolved, talk.waits)).collect::<Vec<_>>(),
        [(true, false), (false, true), (false, true)]
    );
    let ages: Vec<_> = found.talks.iter().map(|talk| talk.old_commit(&head)).collect();
    assert_eq!(ages, [Some(old.as_str()), None, None]);
    assert_eq!(
        found.talks[0].messages[0].hunk,
        "@@ -1,2 +1,3 @@\n import x;\n-const old = 1;\n+const first = 1;\n+const second = 2;"
    );

    let place = found.shown(&head)[0].place.clone().unwrap();
    answer(&forge, &at(9), Some(&place), "It was 2.", &head).await.unwrap();
    let after = discussion(&forge, &at(9), true).await.unwrap();
    assert_eq!(texts(&after)[0], ["Why 2?", "It was 2."], "the answer stays with the old discussion");
}

#[tokio::test]
async fn one_part_of_the_discussion_that_fails_hides_no_other_part() {
    let server = two_pulls().start().await.unwrap();
    server.remark(REPO, 9, RemarkSpec::new("heron", "src/a.ts", 3, "Why 2?"));
    server.remark(REPO, 9, RemarkSpec::new("sorrel", "src/a.ts", 2, "Why 1?"));
    server.say(REPO, 9, "juniper", "When does it leave?");
    let forge = client(&server);
    let known = fetch(&forge, &at(9), None).await.unwrap();
    assert_eq!(known.remarks, 3);

    let reviews = forge.reviews(&at(9)).await.unwrap();
    let review = reviews.iter().find(|review| review.author == "heron" && review.remarks > 0).unwrap().id;
    server.fail(broken(&format!("/reviews/{review}/comments")));
    let found = everything(&forge, &at(9), true).await.unwrap();
    assert_eq!(texts(&found), [["Why 1?"], ["When does it leave?"]]);
    assert!(unread(&found)[0].starts_with("The remarks on the code of the review of heron, 20"), "{:?}", found.unread);
    assert!(found.unread[0].1.contains("no right"));
    let again = fetch(&forge, &at(9), Some(&known)).await.unwrap();
    assert_eq!(again.remarks, 3, "a remark that did not come is not an answered one");

    server.fail(broken("/issues/9/comments"));
    let found = everything(&forge, &at(9), true).await.unwrap();
    assert_eq!((texts(&found), unread(&found)[0]), (vec![vec!["Why 1?"]], "The messages of the conversation"));
    server.fail(broken("/pulls/9/reviews"));
    assert!(everything(&forge, &at(9), true).await.is_err(), "nothing came");
}

#[tokio::test]
async fn the_conversation_comes_without_the_reviews() {
    let server = two_pulls().start().await.unwrap();
    server.say(REPO, 9, "juniper", "When does it leave?");
    server.fail(broken("/pulls/9/reviews"));
    let forge = client(&server);
    let found = everything(&forge, &at(9), true).await.unwrap();
    assert_eq!(
        (texts(&found), unread(&found)),
        (vec![vec!["When does it leave?"]], vec!["The reviews and the remarks on the code"])
    );
    assert!(discussion(&forge, &at(9), false).await.is_err(), "the reviews are the only part here");
}

#[tokio::test]
async fn a_dismissed_review_and_an_edited_message_say_so() {
    let server = two_pulls().start().await.unwrap();
    server.decide(REPO, 9, "heron", "REQUEST_CHANGES", "Not like this.");
    server.dismiss(REPO, 9, "heron");
    let said = server.say(REPO, 9, "juniper", "Monday");
    server.say(REPO, 9, "juniper", "Fine");
    server.edit(REPO, 9, said, "Tuesday");
    let forge = client(&server);
    let found = everything(&forge, &at(9), true).await.unwrap();
    let marks: Vec<_> = found
        .talks
        .iter()
        .map(|talk| &talk.messages[0])
        .map(|message| (message.body.as_str(), message.dismissed, message.changed_at.is_some()))
        .collect();
    assert_eq!(marks, [("Not like this.", true, false), ("Tuesday", false, true), ("Fine", false, false)]);
    let pull = fetch(&forge, &at(9), None).await.unwrap();
    assert_eq!(pull.dismissed.iter().map(|one| one.login.as_str()).collect::<Vec<_>>(), ["heron"]);
    assert!(pull.reviewers.is_empty());
}

fn with_checks(count: usize) -> PullSpec {
    let spec = PullSpec::new(REPO, 5, "Many checks", ME).diff(DIFF);
    (0..count).fold(spec, |spec, index| {
        let state = if index == 110 { "failure" } else { "success" };
        spec.check(&format!("job {index}"), state, "")
    })
}

#[tokio::test]
async fn the_checks_of_all_the_pages_are_read() {
    for count in [0, 3, 50, 120] {
        let server = FakeGitea::builder().pull(with_checks(count)).start().await.unwrap();
        for without_limits in [false, true] {
            if without_limits {
                server.fail(broken("/settings/api"));
            }
            let forge = client(&server);
            let head = forge.pull(&at(5)).await.unwrap().head.sha;
            let Checks { state, all } = forge.checks(REPO, &head).await.unwrap();
            let expected = match count {
                0 => None,
                120 => Some(CheckState::Failure),
                _ => Some(CheckState::Success),
            };
            assert_eq!((all.len(), state), (count, expected), "without the limits: {without_limits}");
        }
    }
}

#[tokio::test]
async fn checks_that_fail_to_come_keep_the_old_ones_and_say_why() {
    let server = FakeGitea::builder().pull(with_checks(3)).start().await.unwrap();
    let forge = client(&server);
    let known = fetch(&forge, &at(5), None).await.unwrap();
    assert!(known.checks_at.is_some() && known.checks_failed.is_none());
    server.fail(broken("/status"));
    let again = fetch(&forge, &at(5), Some(&known)).await.unwrap();
    assert_eq!((&again.checks, again.checks_at), (&known.checks, known.checks_at));
    assert!(again.checks_failed.unwrap().contains("no right"));
    server.push(REPO, 5, NEXT);
    let new = fetch(&forge, &at(5), Some(&known)).await.unwrap();
    assert_eq!((new.checks, new.checks_at), (None, None), "the old ones are of another commit");
}

/// The logs of the checks of pull request 5, as a text or as the reason.
async fn logs(server: &FakeGitea) -> Vec<Result<Option<LogText>, String>> {
    let forge = client(server);
    let head = forge.pull(&at(5)).await.unwrap().head.sha;
    let checks = forge.checks(REPO, &head).await.unwrap().all;
    let read = forge.logs(REPO, &head, &checks).await;
    read.into_iter().map(|log| log.map_err(|error| error.to_string())).collect()
}

#[tokio::test]
async fn a_failed_job_has_the_end_of_its_log() {
    let long = format!("first\n{}the end é", "A line of the log.\n".repeat(80_000));
    let spec = PullSpec::new(REPO, 5, "A change", ME)
        .diff(DIFF)
        .check("ci / unit (push)", "failure", "Failing after 2s")
        .job(Some("2026-12-29T05:12:00Z \u{1b}[31mexpected 3\u{1b}[0m, found 2"))
        .check("outside", "failure", "")
        .log("https://ci.test/7")
        .check("ci / gone", "failure", "")
        .job(None)
        .check("ci / long", "failure", "")
        .job(Some(&long));
    let server = FakeGitea::builder().pull(spec).start().await.unwrap();
    let found = logs(&server).await;
    let short = LogText { text: "2026-12-29T05:12:00Z expected 3, found 2".into(), is_whole: true };
    assert_eq!(found[0], Ok(Some(short)));
    assert_eq!(found[1], Ok(None), "another program runs this check");
    assert_eq!(found[2], Err("The job did not start, or the forge deleted its log.".into()));
    let end = found[3].clone().unwrap().unwrap();
    assert!(!end.is_whole && end.text.starts_with("A line of the log.\n") && end.text.ends_with("the end é"));
    assert!(end.text.len() <= 1024 * 1024 && end.text.len() > 1_000_000);

    server.fail(Fault::new("GET", "/actions/runs", Effect::Status(404, "Not found".into())).times(9));
    let old = logs(&server).await;
    assert!(old[0].as_ref().unwrap_err().contains("needs Gitea 1.25"), "{old:?}");
    assert_eq!(old[1], Ok(None), "this check does not depend on the forge");
}

#[tokio::test]
async fn a_job_of_the_base_commit_has_its_log_too() {
    let spec = PullSpec::new(REPO, 5, "A change", ME).check("ci", "failure", "").job(Some("red")).on_base();
    let server = FakeGitea::builder().pull(spec).start().await.unwrap();
    assert_eq!(logs(&server).await, [Ok(Some(LogText { text: "red".into(), is_whole: true }))]);
}

#[tokio::test]
async fn the_files_of_the_comments_come_with_their_names() {
    let server = two_pulls().start().await.unwrap();
    let said = server.say(REPO, 7, "juniper", "It crashes.");
    server.attach(REPO, 7, said, "crash.log", b"boom");
    let image = server.upload("screen.png", b"PNG");
    let body = format!("See ![the screen]({}/attachments/{image})", server.url());
    server.remark(REPO, 7, RemarkSpec::new("sorrel", "src/a.ts", 3, &body));
    let forge = client(&server);
    let pull = forge.pull(&at(7)).await.unwrap();
    let found = everything(&forge, &at(7), false).await.unwrap();
    let files = review::files(&pull, Some(&found));
    let names: Vec<_> = files.iter().map(|file| (file.name.as_str(), file.bytes)).collect();
    assert_eq!(names, [("the screen", None), ("crash.log", Some(4))]);
    let screen = forge.file(&files[0].id).await.unwrap();
    assert_eq!((screen.name.as_str(), screen.bytes.as_slice()), ("screen.png", b"PNG".as_slice()));
    assert_eq!(forge.file(&files[1].id).await.unwrap().bytes, b"boom");
    assert!(forge.file("0000").await.is_err());
}

#[tokio::test]
async fn a_conflict_is_known_only_when_the_forge_finished_to_look_for_it() {
    let server = two_pulls().start().await.unwrap();
    let forge = client(&server);
    let state = |pull: &protocol::Pull| (pull.conflict, pull.conflict_unknown);
    server.push(REPO, 9, NEXT);
    server.set_conflict(REPO, 9, true);
    let pushed = fetch(&forge, &at(9), None).await.unwrap();
    assert_eq!(state(&pushed), (false, true));

    server.set_conflict(REPO, 7, true);
    let known = fetch(&forge, &at(7), None).await.unwrap();
    assert_eq!(state(&known), (true, false), "nothing changed for an hour");
    server.say(REPO, 7, "juniper", "It has a conflict.");
    let talked = fetch(&forge, &at(7), Some(&known)).await.unwrap();
    assert_eq!(state(&talked), (true, false), "a comment does not hide a known conflict");
    server.push(REPO, 7, NEXT);
    assert_eq!(state(&fetch(&forge, &at(7), Some(&talked)).await.unwrap()), (false, true));
}
