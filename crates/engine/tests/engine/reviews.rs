//! A pull request from its arrival to the messages on the forge.

use crate::{
    app::{App, Window},
    remote::{Remote, SLUG},
};
use fake_claude::{Scenario, Turn as Plays};
use fake_gitea::{Effect, Fault, RemarkSpec};
use protocol::*;
use serde_json::json;

const BEFORE: (&str, &str) = ("src/total.ts", "export const total = (a: number, b: number) => a + b;\n");
const AFTER: (&str, &str) = (
    "src/total.ts",
    "export const total = (a: number, b: number) => a + b;\nexport const half = (a: number) => a / 0;\n",
);
const MOVED: (&str, &str) = (
    "src/total.ts",
    "// The sums of the basket.\nexport const total = (a: number, b: number) => a + b;\nexport const half = (a: number) => a / 0;\n",
);
const LINE: &str = "export const half = (a: number) => a / 0;";

/// The first words of the message that starts a pass.
const PASS: &str = "Review the pull request";

fn point(line: u32, text: &str) -> serde_json::Value {
    json!({ "path": "src/total.ts", "line": line, "line_text": LINE, "kind": "blocking", "title": "Division",
            "text": text,
            "proof": { "path": "src/total.ts", "line": line, "text": LINE, "proven": "checked",
                       "ran": "half(2) gives Infinity" } })
}

fn finish() -> serde_json::Value {
    json!({ "verdict": "request_changes", "general": "`half` divides by zero.", "reason": "1 blocking point, checked",
            "holds": ["`total` adds the two values"], "not_run": [] })
}

/// Claude writes two points, then ends the pass with its verdict.
fn review() -> Scenario {
    Scenario::new().turn(
        Plays::on(PASS)
            .mcp("app", "add_point", point(2, "This divides by zero."))
            .mcp("app", "add_point", point(2, "Add a test of this function."))
            .mcp("app", "finish_review", finish())
            .say("Two points."),
    )
}

/// The copies where Claude ran code during a pass.
fn copies(app: &App) -> usize {
    let Ok(repos) = std::fs::read_dir(app.state().join("copies")) else { return 0 };
    repos.flatten().filter_map(|repo| std::fs::read_dir(repo.path()).ok()).map(Iterator::count).sum()
}

struct Desk {
    app: App,
    remote: Remote,
    window: Window,
    workspace: WorkspaceId,
    pull: PullId,
}

fn launch(pull: &PullId, workspace: &WorkspaceId) -> ReviewLaunch {
    ReviewLaunch {
        pull: pull.clone(),
        workspace: workspace.clone(),
        intent: "Each function gives a number".into(),
        focus: String::new(),
        repos: Vec::new(),
        fresh: false,
    }
}

impl Desk {
    /// The clone is in the workspace and the pull request is in Reviews.
    fn new(scenario: Scenario, hold_secs: u32) -> Self {
        Self::with(scenario, hold_secs, true)
    }

    /// The clone is in a folder where the app looks for repositories, and the workspace does not hold it.
    fn without_clone(scenario: Scenario) -> Self {
        Self::with(scenario, 1, false)
    }

    fn with(scenario: Scenario, hold_secs: u32, open: bool) -> Self {
        let app = App::new(scenario);
        let remote = Remote::new(&app, &[BEFORE]);
        let mut window = app.window();
        let workspace = if open {
            window.workspace("Work", &[&remote.clone])
        } else {
            let roots = vec![app.path("repos")];
            window.command(Command::CreateWorkspace { name: "Work".into(), roots }).unwrap();
            window.until("the workspace", |w| w.replica.workspaces.values().next().map(|w| w.id.clone()))
        };
        remote.connect(&mut window, hold_secs);
        remote.pull(&app, 7, "feat: add the half", &[AFTER]);
        window.until("the first read of the forge", |_| app.state().join("pulls/polled").exists().then_some(()));
        remote.poll(&mut window);
        let pull = window.until("the pull request", |w| w.replica.pulls.values().next().map(|pull| pull.id.clone()));
        Self { app, remote, window, workspace, pull }
    }

    fn pull(&self) -> &Pull {
        &self.window.replica.pulls[&self.pull]
    }

    fn launch(&mut self) -> ThreadId {
        self.window.command(Command::LaunchReview(launch(&self.pull, &self.workspace))).unwrap();
        let id = self.pull.clone();
        self.window.until("the end of the review", |window| {
            (window.replica.pulls[&id].review.stage == ReviewStage::Ready).then_some(())
        });
        self.pull().review.thread.clone().unwrap()
    }

    /// Reads the review like a window that opens it.
    fn read(&mut self) {
        let Reply::Review(page) = self.window.ask(Query::Review { pull: self.pull.clone() }).unwrap() else { panic!() };
        self.window.replica.load_review(page);
    }

