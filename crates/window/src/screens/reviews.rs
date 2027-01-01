//! The states of the reviews: the list, the messages and the sends.

use super::{Page, Screen};
use crate::{client::Ask as _, go::ToggleThread};
use demo::Demo;
use protocol::*;
use stage::Stage;
use std::time::Duration;
use ui::prelude::ElementId;

pub(super) const PAUSE: Duration = Duration::from_millis(60);
const LOAD: Duration = Duration::from_millis(400);
/// `pages/store.py` in the files of `pr_7`, the file with the points of Claude.
const STORE: usize = 3;
/// The long file of `large`.
const LONG: usize = 1;

pub(super) fn review() -> Page {
    Page::Review("pr_7".into())
}

/// The pull request of the user, with two remarks.
pub(super) fn mine() -> Page {
    Page::Review("pr_4".into())
}

/// Nobody read it here.
pub(super) fn new() -> Page {
    Page::Review("pr_12".into())
}

fn approved_page() -> Page {
    Page::Review("pr_approved".into())
}

#[allow(clippy::too_many_lines, reason = "one entry for each screen")]
pub fn all() -> Vec<Screen> {
    let screen = |name, page: fn() -> Page, scene: fn() -> Demo, steps: fn(&mut Stage)| Screen {
        scene,
        steps,
        ..Screen::new(name, page, Vec::new())
    };
    vec![
        screen("reviews-empty", || Page::Reviews, nothing, |stage| stage.wait(LOAD)),
        screen("reviews-no-token", || Page::Reviews, no_token, |stage| stage.wait(LOAD)),
        screen("reviews-search", || Page::Reviews, Demo::new, |stage| stage.write("token")),
        screen(
            "reviews-nothing",
            || Page::Reviews,
            Demo::new,
            |stage| {
                stage.write("invoice");
                stage.wait(LOAD);
            },
        ),
        screen("reviews-offline", || Page::Reviews, offline, |stage| stage.wait(LOAD)),
        screen(
            "reviews-link",
            || Page::Reviews,
            Demo::new,
            |stage| {
                stage.write("https://git.atelier.test/atelier/pages/pulls/42");
            },
        ),
        screen(
            "reviews-many",
            || Page::Reviews,
            many,
            |stage| {
                stage.press("down");
                stage.press("down");
            },
        ),
        screen(
            "reviews-link-failed",
            || Page::Reviews,
            bad_link,
            |stage| {
                stage.write("https://git.atelier.test/atelier/pages/pulls/42");
                stage.press("enter");
                stage.wait(LOAD);
                stage.wait(PAUSE);
            },
        ),
        screen("review-arrived", || Page::Thread("th_bug".into()), arrived, |stage| stage.wait(LOAD)),
        screen(
            "review-arrived-started",
            || Page::Thread("th_bug".into()),
            arrived,
            |stage| {
                stage.wait(LOAD);
                stage.click("arrived-launch");
                stage.wait(PAUSE);
            },
        ),
        screen("review-ready", || Page::Thread("th_bug".into()), ready, |stage| stage.wait(LOAD)),
        screen("review-pull", review, Demo::new, |stage| pick_tab(stage, PULL)),
        screen("review-new", new, Demo::new, |stage| stage.wait(PAUSE)),
        screen("review-hotfix", || Page::Review("pr_31".into()), Demo::new, |stage| stage.wait(PAUSE)),
        screen("review-draft", new, draft, |stage| stage.wait(PAUSE)),
        screen("review-runs", new, Demo::new, |stage| {
            stage.click("start-review");
            stage.wait(LOAD);
        }),
        screen("review-read", review, Demo::new, |stage| pick_step(stage, 0)),
        screen("review-comments", review, Demo::new, |stage| stage.wait(PAUSE)),
        screen("review-comments-read", review, read_all, |stage| stage.wait(PAUSE)),
        screen("review-comments-none", review, silent, |stage| pick_step(stage, 1)),
        screen("review-kinds", review, Demo::new, |stage| {
            let text = "The PR deletes this key. The node still reads it.".to_string();
            command(stage, Command::EditMessage { message: "rm_text".into(), text: Some(text), kind: None });
            stage.click("kind-rm_text");
        }),
        screen("review-lost", review, lost, |stage| stage.click("line-rm_commit")),
        screen("review-withdraw", review, withdraw, |stage| stage.click("line-rm_cut")),
        screen("review-rewrite", review, rewrite, |stage| stage.click("line-rm_commit")),
        screen("review-check", review, read_all, |stage| stage.click("check-review")),
        screen("review-check-early", review, Demo::new, |stage| pick_step(stage, 2)),
        screen("review-held", review, read_all, send),
        screen("review-failed", review, refused, |stage| {
            send(stage);
            leave(stage);
        }),
        screen("review-sent", review, read_all, |stage| {
            send(stage);
            leave(stage);
        }),
        screen("review-sent-pull", review, read_all, |stage| {
            send(stage);
            leave(stage);
            pick_tab(stage, PULL);
        }),
        screen("review-file", review, Demo::new, |stage| open_file(stage, STORE)),
        screen("review-write", review, Demo::new, |stage| {
            open_file(stage, STORE);
            let line = first_line(stage) + 2;
            stage.hover(("line", line));
            stage.click(("write", line));
            stage.write("Why keep this line?");
        }),
        screen("review-written", review, Demo::new, |stage| {
            open_file(stage, STORE);
            let line = first_line(stage) + 2;
            stage.hover(("line", line));
            stage.click(("write", line));
            stage.write("Why keep this line?");
            stage.press("ctrl-enter");
            stage.wait(PAUSE);
            pick_tab(stage, 1);
        }),
        screen("review-large", review, large, |stage| {
            open_file(stage, LONG);
            stage.scroll("diff", 400.);
        }),
        screen("review-no-diff", mine, no_diff, |stage| pick_tab(stage, FILES)),
        screen("review-again", review, read_all, |stage| {
            stage.click("review-more");
            stage.click(menu_item(2));
            stage.wait(PAUSE);
        }),
        screen("review-menu", review, Demo::new, |stage| stage.click("review-more")),
        screen("review-join", review, Demo::new, |stage| {
            pick_tab(stage, PULL);
            stage.click("join");
        }),
        screen("review-joined", || Page::Thread("th_bug".into()), joined, |stage| stage.click(subject(1))),
        screen("review-talk", review, Demo::new, |stage| {
            stage.click("ask-claude");
            stage.wait(PAUSE);
        }),
        screen("review-wide", review, Demo::new, |stage| {
            stage.in_window(|window, cx| window.dispatch_action(Box::new(ToggleThread), cx));
            stage.wait(PAUSE);
        }),
        screen("review-mine", mine, Demo::new, |stage| stage.wait(PAUSE)),
        screen("review-merge", approved_page, approved, |stage| stage.wait(PAUSE)),
        screen("review-merges", approved_page, approved, |stage| {
            stage.click("merge");
            stage.wait(PAUSE);
        }),
        screen("review-merge-failed", approved_page, no_merge, |stage| {
            stage.click("merge");
            leave(stage);
        }),
        screen("review-merged", approved_page, approved, |stage| {
            stage.click("merge");
            leave(stage);
        }),
        screen("review-commits", approved_page, approved, |stage| {
            stage.wait(LOAD);
            stage.scroll("pull-about", 900.);
        }),
        screen("review-commits-merged", approved_page, approved, |stage| {
            stage.click("merge");
            leave(stage);
            stage.scroll("pull-about", 900.);
        }),
        screen("review-commits-failed", approved_page, no_commits, |stage| {
            stage.wait(LOAD);
            stage.scroll("pull-about", 900.);
        }),
        screen("review-talks", mine, Demo::new, |stage| stage.scroll("pull-about", 900.)),
        screen("review-answer", mine, Demo::new, |stage| {
            stage.scroll("pull-about", 900.);
            stage.click(("talk-answer", 1usize));
            stage.write("The model takes 8,000 tokens. 1,800 characters make fewer than 600.");
        }),
        screen("review-answer-refused", mine, answer_fails, |stage| {
            stage.scroll("pull-about", 900.);
            stage.click(("talk-answer", 1usize));
            stage.write("The model takes 8,000 tokens.");
            stage.press("ctrl-enter");
            stage.wait(LOAD);
        }),
        screen("review-talks-failed", mine, no_talks, |stage| stage.scroll("pull-about", 900.)),
    ]
}

