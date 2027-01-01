//! A pull request from its arrival to the messages on the forge.

use crate::{
    app::{App, Window},
    remote::{Remote, SLUG},
};
use fake_claude::{Scenario, Turn as Plays};
use fake_gitea::{Effect, Fault, RemarkSpec};
use protocol::{wire::ToEngine, *};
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

    /// The user read all the points of Claude and wants them in the review.
    fn keep(&mut self) {
        let unread = self.window.replica.messages.values().filter(|message| message.is_unread());
        let messages: Vec<MessageId> = unread.map(|message| message.id.clone()).collect();
        self.window.command(Command::KeepMessages { messages }).unwrap();
    }

    fn until_pull<T>(&mut self, what: &str, read: impl Fn(&Pull) -> Option<T>) -> T {
        let pull = self.pull.clone();
        self.window.until(what, |window| read(&window.replica.pulls[&pull]))
    }

    fn send(&mut self) -> Result<(), Refusal> {
        self.window.command(Command::SendReview { pull: self.pull.clone() })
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
    assert_eq!(map.files.part("src/total.ts").map(|part| part.added), Some(1), "{:#?}", map.files);
    let half = map.functions.part("src/total.ts#half").expect("the new function is on the map");
    assert_eq!((half.change, half.at.as_ref().map(|at| at.line)), (Change3::Added, Some(2)));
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
    let second = desk.message("Add a test of this function.");
    desk.window.command(Command::KeepMessages { messages: vec![first.id.clone()] }).unwrap();
    desk.window.command(Command::Discard { message: second.id.clone() }).unwrap();
    let pull = desk.pull.clone();
    let (general, verdict) = (Some("One function is wrong.".to_string()), Some(Verdict::RequestChanges));
    desk.window.command(Command::EditReview { pull, general, verdict }).unwrap();
    desk.send().unwrap();
    desk.wait(&first.id, "the review on the forge", is_sent);
    let sent = desk.remote.reviews(7);
    assert_eq!(sent.len(), 1, "one review for the pass");
    assert_eq!(
        (sent[0].0.as_str(), sent[0].1.as_str(), sent[0].2.len()),
        ("REQUEST_CHANGES", "One function is wrong.", 1)
    );
    assert!(sent[0].2[0].contains("`half` divides by zero for each value."), "{sent:?}");
    assert_eq!(desk.message("Add a test of this function.").state, MessageState::Discarded, "it stays here");
    let stage = |w: &Window| w.replica.pulls.values().next().map(|pull| pull.review.stage);
    desk.window.until("the end", |window| (stage(window) == Some(ReviewStage::Sent)).then_some(()));
}

