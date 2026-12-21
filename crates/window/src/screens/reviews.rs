//! The states of the reviews: the list, the messages, the sends and the map.

use super::{Page, Screen};
use crate::{client::Ask as _, go::ToggleThread};
use demo::Demo;
use protocol::*;
use stage::Stage;
use std::time::Duration;
use ui::prelude::ElementId;

pub(super) const PAUSE: Duration = Duration::from_millis(60);
const LOAD: Duration = Duration::from_millis(400);

fn review() -> Page {
    Page::Review("pr_7".into())
}

/// The pull request of the user, before its review.
fn mine() -> Page {
    Page::Review("pr_4".into())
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
        screen("reviews-nothing", || Page::Reviews, Demo::new, |stage| stage.write("invoice")),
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
        screen("review-file", review, Demo::new, |stage| {
            open_files(stage);
            pick(stage, 3);
        }),
        screen("review-edit", review, Demo::new, |stage| {
            open_drafts(stage);
            command(
                stage,
                Command::EditMessage {
                    message: "rm_text".into(),
                    text: Some("The PR deletes this key. The node still reads it.".into()),
                    kind: None,
                },
            );
            bring(stage, "kind-rm_text");
            stage.click("kind-rm_text");
        }),
        screen("review-check", review, Demo::new, |stage| {
            open_drafts(stage);
            command(stage, Command::Discard { message: "rm_cut".into() });
            stage.click("check-review");
        }),
        screen("review-held", review, Demo::new, |stage| {
            open_drafts(stage);
            stage.click("check-review");
            stage.click("send-review");
        }),
        screen("review-failed", review, refused, |stage| {
            open_drafts(stage);
            stage.click("check-review");
            stage.click("send-review");
            stage.wait(Duration::from_secs(6));
            stage.wait(Duration::from_secs(1));
        }),
        screen("review-sent", review, Demo::new, |stage| {
            open_drafts(stage);
            command(stage, Command::Discard { message: "rm_cut".into() });
            stage.click("check-review");
            stage.click("send-review");
            stage.wait(Duration::from_secs(6));
            stage.wait(Duration::from_secs(1));
        }),
        screen("review-lost", review, lost, |stage| {
            open_drafts(stage);
            // The lines that left the pull request close the list.
            for _ in 0..4 {
                stage.scroll("diff", 1000.);
            }
            stage.click("line-rm_commit");
        }),
        screen("review-write", review, Demo::new, |stage| {
            open_files(stage);
            pick(stage, 3);
            let line = first_line(stage) + 2;
            stage.hover(("line", line));
            stage.click(("write", line));
            stage.write("Why keep this line?");
        }),
        screen("review-comments", review, Demo::new, open_comments),
        screen("review-comments-mine", mine, Demo::new, |stage| {
            see_diff(stage);
            open_comments(stage);
        }),
        screen("review-join", review, Demo::new, |stage| stage.click("join")),
        screen("review-joined", || Page::Thread("th_bug".into()), joined, |stage| stage.click(subject(1))),
        screen("review-mine", mine, Demo::new, |stage| stage.wait(PAUSE)),
        screen("review-talks", mine, Demo::new, |stage| stage.scroll("overview", 900.)),
        screen("review-answer", mine, Demo::new, |stage| {
            stage.scroll("overview", 900.);
            stage.click(("talk-answer", 1usize));
            stage.write("The model takes 8,000 tokens. 1,800 characters make fewer than 600.");
        }),
        screen("review-answer-refused", mine, answer_fails, |stage| {
            stage.scroll("overview", 900.);
            stage.click(("talk-answer", 1usize));
            stage.write("The model takes 8,000 tokens.");
            stage.press("ctrl-enter");
            stage.wait(LOAD);
        }),
        screen("review-talks-failed", mine, no_talks, |stage| stage.scroll("overview", 900.)),
        screen("review-no-diff", mine, no_diff, see_diff),
        screen("review-map", review, Demo::new, open_map),
        screen("review-info", review, Demo::new, |stage| stage.wait(PAUSE)),
        screen("review-withdraw", review, withdraw, |stage| stage.wait(PAUSE)),
        screen("review-rewrite", review, rewrite, |stage| stage.wait(PAUSE)),
        screen("review-wide", review, Demo::new, |stage| {
            stage.in_window(|window, cx| window.dispatch_action(Box::new(ToggleThread), cx));
            stage.wait(PAUSE);
        }),
        screen("review-hotfix", || Page::Review("pr_31".into()), Demo::new, |stage| stage.wait(PAUSE)),
        screen("review-map-before", review, Demo::new, |stage| {
            open_map(stage);
            stage.click(("map-version", 0usize));
        }),
        screen("review-map-link", review, Demo::new, |stage| {
            open_map(stage);
            stage.click(("point", 1usize));
        }),
        screen("review-map-large", review, large, open_map),
        screen("review-map-empty", review, no_map, open_map),
        screen("review-large", review, large, |stage| {
            open_files(stage);
            pick(stage, 3);
            stage.scroll("diff", 400.);
        }),
    ]
}