    fn message(&self, text: &str) -> ReviewMessage {
        let found = self.window.replica.messages.values().find(|message| message.text == text);
        found.unwrap_or_else(|| panic!("no message {text:?} in {:#?}", self.window.replica.messages)).clone()
    }

    fn wait(&mut self, message: &MessageId, what: &str, is: impl Fn(&MessageState) -> bool) {
        self.window.until(what, |window| is(&window.replica.messages[message].state).then_some(()));
    }

    fn send(&mut self, messages: &[&MessageId], whole: bool) -> Result<(), Refusal> {
        let messages = messages.iter().map(|id| (*id).clone()).collect();
        self.window.command(Command::SendMessages { pull: self.pull.clone(), messages, whole })
    }
}

fn is_sent(state: &MessageState) -> bool {
    matches!(state, MessageState::Sent { .. })
}

#[test]
fn a_new_pull_request_waits_for_a_decision() {
    let mut desk = Desk::new(review(), 1);
    let arrived = desk.window.until("the notice", |window| {
        let is_notice = |d: &&Decision| matches!(d.kind, DecisionKind::PullArrived { .. });
        window.replica.decisions.values().find(is_notice).cloned()
    });
    assert_eq!(arrived.workspace, desk.workspace);
    let pull = desk.pull();
    assert_eq!((pull.slug.as_str(), pull.number, pull.requested, pull.mine), (SLUG, 7, true, false));
    assert_eq!(pull.repo, Some(desk.window.repo("app")), "the clone of the workspace is the one of the forge");
    assert_eq!(pull.review.stage, ReviewStage::New, "nothing starts without a click");
    assert_eq!(desk.app.claude.starts().len(), 0);

    let Reply::Diff(files) = desk.window.ask(Query::PullDiff { pull: desk.pull.clone() }).unwrap() else { panic!() };
    assert_eq!((files[0].path.as_str(), files[0].added, files[0].removed), ("src/total.ts", 1, 0));
    let Reply::Map(map) = desk.window.ask(Query::PullMap { pull: desk.pull.clone() }).unwrap() else { panic!() };
    assert_eq!(map.modules.iter().filter(|module| module.added > 0).count(), 1, "{map:#?}");
}

#[test]
fn a_pull_request_finds_its_clone_on_the_disk_and_the_workspace_does_not_change() {
    let mut desk = Desk::without_clone(review());
    assert_eq!(desk.pull().repo, None);
    let Reply::Map(map) = desk.window.ask(Query::PullMap { pull: desk.pull.clone() }).unwrap() else { panic!() };
    assert_eq!(map.modules.iter().filter(|module| module.added > 0).count(), 1, "{map:#?}");
    let pull = desk.pull.clone();
    let repo = desk.window.until("the clone", |window| window.replica.pulls[&pull].repo.clone());
    assert!(desk.window.replica.workspaces[&desk.workspace].repos.is_empty());

    let thread = desk.launch();
    assert!(desk.window.replica.threads[&thread].repos().any(|known| known == &repo), "Claude reads the clone");
    assert!(desk.pull().review.conclusion.is_some());

    let cwd = desk.window.replica.threads[&thread].cwd.clone().unwrap();
    let worktrees = std::fs::canonicalize(desk.app.state()).unwrap().join("worktrees");
    assert!(std::fs::canonicalize(&cwd).unwrap().starts_with(&worktrees), "Claude reads a worktree: {cwd:?}");
    assert_eq!(desk.app.git(&cwd, &["rev-parse", "HEAD"]), desk.pull().head.sha, "at the head of the pull request");
    let clone = desk.window.replica.repos[&repo].path.clone();
    assert!(!desk.app.git(&clone, &["branch", "--show-current"]).is_empty(), "the clone keeps its branch");
}

#[test]
fn a_review_without_a_clone_says_so_and_waits_for_a_new_launch() {
    let mut desk = Desk::without_clone(review());
    std::fs::remove_dir_all(desk.app.path("repos")).unwrap();
    let refusal = desk.window.ask(Query::PullMap { pull: desk.pull.clone() }).unwrap_err();
    assert_eq!(refusal.code, RefusalCode::NoClone);
    desk.window.command(Command::LaunchReview(launch(&desk.pull, &desk.workspace))).unwrap();
    let pull = desk.pull.clone();
    desk.window.until("the end of the review", |window| {
        (window.replica.pulls[&pull].review.stage == ReviewStage::New).then_some(())
    });
    assert_eq!(desk.app.claude.starts().len(), 0);
}