/// The places of the tabs.
const PULL: usize = 0;
const FILES: usize = 2;
pub(super) const MAP: usize = 3;

fn subject(index: u64) -> ElementId {
    ElementId::NamedInteger("subject".into(), index)
}

fn menu_item(index: usize) -> ElementId {
    ("review-menu", index).into()
}

pub(super) fn pick_tab(stage: &mut Stage, tab: usize) {
    stage.click(("pull-tabs", tab));
    stage.wait(PAUSE);
}

/// One of the three steps of the review.
fn pick_step(stage: &mut Stage, step: usize) {
    if stage.find("round-track").is_none() {
        pick_tab(stage, 1);
    }
    stage.click(("round-track", step));
    stage.wait(PAUSE);
}

fn send(stage: &mut Stage) {
    stage.click("check-review");
    stage.click("send-review");
    stage.wait(PAUSE);
}

/// The review or the merge leaves, and the forge answers.
fn leave(stage: &mut Stage) {
    stage.wait(Duration::from_secs(6));
    stage.wait(Duration::from_secs(1));
}

/// Scrolls the list of the pull request until the middle of the element is in the list, where a click reaches it.
pub fn bring(stage: &mut Stage, id: &'static str) {
    for _ in 0..20 {
        let list = stage.find("diff").map(|list| list.bounds());
        let found = stage.find(id).filter(|found| found.visible());
        if found.zip(list).is_some_and(|(found, list)| list.contains(&found.bounds().center())) {
            return;
        }
        stage.scroll("diff", 3.);
    }
}