fn subject(index: u64) -> ElementId {
    ElementId::NamedInteger("subject".into(), index)
}

fn pick(stage: &mut Stage, row: usize) {
    stage.click(("tree", row));
    stage.wait(PAUSE);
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

/// The panel of a review opens on the information.
fn open_files(stage: &mut Stage) {
    stage.click(ElementId::NamedInteger("pull-view".into(), 1));
    stage.wait(PAUSE);
}

fn open_comments(stage: &mut Stage) {
    stage.click(ElementId::NamedInteger("pull-view".into(), 2));
    stage.wait(PAUSE);
}

/// The drafts of the review, without what people wrote on the forge.
fn open_drafts(stage: &mut Stage) {
    open_comments(stage);
    stage.click(ElementId::NamedInteger("comments-filter".into(), 1));
    stage.wait(PAUSE);
}

fn open_map(stage: &mut Stage) {
    stage.click(ElementId::NamedInteger("pull-view".into(), 3));
    stage.wait(PAUSE);
}

fn see_diff(stage: &mut Stage) {
    stage.click("see-diff");
    stage.wait(PAUSE);
}

pub(super) fn command(stage: &mut Stage, command: Command) {
    stage.update(|cx| cx.command(command));
    stage.wait(PAUSE);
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
    let mut demo = Demo::new();
    demo.twist.send_fails = Some("The forge returns 403: your token cannot write reviews.".into());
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
    demo.twist.no_diff = Some(Refusal::new(RefusalCode::Failed, "The forge has not answered for 30 seconds."));
    demo
}

fn no_talks() -> Demo {
    let mut demo = Demo::new();
    demo.twist.no_talks = Some(Refusal::new(RefusalCode::Failed, "The forge has not answered for 30 seconds."));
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

fn no_map() -> Demo {
    let mut demo = Demo::new();
    demo.twist.map = Some(ArchMap::default());
    demo
}

/// 300 files and 10 000 lines.
pub fn large() -> Demo {
    let mut demo = Demo::new();
    let diff = large_diff(300, 34);
    demo.twist.map = Some(large_map(&diff));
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

/// The map that the engine gives for many files: some new links, many that were there.
fn large_map(diff: &[FileDiff]) -> ArchMap {
    let source: Vec<_> = diff.iter().filter(|file| file.path.starts_with("src/")).collect();
    let module = |(index, file): (usize, &&FileDiff)| Module {
        id: file.path.clone(),
        label: file.path.trim_start_matches("src/").trim_end_matches(".ts").into(),
        files: 1,
        lines_before: 200,
        lines_after: 200,
        added: (index as u32 * 37) % 240 + 1,
        removed: (index as u32 * 23) % 90,
        change: if index % 11 == 4 { Change3::Added } else { Change3::Changed },
    };
    let modules: Vec<_> = source.iter().enumerate().map(module).collect();
    let link = |index: usize| {
        let (from, to) =
            (&modules[(index * 7) % modules.len()], &modules[(index * 13 + index / 5 + 1) % modules.len()]);
        let change = if index.is_multiple_of(30) { Change3::Added } else { Change3::Same };
        let text = format!("import {{ read }} from '{}'", to.id);
        let line = Anchor { path: from.id.clone(), side: DiffSide::New, line: 11, text };
        Link { from: from.id.clone(), to: to.id.clone(), change, line: Some(line) }
    };
    let links: Vec<_> = (0..500).map(link).filter(|link| link.from != link.to).collect();
    let name = |id: &str| modules.iter().find(|one| one.id == id).map(|one| one.label.clone()).unwrap_or_default();
    let point = |link: &Link| Point {
        kind: PointKind::NewLink { from: link.from.clone(), to: link.to.clone(), against: false },
        subject: format!("{} → {}", name(&link.from), name(&link.to)),
        anchor: link.line.clone(),
        risk: 35,
        message: None,
    };
    let points = links.iter().filter(|link| link.change == Change3::Added).map(point).collect();
    ArchMap { points, links, modules, unread: vec!["Ruby".into()], ..Default::default() }
}