#[test]
fn a_review_whose_clone_is_gone_names_the_clone_and_not_its_old_worktree() {
    let mut desk = Desk::without_clone(review());
    let thread = desk.launch();
    let cwd = desk.window.replica.threads[&thread].cwd.clone().unwrap();
    std::fs::remove_dir_all(desk.app.path("repos")).unwrap();
    std::fs::remove_dir_all(&cwd).unwrap();
    desk.window.show(&thread);
    let turn = desk.window.send(&thread, "And the tests?");
    let TurnState::Failed { reason } = desk.window.end(&thread, &turn).state else { panic!("the message left") };
    assert!(reason.contains("of the clone does not exist") && !reason.contains("worktrees"), "{reason}");
}

#[test]
fn a_pass_proposes_a_verdict_and_the_user_sends_one_message_then_the_others() {
    let mut desk = Desk::new(review(), 1);
    let thread = desk.launch();
    assert_eq!(desk.window.replica.threads[&thread].kind, ThreadKind::Review { pull: desk.pull.clone() });
    let review = &desk.pull().review;
    let conclusion = review.conclusion.clone().expect("the end of the pass");
    assert_eq!((conclusion.verdict, review.verdict), (Verdict::RequestChanges, Verdict::RequestChanges));
    assert_eq!((review.general.as_str(), conclusion.holds.len()), ("`half` divides by zero.", 1));
    let proof = desk.message("This divides by zero.").proof.unwrap();
    assert_eq!((proof.proven, proof.ran.as_str()), (Proven::Checked, "half(2) gives Infinity"));
    assert_eq!(desk.remote.reviews(7), [], "nothing leaves without a click");

    let asked = desk.app.claude.received().iter().map(ToString::to_string).find(|text| text.contains(PASS));
    let asked = asked.expect("the message of the pass");
    for part in ["Each function gives a number", "src/total.ts", "/copies/"] {
        assert!(asked.contains(part), "{part}\n{asked}");
    }
    crate::app::until("the copy goes at the end of the pass", || (copies(&desk.app) == 0).then_some(()));

    let first = desk.message("This divides by zero.");
    let text = Some("`half` divides by zero for each value.".to_string());
    desk.window.command(Command::EditMessage { message: first.id.clone(), text, kind: None }).unwrap();
    desk.send(&[&first.id], false).unwrap();
    desk.wait(&first.id, "the first message on the forge", is_sent);
    let sent = desk.remote.reviews(7);
    assert_eq!(sent.len(), 1);
    assert_eq!((sent[0].0.as_str(), sent[0].2.len()), ("COMMENT", 1));
    assert!(sent[0].2[0].contains("`half` divides by zero for each value."), "{sent:?}");

    let pull = desk.pull.clone();
    let (general, verdict) = (Some("One function is wrong.".to_string()), Some(Verdict::RequestChanges));
    desk.window.command(Command::EditReview { pull, general, verdict }).unwrap();
    desk.send(&[], true).unwrap();
    let second = desk.message("Add a test of this function.");
    desk.wait(&second.id, "the other messages on the forge", is_sent);
    let sent = desk.remote.reviews(7);
    assert_eq!(sent.len(), 2);
    assert_eq!(
        (sent[1].0.as_str(), sent[1].1.as_str(), sent[1].2.len()),
        ("REQUEST_CHANGES", "One function is wrong.", 1)
    );
    let stage = |w: &Window| w.replica.pulls.values().next().map(|pull| pull.review.stage);
    desk.window.until("the end", |window| (stage(window) == Some(ReviewStage::Sent)).then_some(()));
}

#[test]
fn a_cancel_keeps_the_messages() {
    let mut desk = Desk::new(review(), 30);
    desk.launch();
    desk.send(&[], true).unwrap();
    let message = desk.message("This divides by zero.");
    assert!(matches!(message.state, MessageState::Held { .. }), "{message:?}");
    desk.window.command(Command::CancelSend { pull: desk.pull.clone() }).unwrap();
    assert_eq!(desk.message("This divides by zero.").state, MessageState::Draft);
    assert_eq!(desk.remote.reviews(7), []);
    let again = desk.window.command(Command::CancelSend { pull: desk.pull.clone() });
    assert_eq!(again.unwrap_err().code, RefusalCode::Expired);
}

#[test]
fn a_crash_after_the_send_does_not_send_twice() {
    let mut desk = Desk::new(review(), 0);
    desk.launch();
    desk.remote.gitea.fail(Fault::new("POST", "/reviews", Effect::Lost));
    desk.send(&[], true).unwrap();
    crate::app::until("the review on the forge", || (!desk.remote.reviews(7).is_empty()).then_some(()));
    desk.app.kill();
    desk.app.start();
    desk.window = desk.app.window();
    desk.read();
    let message = desk.message("This divides by zero.").id;
    desk.wait(&message, "the state after the crash", is_sent);
    assert_eq!(desk.remote.reviews(7).len(), 1, "{:?}", desk.remote.reviews(7));
}