/// The first line of the diff on the screen.
fn first_line(stage: &mut Stage) -> usize {
    (1..80usize).find(|row| stage.find(("line", *row)).is_some_and(|found| found.visible())).unwrap_or(1)
}

/// Opens a file of the tree.
fn open_file(stage: &mut Stage, at: usize) {
    pick_tab(stage, FILES);
    stage.click(("tree", at));
    stage.wait(PAUSE);
}

pub(super) fn command(stage: &mut Stage, command: Command) {
    stage.update(|cx| cx.command(command));
    stage.wait(PAUSE);
}

/// The user kept each comment of Claude, except one that stays here.
fn read_all() -> Demo {
    let mut demo = Demo::new();
    for id in ["rm_text", "rm_commit", "rm_index", "rm_test"] {
        message(id, &mut demo, |message| message.kept = true);
    }
    message("rm_cut", &mut demo, |message| message.state = MessageState::Discarded);
    demo
}

/// Claude read it and has nothing to say.
fn silent() -> Demo {
    let mut demo = Demo::new();
    for id in ["rm_text", "rm_commit", "rm_index", "rm_test", "rm_cut"] {
        demo.put(Change::MessageGone("pr_7".into(), id.into()));
    }
    if let Some(mut pull) = pull(&mut demo, "pr_7") {
        pull.review.verdict = Verdict::Approve;
        pull.review.general = String::new();
        if let Some(end) = &mut pull.review.conclusion {
            (end.verdict, end.reason) = (Verdict::Approve, "The split keeps each word, and the tests pass.".into());
        }
        demo.put(Change::Pull(Box::new(pull)));
    }
    demo
}

fn draft() -> Demo {
    let mut demo = Demo::new();
    if let Some(pull) = pull(&mut demo, "pr_12") {
        demo.put(Change::Pull(Box::new(Pull { draft: true, ..pull })));
    }
    demo
}

/// A pull request of the user that waits only for its merge.
fn approved() -> Demo {
    let mut demo = Demo::new();
    if let Some(pull) = pull(&mut demo, "pr_4") {
        let one = |login: &str, hours: i64| Reviewer {
            login: login.into(),
            state: ReviewerState::Approved,
            at: Some(Timestamp(demo::NOW.0 - hours * 3_600_000)),
            old: false,
        };
        let check = |name: &str| Check {
            name: name.into(),
            state: CheckState::Success,
            detail: String::new(),
            url: format!("https://ci.atelier.test/{name}"),
        };
        demo.put(Change::Pull(Box::new(Pull {
            id: "pr_approved".into(),
            number: 33,
            title: "feat(tables): keep the order of the columns".into(),
            remarks: 0,
            conflict: false,
            reviewers: vec![one("camille", 2), one("sacha", 5)],
            checks: Some(Checks {
                state: Some(CheckState::Success),
                all: ["lint", "tests", "image"].map(check).to_vec(),
            }),
            ..pull
        })));
    }
    demo
}