#[test]
fn a_cancel_keeps_the_messages() {
    let mut desk = Desk::new(review(), 30);
    desk.launch();
    desk.keep();
    desk.send().unwrap();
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
    desk.keep();
    desk.remote.gitea.fail(Fault::new("POST", "/reviews", Effect::Lost));
    desk.send().unwrap();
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

impl Desk {
    /// The user comments the division by zero on its line before the push that moves it.
    fn comments(&mut self) -> MessageId {
        let anchor = Anchor { path: AFTER.0.into(), side: DiffSide::New, line: 2, text: LINE.into() };
        let (pull, text) = (self.pull.clone(), "What about zero?".to_string());
        self.window.command(Command::AddMessage { pull, anchor, kind: MessageKind::Question, text }).unwrap();
        self.message("What about zero?").id
    }

    fn moves(&mut self) {
        let old = self.pull().head.sha.clone();
        self.remote.push(&self.app, 7, &[MOVED]);
        self.remote.poll(&mut self.window);
        self.until_pull("the new commit", |pull| (pull.head.sha != old).then_some(()));
    }

    fn follows(&mut self, message: &MessageId) {
        self.window.until("the new place of the comment", |window| {
            (window.replica.messages[message].anchor.line == 3).then_some(())
        });
    }

    /// The line of the first comment of each review that left.
    fn sent_lines(&self) -> Vec<u64> {
        let sent = self.remote.gitea.writes().into_iter().filter(|write| write.path.ends_with("/reviews"));
        sent.map(|write| write.body["comments"][0]["new_position"].as_u64().unwrap()).collect()
    }
}

#[test]
fn a_comment_of_the_user_follows_its_line_without_a_conversation() {
    let mut desk = Desk::new(Scenario::new(), 0);
    let message = desk.comments();
    desk.moves();
    desk.follows(&message);
    desk.send().unwrap();
    desk.wait(&message, "the review on the forge", is_sent);
    assert_eq!(desk.sent_lines(), [3]);
}

#[test]
fn a_comment_that_the_user_writes_on_the_lines_from_before_a_push_goes_to_its_line() {
    let mut desk = Desk::new(Scenario::new(), 0);
    desk.moves();
    let message = desk.comments();
    desk.follows(&message);
}

#[test]
fn a_comment_that_comes_back_in_the_review_after_a_push_goes_to_its_line() {
    let mut desk = Desk::new(Scenario::new(), 0);
    let message = desk.comments();
    desk.window.command(Command::Discard { message: message.clone() }).unwrap();
    desk.moves();
    desk.window.command(Command::Recover { message: message.clone() }).unwrap();
    desk.follows(&message);
}

#[test]
fn a_review_that_waits_for_its_delay_during_a_push_leaves_on_the_new_lines() {
    let mut desk = Desk::new(Scenario::new(), 3);
    let message = desk.comments();
    desk.send().unwrap();
    desk.moves();
    desk.follows(&message);
    assert_eq!(desk.sent_lines(), [0; 0], "the delay did not end");
    desk.wait(&message, "the review on the forge", is_sent);
    assert_eq!(desk.sent_lines(), [3]);
}

#[test]
fn a_comment_that_the_user_takes_back_after_a_push_goes_to_its_line() {
    let mut desk = Desk::new(Scenario::new(), 0);
    let message = desk.comments();
    desk.send().unwrap();
    desk.wait(&message, "the review on the forge", is_sent);
    desk.moves();
    desk.window.command(Command::TakeBack { message: message.clone() }).unwrap();
    desk.wait(&message, "the draft", |state| *state == MessageState::Draft);
    desk.follows(&message);
}

#[test]
fn a_double_click_takes_a_review_back_one_time() {
    let mut desk = Desk::new(Scenario::new(), 0);
    let message = desk.comments();
    desk.send().unwrap();
    desk.wait(&message, "the review on the forge", is_sent);
    let deletes = desk.remote.gitea.writes().len();
    for _ in 0..2 {
        desk.window.command(Command::TakeBack { message: message.clone() }).unwrap();
    }
    desk.wait(&message, "the draft", |state| *state == MessageState::Draft);
    assert_eq!(desk.remote.gitea.writes().len(), deletes + 1);
}

#[test]
fn a_point_goes_on_the_line_that_has_its_text() {
    let elsewhere = {
        let mut point = point(1, "The basket reads it.");
        point["path"] = "src/basket.ts".into();
        point
    };
    let turn = Plays::on(PASS)
        .mcp("app", "add_point", elsewhere)
        .mcp("app", "add_point", point(1, "This divides by zero."))
        .mcp("app", "finish_review", finish());
    let mut desk = Desk::new(Scenario::new().turn(turn), 1);
    desk.launch();
    let places: Vec<_> =
        desk.window.replica.messages.values().map(|m| (m.anchor.path.as_str(), m.anchor.line)).collect();
    assert_eq!(places, [("src/total.ts", 2)], "the text of the line decides");
}

#[test]
fn a_double_click_sends_the_work_of_a_pull_request_one_time() {
    let mut desk = Desk::new(Scenario::new().turn(Plays::on("ready to merge").wait(3000).say("I rename it.")), 1);
    desk.remote.mine(&desk.app, 8, &[("src/total.ts", "export const total = 3;\n")], |spec| {
        spec.remark(RemarkSpec::new("sorrel", "src/total.ts", 1, "Rename this."))
    });
    desk.remote.poll(&mut desk.window);
    let pull = desk.window.until("my pull request", |window| {
        window.replica.pulls.values().find(|pull| pull.mine && pull.remarks > 0).map(|pull| pull.id.clone())
    });
    let click = |desk: &Desk| Command::AddressPull {
        pull: pull.clone(),
        workspace: desk.workspace.clone(),
        turn: TurnId::new(),
    };
    for _ in 0..2 {
        let command = click(&desk);
        desk.window.tell(ToEngine::Command { id: CommandId::new(), command });
    }
    let thread = desk.window.until("the work", |window| window.replica.pulls[&pull].review.joined.clone());
    desk.window.show(&thread);
    let sent = |window: &Window| -> Vec<TurnId> {
        let turns = window.replica.open[&thread].turns.values();
        turns.filter(|turn| turn.origin == Origin::You).map(|turn| turn.id.clone()).collect()
    };
    desk.window.until("the turn", |window| (!sent(window).is_empty()).then_some(()));
    let last = click(&desk);
    desk.window.command(last).unwrap();
    assert_eq!(sent(&desk.window).len(), 1, "Claude has this work already");
}

#[test]
fn the_failed_checks_reach_claude_while_it_answers_the_remarks() {
    let mut desk = Desk::new(Scenario::new().turn(Plays::on("ready to merge").wait(1500).say("I rename it.")), 1);
    desk.remote.mine(&desk.app, 8, &[("src/total.ts", "export const total = 3;\n")], |spec| {
        let spec = spec.check("unit", "failure", "2 tests fail");
        spec.remark(RemarkSpec::new("sorrel", "src/total.ts", 1, "Rename this."))
    });
    desk.remote.poll(&mut desk.window);
    let pull = desk.window.until("my pull request", |window| {
        let is_it = |pull: &&Pull| pull.mine && pull.remarks > 0 && pull.checks.is_some();
        window.replica.pulls.values().find(is_it).map(|pull| pull.id.clone())
    });
    let (workspace, first, second) = (desk.workspace.clone(), TurnId::new(), TurnId::new());
    desk.window.command(Command::AddressPull { pull: pull.clone(), workspace, turn: first.clone() }).unwrap();
    let thread = desk.window.until("the work", |window| window.replica.pulls[&pull].review.joined.clone());
    desk.window.show(&thread);
    desk.window.until("the first message", |window| window.turn(&thread, &first).map(drop));
    desk.window.command(Command::FixChecks { thread: thread.clone(), turn: second.clone(), pull }).unwrap();
    let said = desk.window.until("the second message", |window| window.turn(&thread, &second).map(|t| t.text.clone()));
    assert!(said.contains("- `unit`: 2 tests fail"), "{said}");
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
fn the_page_of_a_pull_request_has_its_last_commits() {
    let mut desk = Desk::new(review(), 1);
    desk.remote.pull_with(&desk.app, 8, "feat: twelve commits", &[AFTER], |spec| spec.commits(12));
    desk.remote.poll(&mut desk.window);
    let pull = desk.window.until("the second pull request", |window| {
        window.replica.pulls.values().find(|pull| pull.number == 8).map(|pull| pull.id.clone())
    });
    let ask = Query::Commits { pull };
    let Reply::Commits(commits) = desk.window.ask(ask).unwrap() else { panic!() };
    assert_eq!((commits.list.len(), commits.count), (10, 12), "the page counts the others");
    assert!(commits.list.iter().all(|commit| !commit.title.contains('\n') && !commit.sha.is_empty()));
    let unknown = Query::Commits { pull: "pr_unknown".into() };
    assert_eq!(desk.window.ask(unknown).unwrap_err().code, RefusalCode::NotFound);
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

/// A question about a comment, as the window sends it: the line and the comment.
fn about(comment: &ReviewMessage, repo: RepoId) -> Vec<Attachment> {
    let Anchor { path, side, line, text } = comment.anchor.clone();
    let (old, comment) = (side == DiffSide::Old, Some(comment.id.clone()));
    vec![Attachment::Lines { repo, path, from: line, to: line, text, old, comment }]
}

#[test]
fn a_question_about_a_comment_goes_with_the_comment_and_its_line() {
    let mut desk = Desk::new(review(), 1);
    let thread = desk.launch();
    desk.window.show(&thread);
    let repo = desk.window.repo("app");
    let asks = |desk: &mut Desk, text: &str, attachments: Vec<Attachment>| {
        let turn = TurnId::new();
        let outgoing = Outgoing {
            thread: thread.clone(),
            turn: turn.clone(),
            text: text.into(),
            attachments,
            when: SendWhen::Now,
        };
        desk.window.command(Command::Send(outgoing)).unwrap();
        desk.window.end(&thread, &turn);
        desk.app.asked().pop().unwrap()
    };
    let comment = desk.message("This divides by zero.");
    let asked = asks(&mut desk, "Is it still true?", about(&comment, repo.clone()));
    let id = format!("id=\"{}\"", comment.id.as_str());
    for part in ["This comment of the review", &id, "This divides by zero.", "lines 2 to 2:\n```\n", LINE] {
        assert!(asked.contains(part), "{part} is not in {asked}");
    }

    let removed = Attachment::Lines {
        repo: repo.clone(),
        path: AFTER.0.into(),
        from: 1,
        to: 1,
        text: "const gone = 1;".into(),
        old: true,
        comment: None,
    };
    let asked = asks(&mut desk, "Why did it go?", vec![removed]);
    assert!(
        asked.contains("lines 1 to 1 before the change. The change removed them:\n```\nconst gone = 1;"),
        "{asked}"
    );

    desk.remote.push(&desk.app, 7, &[BEFORE]);
    desk.remote.poll(&mut desk.window);
    desk.wait(&comment.id, "the lost line", |state| *state == MessageState::Lost);
    let comment = desk.message("This divides by zero.");
    let asked = asks(&mut desk, "And without its line?", about(&comment, repo));
    assert!(asked.contains("does not have this line any more:\n```\n"), "{asked}");
    assert!(asked.contains("its line is gone") && asked.contains("This divides by zero."), "{asked}");
}

#[test]
fn a_question_about_a_pull_request_needs_no_pass() {
    let scenario = Scenario::new().turn(Plays::on("What does half do?").say("It divides by zero."));
    let mut desk = Desk::new(scenario, 1);
    let (pull, workspace) = (desk.pull.clone(), desk.workspace.clone());
    desk.window.command(Command::TalkReview { pull, workspace }).unwrap();
    let thread = desk.until_pull("the conversation", |pull| pull.review.thread.clone());
    desk.window.show(&thread);
    let turn = desk.window.send(&thread, "What does half do?");
    assert_eq!(desk.window.end(&thread, &turn).state, TurnState::Done);
    assert_eq!(desk.pull().review.stage, ReviewStage::New, "no pass ran");
    let cwd = desk.window.replica.threads[&thread].cwd.clone().unwrap();
    assert_eq!(desk.app.git(&cwd, &["rev-parse", "HEAD"]), desk.pull().head.sha, "Claude reads the pull request");
}

#[test]
fn a_merge_that_the_user_undoes_never_reaches_the_forge() {
    let mut desk = Desk::new(review(), 30);
    let pull = desk.pull.clone();
    desk.window.command(Command::MergePull { pull: pull.clone() }).unwrap();
    assert!(matches!(desk.pull().review.end, Some(PullEnd { how: EndHow::Merge, state: SendState::Held { .. } })));
    desk.window.command(Command::CancelEnd { pull }).unwrap();
    assert_eq!(desk.pull().review.end, None);
    assert!(desk.remote.gitea.writes().is_empty(), "{:?}", desk.remote.gitea.writes());
}

#[test]
fn a_merge_leaves_and_the_pull_request_is_merged() {
    let mut desk = Desk::new(review(), 0);
    desk.window.command(Command::MergePull { pull: desk.pull.clone() }).unwrap();
    desk.until_pull("the merge", |pull| (pull.state == PullState::Merged).then_some(()));
    assert_eq!(desk.pull().review.end, None);
    let writes = desk.remote.gitea.writes();
    assert_eq!(writes.iter().filter(|write| write.path.ends_with("/merge")).count(), 1, "{writes:?}");
}

#[test]
fn a_close_leaves_the_code_out_of_the_base() {
    let mut desk = Desk::new(review(), 0);
    desk.window.command(Command::ClosePull { pull: desk.pull.clone() }).unwrap();
    desk.until_pull("the close", |pull| (pull.state == PullState::Closed).then_some(()));
    let writes = desk.remote.gitea.writes();
    assert!(writes.iter().all(|write| !write.path.ends_with("/merge")), "{writes:?}");
}

#[test]
fn a_refused_merge_says_what_to_do_and_waits() {
    let mut desk = Desk::new(review(), 0);
    let refusal = Effect::Status(405, "Does not have enough approvals".into());
    desk.remote.gitea.fail(Fault::new("POST", "/merge", refusal));
    desk.window.command(Command::MergePull { pull: desk.pull.clone() }).unwrap();
    let reason = desk.until_pull("the refusal", |pull| match pull.review.end.as_ref()?.state.clone() {
        SendState::Failed { reason } => Some(reason),
        _ => None,
    });
    assert_eq!(reason, "main needs an approval first. Ask someone for a review.");
    assert_eq!(desk.pull().state, PullState::Open);
    desk.window.command(Command::MergePull { pull: desk.pull.clone() }).unwrap();
    desk.until_pull("the second try", |pull| (pull.state == PullState::Merged).then_some(()));
}

#[test]
fn a_reviewer_that_the_user_asks_shows_on_the_pull_request() {
    let mut desk = Desk::new(review(), 1);
    let author = desk.pull().author.clone();
    let refused = desk.window.command(Command::AskReviewer { pull: desk.pull.clone(), login: author });
    assert_eq!(refused.unwrap_err().code, RefusalCode::Invalid);
    desk.window.command(Command::AskReviewer { pull: desk.pull.clone(), login: "sorrel".into() }).unwrap();
    desk.until_pull("the new reviewer", |pull| {
        pull.reviewers.iter().any(|reviewer| reviewer.login == "sorrel").then_some(())
    });
}

#[test]
fn claude_answers_the_comments_of_my_pull_request_in_a_work_thread() {
    let ask = "ready to merge";
    let mut desk = Desk::new(Scenario::new().turn(Plays::on(ask).say("I rename it.")), 1);
    desk.remote.mine(&desk.app, 8, &[("src/total.ts", "export const total = 3;\n")], |spec| {
        let spec = spec.check("unit", "failure", "2 tests fail").job(Some("expected 3, found 2"));
        spec.remark(RemarkSpec::new("sorrel", "src/total.ts", 1, "Rename this."))
    });
    desk.remote.poll(&mut desk.window);
    let pull = desk.window.until("my pull request", |window| {
        let mine = |pull: &&Pull| pull.mine && pull.remarks > 0;
        window.replica.pulls.values().find(mine).map(|pull| pull.id.clone())
    });
    let (turn, workspace) = (TurnId::new(), desk.workspace.clone());
    desk.window.command(Command::AddressPull { pull: pull.clone(), workspace, turn: turn.clone() }).unwrap();
    let thread = desk.window.until("the work", |window| window.replica.pulls[&pull].review.joined.clone());
    desk.window.show(&thread);
    assert_eq!(desk.window.end(&thread, &turn).state, TurnState::Done);
    let asked = desk.app.claude.received().iter().map(ToString::to_string).find(|text| text.contains(ask));
    let asked = asked.expect("the message to Claude");
    assert_eq!(asked.matches("Rename this.").count(), 1, "{asked}");
    assert!(asked.contains("has the last commit of the pull request"), "{asked}");
    let log = asked.split_once("`unit`: failed. 2 tests fail\\n  Log: the file `").expect("the failed check").1;
    assert_eq!(std::fs::read_to_string(log.split('`').next().unwrap()).unwrap(), "expected 3, found 2");
}

/// The branch of a fork can have the name of the base. The branch of the user with this name is another one.
#[test]
fn a_pull_request_of_a_fork_never_moves_the_main_branch_of_the_user() {
    let ask = "ready to merge";
    let mut desk = Desk::new(Scenario::new().turn(Plays::on(ask).say("I rename it.")), 1);
    let clone = desk.remote.clone.clone();
    let before = desk.app.git(&clone, &["rev-parse", "main"]);
    desk.remote.mine(&desk.app, 8, &[("src/total.ts", "export const total = 3;\n")], |spec| {
        let spec = spec.branches("main", "main").fork("wren/app");
        spec.remark(RemarkSpec::new("sorrel", "src/total.ts", 1, "Rename this."))
    });
    let head = desk.remote.tip(&desk.app, "topic-8");
    desk.remote.poll(&mut desk.window);
    let pull = desk.window.until("my pull request", |window| {
        window.replica.pulls.values().find(|pull| pull.mine && pull.remarks > 0).map(|pull| pull.id.clone())
    });
    let (turn, workspace) = (TurnId::new(), desk.workspace.clone());
    desk.window.command(Command::AddressPull { pull: pull.clone(), workspace, turn: turn.clone() }).unwrap();
    let thread = desk.window.until("the work", |window| window.replica.pulls[&pull].review.joined.clone());
    desk.window.show(&thread);
    assert_eq!(desk.window.end(&thread, &turn).state, TurnState::Done);
    let cwd = desk.window.replica.threads[&thread].cwd.clone().unwrap();
    assert!(cwd.starts_with(desk.app.state().join("worktrees")), "{cwd:?}");
    assert_eq!(desk.app.git(&cwd, &["rev-parse", "HEAD"]), head, "Claude has the code of the pull request");
    assert_eq!(desk.app.git(&clone, &["rev-parse", "main"]), before);
}

#[test]
fn a_forge_that_stops_says_since_when_and_the_user_asks_again() {
    let mut desk = Desk::new(review(), 1);
    let last = |window: &Window| {
        window.live.iter().rev().find_map(|live| if let Live::Forge(read) = live { Some(read.clone()) } else { None })
    };
    desk.window
        .until("the first answer", |window| last(window).filter(|read| read.refusal.is_none() && read.at.is_some()));
    desk.remote.gitea.fail(Fault::new("GET", "/", Effect::Status(502, "bad gateway".into())).times(1000));
    desk.window.command(Command::CheckPulls).unwrap();
    let stopped = desk.window.until("the refusal", |window| last(window).filter(|read| read.refusal.is_some()));
    assert!(stopped.at.is_some(), "the window says since when");
}

#[test]
fn a_pass_that_the_user_stops_starts_again_with_the_whole_pull_request() {
    let cut = Plays::on(PASS).mcp("app", "add_point", point(2, "This divides by zero.")).hang();
    let next = Plays::on(PASS)
        .mcp("app", "add_point", point(2, "Add a test of this function."))
        .mcp("app", "finish_review", finish())
        .say("One more point.");
    let mut desk = Desk::new(Scenario::new().turn(cut).turn(next), 1);
    desk.window.command(Command::LaunchReview(launch(&desk.pull, &desk.workspace))).unwrap();
    desk.window.until("the first point", |window| (window.replica.messages.len() == 1).then_some(()));
    let thread = desk.pull().review.thread.clone().unwrap();
    desk.window.command(Command::Stop { thread: thread.clone() }).unwrap();
    desk.until_pull("the end of the pass", |pull| (pull.review.stage != ReviewStage::Running).then_some(()));

    assert_eq!(desk.launch(), thread, "the review keeps its conversation");
    let texts = desk.app.asked();
    let last = texts.last().unwrap();
    for part in [PASS, "Each function gives a number", "This divides by zero."] {
        assert!(last.contains(part), "{part} is not in {last}");
    }
    let mut points: Vec<_> = desk.window.replica.messages.values().map(|message| message.text.as_str()).collect();
    points.sort_unstable();
    assert_eq!(points, ["Add a test of this function.", "This divides by zero."]);
}

#[test]
fn two_reviews_at_the_same_time_keep_their_points_apart() {
    let pass = |number: u32, text: &str| {
        Plays::on(&format!("Review the pull request {SLUG}#{number}"))
            .wait(300)
            .mcp("app", "add_point", point(2, text))
            .mcp("app", "finish_review", finish())
            .say("One point.")
    };
    let mut desk = Desk::new(Scenario::new().turn(pass(7, "On seven.")).turn(pass(8, "On eight.")), 1);
    desk.remote.pull(&desk.app, 8, "feat: add the half again", &[AFTER]);
    desk.remote.poll(&mut desk.window);
    let of = |window: &Window, number: u32| window.replica.pulls.values().find(|pull| pull.number == number).cloned();
    let other = desk.window.until("the second pull request", |window| of(window, 8)).id;
    for pull in [desk.pull.clone(), other] {
        desk.window.command(Command::LaunchReview(launch(&pull, &desk.workspace))).unwrap();
    }
    desk.window.until("the two reviews", |window| {
        [7, 8].iter().all(|number| of(window, *number).unwrap().review.stage == ReviewStage::Ready).then_some(())
    });
    let messages = desk.window.replica.messages.values();
    let mut points: Vec<_> = messages.map(|m| (desk.window.replica.pulls[&m.pull].number, m.text.as_str())).collect();
    points.sort_unstable();
    assert_eq!(points, [(7, "On seven."), (8, "On eight.")]);
    let threads: Vec<_> = [7, 8].iter().map(|number| of(&desk.window, *number).unwrap().review.thread).collect();
    assert_ne!(threads[0], threads[1]);
}

#[test]
fn a_comment_follows_its_line_when_the_author_writes_the_branch_again() {
    let mut desk = Desk::new(review(), 0);
    desk.launch();
    desk.remote.write_again(&desk.app, 7, &[MOVED]);
    desk.remote.poll(&mut desk.window);
    desk.window.until("the new place of the comments", |window| {
        window.replica.messages.values().all(|message| message.anchor.line == 3).then_some(())
    });
}

#[test]
fn a_pull_request_that_merges_during_its_review_leaves_nothing_at_work() {
    let pass = Plays::on(PASS).mcp("app", "add_point", point(2, "This divides by zero.")).wait(1500);
    let pass = pass.mcp("app", "finish_review", finish()).say("One point.");
    let mut desk = Desk::new(Scenario::new().turn(pass), 1);
    desk.window.command(Command::LaunchReview(launch(&desk.pull, &desk.workspace))).unwrap();
    desk.window.until("the point", |window| (window.replica.messages.len() == 1).then_some(()));
    desk.remote.gitea.merge(SLUG, 7);
    desk.remote.poll(&mut desk.window);
    desk.until_pull("the merge", |pull| (pull.state == PullState::Merged).then_some(()));
    desk.until_pull("the end of the pass", |pull| (pull.review.stage != ReviewStage::Running).then_some(()));
    let thread = desk.pull().review.thread.clone().unwrap();
    desk.window.until("the end of the turn", |window| {
        (window.replica.threads.get(&thread)?.status != ThreadStatus::Working).then_some(())
    });
}