#[test]
fn a_joined_review_gives_its_messages_to_the_thread_that_corrects() {
    let mut desk = Desk::new(
        Scenario::new()
            .turn(Plays::on(PASS).mcp("app", "add_point", point(2, "This divides by zero.")))
            .turn(Plays::on("This divides by zero.").edit_file("src/total.ts", "a + b", "b + a").say("Corrected.")),
        1,
    );
    desk.launch();
    let repo = Subject::Repo { repo: desk.window.repo("app") };
    let thread = desk.window.thread(&desk.workspace, vec![repo]);
    desk.window.command(Command::JoinReview { pull: desk.pull.clone(), thread: thread.clone() }).unwrap();
    assert_eq!(desk.pull().review.joined, Some(thread.clone()));
    let subject = Subject::Pull { pull: desk.pull.clone() };
    assert!(desk.window.replica.threads[&thread].subjects.contains(&subject));

    let message = desk.message("This divides by zero.").id;
    desk.window.command(Command::Fix { message: message.clone(), thread: FixTarget::Joined }).unwrap();
    let turn = desk.window.until("the turn of the correction", |window| {
        let mut turns = window.replica.open[&thread].turns.values();
        turns.find(|turn| turn.origin == Origin::Fix { message: message.clone() }).map(|turn| turn.id.clone())
    });
    assert_eq!(desk.window.end(&thread, &turn).state, TurnState::Done);
    desk.window.command(Command::DetachReview { pull: desk.pull.clone() }).unwrap();
    assert!(!desk.window.replica.threads[&thread].subjects.contains(&subject));
}

#[test]
fn the_messages_follow_the_new_commits() {
    let mut desk = Desk::new(review(), 1);
    desk.launch();
    assert_eq!(desk.message("This divides by zero.").anchor.line, 2);
    desk.remote.push(&desk.app, 7, &[MOVED]);
    desk.remote.poll(&mut desk.window);
    desk.window.until("the new place of the message", |window| {
        let moved = |m: &ReviewMessage| m.text == "This divides by zero." && m.anchor.line == 3;
        window.replica.messages.values().any(moved).then_some(())
    });
    desk.remote.push(&desk.app, 7, &[BEFORE]);
    desk.remote.poll(&mut desk.window);
    let message = desk.message("This divides by zero.").id;
    desk.wait(&message, "the lost line", |state| *state == MessageState::Lost);
}

#[test]
fn a_pasted_link_says_what_it_found() {
    let mut desk = Desk::new(review(), 1);
    let read = |desk: &mut Desk, url: String| {
        desk.window.command(Command::WatchPull { url: url.clone() }).unwrap();
        desk.window.until("the answer to the link", |window| {
            window.live.iter().find_map(|live| match live {
                Live::LinkRead { url: known, found } if *known == url => Some(found.clone()),
                _ => None,
            })
        })
    };
    let known = desk.remote.gitea.pull_url(SLUG, 7);
    assert_eq!(read(&mut desk, known), Ok(desk.pull.clone()));
    let absent = desk.remote.gitea.pull_url(SLUG, 99);
    assert_eq!(read(&mut desk, absent).unwrap_err().code, RefusalCode::NotFound);
    let elsewhere = read(&mut desk, format!("https://elsewhere.test/{SLUG}/pulls/7"));
    assert_eq!(elsewhere.unwrap_err().code, RefusalCode::Invalid);
}

#[test]
fn the_talks_of_a_pull_request_are_read_and_answered() {
    let mut desk = Desk::new(review(), 1);
    desk.remote.gitea.remark(SLUG, 7, RemarkSpec::new("sorrel", "src/total.ts", 2, "Why zero?"));
    desk.remote.gitea.say(SLUG, 7, "sorrel", "Who reads this first?");
    let talks = |desk: &mut Desk| {
        let Reply::Talks(talks) = desk.window.ask(Query::Talks { pull: desk.pull.clone() }).unwrap() else { panic!() };
        talks
    };
    let before = talks(&mut desk);
    assert_eq!(before.iter().map(|talk| talk.remarks[0].author.as_str()).collect::<Vec<_>>(), ["sorrel", "sorrel"]);

    let place = before[0].place.clone();
    let text = "Because the test needs it.".to_string();
    desk.window.command(Command::AnswerTalk { pull: desk.pull.clone(), place: place.clone(), text }).unwrap();
    let result = desk.window.until("the answer on the forge", |window| {
        window.live.iter().find_map(|live| match live {
            Live::Answered { place: answered, result, .. } if *answered == place => Some(result.clone()),
            _ => None,
        })
    });
    assert_eq!(result, Ok(()));
    let after = talks(&mut desk);
    assert_eq!(after[0].remarks.last().map(|remark| remark.body.as_str()), Some("Because the test needs it."));
    let empty = Command::AnswerTalk { pull: desk.pull.clone(), place: None, text: " ".into() };
    assert_eq!(desk.window.command(empty).unwrap_err().code, RefusalCode::Invalid);
}