fn no_merge() -> Demo {
    let mut demo = approved();
    demo.twist.end_fails = Some("Your token cannot merge on this repo. Give it the write right, then retry.".into());
    demo
}

fn no_commits() -> Demo {
    let mut demo = approved();
    demo.twist.no_commits = Some(Refusal::new(RefusalCode::Offline, "The server does not answer"));
    demo
}

pub(super) fn pull(demo: &mut Demo, id: &str) -> Option<Pull> {
    pulls(demo).into_iter().find(|pull| pull.id.as_str() == id)
}

/// The forge is connected and has no pull request for the user.
fn nothing() -> Demo {
    let mut demo = Demo::new();
    for pull in pulls(&mut demo) {
        demo.put(Change::PullGone(pull.id));
    }
    demo
}

fn no_token() -> Demo {
    let mut demo = nothing();
    if let Some(mut settings) = snapshot(&mut demo).map(|snapshot| snapshot.settings) {
        settings.forge.has_token = false;
        demo.put(Change::Settings(settings.into()));
    }
    demo
}

/// More pull requests and repositories than the page can hold.
fn many() -> Demo {
    let mut demo = Demo::new();
    let known = pulls(&mut demo);
    for index in 0..240_u32 {
        let Some(pull) = known.get(index as usize % known.len()) else { break };
        let repo = format!("{}-{}", pull.slug, index % 9);
        let number = 100 + index;
        let title = format!("{} in the part that reads the pages of the space {index}", pull.title);
        demo.put(Change::Pull(Box::new(Pull {
            id: format!("many_{index}").into(),
            slug: repo,
            number,
            title,
            ..pull.clone()
        })));
    }
    demo
}

pub(super) fn snapshot(demo: &mut Demo) -> Option<Snapshot> {
    let query = wire::ToEngine::Query { id: RequestId::new(), query: Query::Snapshot };
    match demo.handle(query).pop() {
        Some(wire::FromEngine::Reply { result: Ok(Reply::Snapshot(snapshot)), .. }) => Some(*snapshot),
        _ => None,
    }
}

fn pulls(demo: &mut Demo) -> Vec<Pull> {
    snapshot(demo).map(|snapshot| snapshot.pulls).unwrap_or_default()
}

fn refused() -> Demo {
    let mut demo = read_all();
    demo.twist.send_fails = Some("Gitea returns 403: your token cannot write reviews.".into());
    demo
}

fn offline() -> Demo {
    let mut demo = Demo::new();
    demo.twist.offline = Some(Timestamp(demo::NOW.0 - 5 * 60_000));
    demo
}

fn bad_link() -> Demo {
    let mut demo = Demo::new();
    demo.twist.link_fails = Some(Refusal::new(RefusalCode::NotFound, "404: the pull request does not exist"));
    demo
}

fn asked(kind: DecisionKind) -> Demo {
    let mut demo = Demo::new();
    demo.put(Change::Decision(Decision {
        id: "dec_review".into(),
        workspace: "ws_support".into(),
        thread: None,
        turn: None,
        kind,
        created_at: demo::NOW,
        answer: None,
        answered_at: None,
        expired: false,
        before: Vec::new(),
        next: None,
    }));
    demo
}

/// Claude asks to remove one of its points, after the user explains the code.
fn withdraw() -> Demo {
    let mut demo = Demo::new();
    demo.put(Change::Decision(Decision {
        id: "dec_withdraw".into(),
        workspace: "ws_support".into(),
        thread: Some("th_review".into()),
        turn: None,
        kind: DecisionKind::Withdraw {
            pull: "pr_7".into(),
            point: "rm_cut".into(),
            title: "The excerpt stops at 280 characters".into(),
            reason: "The node cuts the text at 280 characters too, so this cut changes nothing.".into(),
        },
        created_at: demo::NOW,
        answer: None,
        answered_at: None,
        expired: false,
        before: Vec::new(),
        next: None,
    }));
    demo
}

/// Claude asks to put its new text in a point that the user changed.
fn rewrite() -> Demo {
    let mut demo = Demo::new();
    demo.put(Change::Decision(Decision {
        id: "dec_rewrite".into(),
        workspace: "ws_support".into(),
        thread: Some("th_review".into()),
        turn: None,
        kind: DecisionKind::Rewrite {
            pull: "pr_7".into(),
            point: "rm_commit".into(),
            kind: MessageKind::Suggestion,
            title: "Say what a power cut loses".into(),
            text: "A power cut loses the pages of the last second, with no error. Say it in the docstring.".into(),
            reason: "You said that only the last second is at risk.".into(),
        },
        created_at: demo::NOW,
        answer: None,
        answered_at: None,
        expired: false,
        before: Vec::new(),
        next: None,
    }));
    demo
}

fn arrived() -> Demo {
    asked(DecisionKind::PullArrived { pull: "pr_12".into() })
}

fn ready() -> Demo {
    asked(DecisionKind::MessagesReady { pull: "pr_7".into(), count: 4 })
}

fn no_diff() -> Demo {
    let mut demo = Demo::new();
    demo.twist.no_diff = Some(Refusal::new(RefusalCode::Failed, "Gitea has not answered for 30 seconds."));
    demo
}

fn no_talks() -> Demo {
    let mut demo = Demo::new();
    demo.twist.no_talks = Some(Refusal::new(RefusalCode::Failed, "Gitea has not answered for 30 seconds."));
    demo
}

fn answer_fails() -> Demo {
    let mut demo = Demo::new();
    demo.twist.answer_fails = Some(Refusal::new(RefusalCode::Failed, "Gitea rejects the text: the line changed."));
    demo
}

fn joined() -> Demo {
    let mut demo = Demo::new();
    let joined = Command::JoinReview { pull: "pr_7".into(), thread: "th_bug".into() };
    demo.handle(wire::ToEngine::Command { id: CommandId::new(), command: joined });
    demo
}

fn message(id: &str, demo: &mut Demo, change: impl FnOnce(&mut ReviewMessage)) {
    let query = wire::ToEngine::Query { id: RequestId::new(), query: Query::Review { pull: "pr_7".into() } };
    let Some(wire::FromEngine::Reply { result: Ok(Reply::Review(page)), .. }) = demo.handle(query).pop() else {
        return;
    };
    if let Some(mut message) = page.messages.into_iter().find(|message| message.id.as_str() == id) {
        change(&mut message);
        demo.put(Change::Message(message));
    }
}

fn lost() -> Demo {
    let mut demo = Demo::new();
    message("rm_commit", &mut demo, |message| message.state = MessageState::Lost);
    demo
}

/// 300 files, and one of 10 000 lines at the top of the tree.
pub fn large() -> Demo {
    let mut demo = Demo::new();
    let mut diff = large_diff(300, 34);
    diff.extend(large_diff(1, 10_000).into_iter().map(|file| FileDiff { path: "bench/pages.ts".into(), ..file }));
    demo.twist.map = Some(super::map::large_map(&diff));
    demo.twist.diff = Some(diff);
    demo
}

pub fn large_diff(files: usize, lines: u32) -> Vec<FileDiff> {
    let text = |line: u32| match line % 5 {
        0 => format!("export async function read{line}(client: Client, table: string): Promise<Page[]> {{"),
        1 => format!("  const rows = await client.query(`select id, text from ${{table}}`, [{line}]); // ordered"),
        2 => "  return rows.map((row) => ({ id: row.id, text: row.text ?? '' }));".to_string(),
        3 => "}".to_string(),
        _ => String::new(),
    };
    let file = |index: usize| {
        let (mut old, mut new) = (10, 10);
        let lines = (0..lines).map(|line| {
            let (was, is) = (line % 7 != 3, line % 7 != 5);
            let drawn = DiffLine { old: was.then_some(old), new: is.then_some(new), text: text(line) };
            old += u32::from(was);
            new += u32::from(is);
            drawn
        });
        let lines: Vec<_> = lines.collect();
        let folder = ["src/pages", "src/search", "src/store", "tests", "docs"][index % 5];
        FileDiff {
            path: format!("{folder}/part{index}.{}", if folder == "docs" { "md" } else { "ts" }),
            old_path: None,
            status: FileStatus::Modified,
            added: lines.iter().filter(|line| line.old.is_none()).count() as u32,
            removed: lines.iter().filter(|line| line.new.is_none()).count() as u32,
            hunks: vec![Hunk { old_start: 10, new_start: 10, context: "class Reader".into(), lines }],
            binary: false,
            cut: false,
        }
    };
    (0..files).map(file).collect()
}
