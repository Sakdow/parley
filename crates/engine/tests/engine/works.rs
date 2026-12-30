//! The work on a ticket: the message of each step, its result and the pull request at the end.

use crate::{
    app::{App, Window, until},
    remote::Remote,
    tracker,
};
use fake_claude::{Scenario, Turn as Plays};
use fake_jira::{FakeJira, demo, token};
use protocol::*;
use serde_json::{Value, json};
use tokio::runtime::Runtime;

const FILE: (&str, &str) = ("src/total.ts", "export const total = 1;\n");
const TICKET: &str = "SHOP-12";

struct Bench {
    window: Window,
    app: App,
    remote: Remote,
    _jira: FakeJira,
    _runtime: Runtime,
}

/// The message of a step, then what Claude gives at its end.
fn step(name: &str, plays: impl Fn(Plays) -> Plays, result: Value) -> Plays {
    plays(Plays::on(&format!("Step \"{name}\""))).mcp("app", "finish_step", result)
}

fn same(plays: Plays) -> Plays {
    plays
}

/// The words of Claude for a pull request.
fn words() -> Value {
    json!([{ "title": "fix: correct the total", "body": "The total is 2.", "commit": "fix: correct the total" }])
}

/// Claude corrects the total, then gives the words of the pull request.
fn corrects() -> Scenario {
    let code = json!({ "step": "code", "summary": "One file" });
    Scenario::new().turn(step("Code", |it| it.edit_file("src/total.ts", "= 1", "= 2"), code)).turn(step(
        "PR",
        same,
        json!({ "step": "pr", "summary": "One PR", "pulls": words() }),
    ))
}

impl Bench {
    fn new(scenario: Scenario) -> Self {
        let app = App::new(scenario);
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let jira = runtime.block_on(demo::builder().start()).unwrap();
        let remote = Remote::new(&app, &[FILE]);
        let mut window = app.window();
        window.workspace("Work", &[&remote.clone]);
        remote.connect(&mut window, 1);
        tracker::connect(&mut window, &jira, &token(demo::ME));
        Self { window, app, remote, _jira: jira, _runtime: runtime }
    }

    fn start(&mut self, steps: &[&str]) -> ThreadId {
        let workspace = self.window.replica.workspaces.keys().next().unwrap().clone();
        let repos = vec![self.window.repo("app")];
        self.start_in(steps, workspace, repos)
    }

    fn start_in(&mut self, steps: &[&str], workspace: WorkspaceId, repos: Vec<RepoId>) -> ThreadId {
        let find = |window: &Window| window.replica.tickets.values().find(|ticket| ticket.key == TICKET).cloned();
        let ticket = self.window.until("the ticket", find);
        let crew = self.window.replica.settings.crew.clone();
        let mut planned = crew.planned(&crew.first_list());
        planned.retain(|step| steps.contains(&step.model.id.as_str()));
        let start = WorkStart {
            id: "work".into(),
            ticket: ticket.id,
            workspace,
            repos,
            note: "Keep the name of the file".into(),
            steps: planned,
        };
        self.window.command(Command::StartWork(Box::new(start))).unwrap();
        let thread = self.window.until("the work", |window| Some(window.replica.works.values().next()?.thread.clone()));
        self.window.show(&thread);
        thread
    }

    fn work(&self) -> &Work {
        self.window.replica.works.values().next().unwrap()
    }

    fn wait(&mut self, key: &str, state: StepState) -> WorkStep {
        self.window.until(&format!("{key} {state:?}"), |window| {
            let work = window.replica.works.values().next()?;
            work.step(key).filter(|step| step.state == state).cloned()
        })
    }

    /// The push of the user waits until `lets_go`. It gives the file that says that the push started.
    fn holds_the_push(&self) -> std::path::PathBuf {
        let (started, go) = (self.app.path("push-started"), self.app.path("push-goes"));
        let hook = self.remote.clone.join(".git/hooks/pre-push");
        std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
        let text =
            format!("#!/bin/sh\ntouch '{}'\nuntil [ -f '{}' ]; do sleep 0.02; done\n", started.display(), go.display());
        std::fs::write(&hook, text).unwrap();
        std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        started
    }

    fn lets_go(&self) {
        std::fs::write(self.app.path("push-goes"), "").unwrap();
    }

    fn pulls_opened(&self) -> usize {
        self.remote.gitea.writes().iter().filter(|write| write.path.ends_with("/pulls")).count()
    }

    fn go_on(&mut self, note: &str) {
        self.window.command(Command::GoOn { work: "work".into(), note: note.into() }).unwrap();
    }

    /// The messages of the engine to the leader, without the ones that it writes to itself.
    fn messages(&self) -> Vec<String> {
        let received = self.app.claude.received().into_iter().filter(|message| message["type"] == "user");
        received.map(|message| message.to_string()).filter(|message| message.contains("Step \\\"")).collect()
    }
}

#[test]
fn a_ticket_goes_from_its_plan_to_its_pull_request() {
    let plan = json!({ "step": "plan", "summary": "The total becomes 2", "text": "1. Put 2\n   `src/total.ts`" });
    let problem =
        json!({ "title": "The total is 3", "text": "The ticket says 2.", "place": "src/total.ts:1", "blocks": true });
    let test = json!({ "name": "The total", "passes": true, "proves": "The total is 2" });
    let words =
        json!({ "title": "fix: correct the total", "body": "The total is 2.", "commit": "fix: correct the total" });
    let scenario = Scenario::new()
        .turn(step("Plan", same, plan))
        .turn(step(
            "Code",
            |it| it.edit_file("src/total.ts", "= 1", "= 3"),
            json!({ "step": "code", "summary": "One file" }),
        ))
        .turn(step("Tests", same, json!({ "step": "tests", "summary": "1 passes", "tests": [test] })))
        .turn(step("Review", same, json!({ "step": "review", "summary": "1 problem", "problems": [problem] })))
        .turn(step(
            "Code",
            |it| it.edit_file("src/total.ts", "= 3", "= 2"),
            json!({ "step": "code", "summary": "Corrected" }),
        ))
        .turn(step("Tests", same, json!({ "step": "tests", "summary": "1 passes" })))
        .turn(step("Review", same, json!({ "step": "review", "summary": "Nothing" })))
        .turn(step("PR", same, json!({ "step": "pr", "summary": "One PR", "pulls": [words] })));
    let mut bench = Bench::new(scenario);
    std::fs::write(bench.remote.clone.join("mine.txt"), "Not for this ticket").unwrap();
    bench.app.git(&bench.remote.clone, &["add", "mine.txt"]);
    bench.app.git(&bench.remote.clone, &["commit", "-q", "-m", "wip: of the user"]);
    let thread = bench.start(&["plan", "code", "tests", "review", "pr"]);

    let plan = bench.wait("plan", StepState::Asks);
    assert_eq!(plan.result.unwrap().summary, "The total becomes 2");
    let first = &bench.messages()[0];
    for part in
        [TICKET, "leaves the order unpaid", "Keep the name of the file", "Give this step to the agent `planner`"]
    {
        assert!(first.contains(part), "{part} is not in {first}");
    }
    let starts = bench.app.claude.starts();
    let agents = starts.iter().flatten().find(|flag| flag.contains("\"reviewer\"")).unwrap();
    let agents: Value = serde_json::from_str(agents).unwrap();
    assert!(agents["planner"]["prompt"].as_str().is_some_and(|prompt| !prompt.is_empty()));

    bench.go_on("Use no new file");
    let ship = bench.wait("pr", StepState::Asks);
    let messages = bench.messages();
    assert!(messages[1].contains("Use no new file"), "{}", messages[1]);
    assert!(messages[4].contains("The total is 3") && messages[4].contains("src/total.ts:1"), "{}", messages[4]);
    assert!(messages[4].contains("Correct them first") && messages[4].contains("word for word"), "{}", messages[4]);
    for other in ["What this step must do:", "Do not tell it what to find"] {
        assert!(!messages[4].contains(other) && messages[1].contains(other), "{other}: {}", messages[4]);
    }
    assert_eq!((bench.work().step("code").unwrap().runs, bench.work().step("review").unwrap().runs), (2, 2));
    let turns = bench.window.replica.open[&thread].turns.values();
    let steps: Vec<_> = turns.filter_map(|turn| turn.step.clone()).collect();
    assert_eq!(steps, ["plan", "code", "tests", "review", "code", "tests", "review", "pr"]);

    let pulls = ship.result.unwrap().pulls;
    let pull = bench.window.until("the pull request in Reviews", |window| window.replica.pulls.get(&pulls[0]).cloned());
    assert_eq!((pull.title.as_str(), pull.mine), ("fix: correct the total", true));
    let text = bench.app.git(&bench.remote.clone, &["show", &format!("origin/{}:src/total.ts", pull.head.branch)]);
    assert_eq!(text, "export const total = 2;");
    let range = format!("origin/main..origin/{}", pull.head.branch);
    let sent = bench.app.git(&bench.remote.clone, &["log", "--format=%s", &range]);
    assert_eq!(sent, "fix: correct the total", "the commits that the user did not push stay here");

    bench.go_on("");
    bench.window.until("the end of the work", |window| {
        window.replica.works.values().next().filter(|work| work.is_done() && !work.is_left()).map(|_| ())
    });
}

/// A file that a command wrote is not in the edits of Claude, as a file that the user changed by hand.
#[test]
fn all_that_is_in_the_folder_of_the_work_leaves() {
    let code = json!({ "step": "code", "summary": "Two files" });
    let edits = |it: Plays| it.edit_file("src/total.ts", "= 1", "= 2").run("echo 'By hand.' > notes.md");
    let ship = json!({ "step": "pr", "summary": "One PR", "pulls": words() });
    let mut bench = Bench::new(Scenario::new().turn(step("Code", edits, code)).turn(step("PR", same, ship)));
    bench.start(&["code", "pr"]);
    let pulls = bench.wait("pr", StepState::Asks).result.unwrap().pulls;
    let branch = bench.window.replica.pulls[&pulls[0]].head.branch.clone();
    let sent = format!("origin/main..origin/{branch}");
    let sent = bench.app.git(&bench.remote.clone, &["diff", "--name-only", &sent.replace("..", "...")]);
    assert_eq!(sent.lines().collect::<Vec<_>>(), ["notes.md", "src/total.ts"]);
}

#[test]
fn a_second_run_of_the_pr_step_gives_new_words_to_the_open_pull_request() {
    let better = json!([{ "title": "fix: round the total", "body": "The total is 2, and it is round." }]);
    let better = json!({ "step": "pr", "summary": "New words", "pulls": better });
    let same_words = json!({ "step": "pr", "summary": "The same words", "pulls": words() });
    let mut bench = Bench::new(corrects().turn(step("PR", same, same_words)).turn(step("PR", same, better)));
    bench.start(&["code", "pr"]);
    let first = bench.wait("pr", StepState::Asks).result.unwrap();
    assert!(!bench.messages()[1].contains("These pull requests of the work are open"), "{}", bench.messages()[1]);
    let again = |bench: &mut Bench, runs: u32| {
        let redo = Command::RedoStep { work: "work".into(), step: "pr".into(), note: String::new() };
        bench.window.command(redo).unwrap();
        let step = bench.window.until("the next run", |window| {
            let step = window.replica.works.values().next()?.step("pr")?;
            (step.runs == runs && step.state != StepState::Running).then(|| step.clone())
        });
        let result = step.result.unwrap();
        assert_eq!((&result.pulls, result.problems.len()), (&first.pulls, 0), "{result:#?}");
    };
    let edits = |bench: &Bench| {
        let writes = bench.remote.gitea.writes().into_iter().filter(|write| write.method == "PATCH");
        writes.map(|write| write.body).collect::<Vec<_>>()
    };
    again(&mut bench, 2);
    assert_eq!(edits(&bench), Vec::<Value>::new(), "the same words change nothing");
    let asked = bench.messages().pop().unwrap();
    for part in ["These pull requests of the work are open", "Title: fix: correct the total", "The total is 2."] {
        assert!(asked.contains(part), "{part} is not in {asked}");
    }
    again(&mut bench, 3);
    let words = json!({ "title": "fix: round the total", "body": "The total is 2, and it is round." });
    assert_eq!((edits(&bench), bench.pulls_opened()), (vec![words], 1));
    let pull = &bench.window.replica.pulls[&first.pulls[0]];
    assert_eq!((pull.title.as_str(), pull.body.as_str()), ("fix: round the total", "The total is 2, and it is round."));
}

#[test]
fn a_step_without_a_result_asks_claude_for_it() {
    let result = json!({ "step": "plan", "summary": "A plan" });
    let scenario = Scenario::new()
        .turn(Plays::on("Step \"Plan\"").say("I read the code."))
        .turn(Plays::on("You did not call `finish_step`").mcp("app", "finish_step", result));
    let mut bench = Bench::new(scenario);
    bench.start(&["plan"]);
    assert_eq!(bench.wait("plan", StepState::Asks).result.unwrap().summary, "A plan");
}

#[test]
fn a_work_without_a_change_sends_nothing_and_says_it() {
    let words = json!({ "title": "fix: nothing", "body": "", "commit": "fix: nothing" });
    let scenario =
        Scenario::new().turn(step("PR", same, json!({ "step": "pr", "summary": "One PR", "pulls": [words] })));
    let mut bench = Bench::new(scenario);
    bench.start(&["pr"]);
    let ship = bench.wait("pr", StepState::Asks);
    let problems = ship.result.unwrap().problems;
    assert!(problems.iter().any(|problem| problem.title.contains("Nothing changed")), "{problems:?}");
    assert_eq!(bench.remote.gitea.writes().len(), 0);
}

#[test]
fn a_work_without_its_folder_never_runs_where_the_user_works() {
    let mut bench = Bench::new(corrects());
    let under = bench.app.state().join("worktrees");
    std::fs::write(&under, "a file in the place of the folder").unwrap();
    let thread = bench.start(&["code"]);
    bench.wait("code", StepState::Stopped);
    let turn = bench.window.until("the failed turn", |window| {
        window.replica.open[&thread].turns.values().find(|turn| !turn.state.is_open()).cloned()
    });
    let TurnState::Failed { reason } = &turn.state else { panic!("{:?}", turn.state) };
    assert!(reason.contains("Claude has no folder to work in"), "{reason}");
    assert!(bench.app.claude.received().is_empty(), "Claude read nothing");
    assert_eq!(bench.app.git(&bench.remote.clone, &["status", "--porcelain"]), "");

    std::fs::remove_file(&under).unwrap();
    bench.window.command(Command::RedoStep { work: "work".into(), step: "code".into(), note: String::new() }).unwrap();
    bench.window.until("the end of the work", |window| window.replica.works.values().next()?.ended_at);
    let cwd = bench.window.replica.threads[&thread].cwd.clone().unwrap();
    assert!(cwd.starts_with(&under), "{cwd:?}");
    assert_eq!(std::fs::read_to_string(cwd.join(FILE.0)).unwrap(), "export const total = 2;\n");
}

#[test]
fn no_message_runs_where_the_user_works_when_the_folder_is_missing() {
    let mut bench = Bench::new(corrects());
    let under = bench.app.state().join("worktrees");
    std::fs::write(&under, "a file in the place of the folder").unwrap();
    let thread = bench.start(&["code"]);
    let also = ["Keep the names", "Add a test"].map(|text| bench.window.send(&thread, text));
    for turn in &also {
        let ended = bench.window.end(&thread, turn);
        assert!(ended.is_not_sent(), "{ended:?}");
    }
    bench.wait("code", StepState::Stopped);
    assert!(bench.app.claude.received().is_empty(), "Claude read nothing");
    assert_eq!(bench.app.git(&bench.remote.clone, &["status", "--porcelain"]), "");
}

#[test]
fn a_message_during_the_push_keeps_the_pull_request() {
    let mut bench = Bench::new(corrects().turn(Plays::on("Is it long?").say("No.")));
    let started = bench.holds_the_push();
    let thread = bench.start(&["code", "pr"]);
    until("the push", || started.exists().then_some(()));
    let turn = bench.window.send(&thread, "Is it long?");
    bench.lets_go();
    assert_eq!(bench.window.end(&thread, &turn).state, TurnState::Done);
    let result = bench.wait("pr", StepState::Asks).result.unwrap();
    assert_eq!((result.pulls.len(), result.problems.len()), (1, 0), "{result:#?}");
    assert_eq!(bench.pulls_opened(), 1);
}

#[test]
fn new_words_during_the_push_reach_the_pull_request() {
    let better = json!([{ "title": "fix: round the total", "body": "The total is 2, and it is round." }]);
    let better = json!({ "step": "pr", "summary": "New words", "pulls": better });
    let mut bench = Bench::new(corrects().turn(Plays::on("Say that it is round").mcp("app", "finish_step", better)));
    let started = bench.holds_the_push();
    let thread = bench.start(&["code", "pr"]);
    until("the push", || started.exists().then_some(()));
    let turn = bench.window.send(&thread, "Say that it is round");
    bench.lets_go();
    assert_eq!(bench.window.end(&thread, &turn).state, TurnState::Done);
    let result = bench.wait("pr", StepState::Asks).result.unwrap();
    assert_eq!((result.pulls.len(), result.problems.len()), (1, 0), "{result:#?}");
    let titled = |window: &Window| {
        let title = window.replica.pulls.get(&result.pulls[0])?.title.clone();
        (title == "fix: round the total").then_some(())
    };
    bench.window.until("the new title", titled);
    assert_eq!(bench.pulls_opened(), 1);
}

#[test]
fn a_changed_message_of_a_step_keeps_the_task_of_the_step() {
    let plan = |summary: &str| json!({ "step": "plan", "summary": summary });
    let changed = Plays::on("Change the names too").mcp("app", "finish_step", plan("The names"));
    let mut bench = Bench::new(Scenario::new().turn(changed).turn(step("Plan", same, plan("The total"))));
    let thread = bench.start(&["plan", "code"]);
    bench.wait("plan", StepState::Asks);
    let first = bench.work().step("plan").unwrap().turns[0].clone();
    bench.window.status(&thread, ThreadStatus::Idle);
    let text = Some("Change the names too".to_string());
    bench.window.command(Command::Rewind { thread, turn: first, files: true, text }).unwrap();
    bench.window.until("the new plan", |window| {
        let step = window.replica.works.values().next()?.step("plan")?;
        (step.state == StepState::Asks && step.result.as_ref()?.summary == "The names").then_some(())
    });
    let messages = bench.messages();
    let last = messages.last().unwrap();
    for part in [TICKET, "Change the names too", "`plan`"] {
        assert!(last.contains(part), "{part} is not in {last}");
    }
    assert!(!last.contains("You did this step before"), "the first run is not in the conversation: {last}");
    assert_eq!((messages.len(), bench.work().note.as_str()), (2, "Change the names too"));
}

#[test]
fn the_end_of_a_work_during_the_push_does_not_start_it_again() {
    let mut bench = Bench::new(corrects());
    let started = bench.holds_the_push();
    bench.start(&["code", "pr"]);
    until("the push", || started.exists().then_some(()));
    bench.window.command(Command::EndWork { work: "work".into() }).unwrap();
    bench.lets_go();
    bench.window.until("the pull request that was leaving", |window| {
        let step = window.replica.works.values().next()?.step("pr")?.clone();
        (!step.result?.pulls.is_empty()).then_some(())
    });
    assert_eq!((bench.work().is_done(), bench.pulls_opened()), (true, 1));
}

#[test]
fn a_new_start_during_the_push_says_that_no_pull_request_opened() {
    let again = json!({ "step": "pr", "summary": "One PR", "pulls": words() });
    let mut bench = Bench::new(corrects().turn(step("PR", same, again)));
    let started = bench.holds_the_push();
    bench.start(&["code", "pr"]);
    until("the push", || started.exists().then_some(()));
    bench.app.kill();
    bench.lets_go();
    bench.app.start();
    bench.window = bench.app.window();
    let result = bench.wait("pr", StepState::Asks).result.unwrap();
    assert!(result.problems[0].title.contains("stopped before the pull requests opened"), "{:?}", result.problems);
    assert_eq!(bench.pulls_opened(), 0);

    bench.window.command(Command::RedoStep { work: "work".into(), step: "pr".into(), note: String::new() }).unwrap();
    let again = bench.window.until("the second run", |window| {
        let step = window.replica.works.values().next()?.step("pr")?;
        (step.runs == 2 && step.state != StepState::Running).then(|| step.clone())
    });
    let result = again.result.unwrap();
    assert_eq!((result.pulls.len(), result.problems.len()), (1, 0), "{result:#?}");
    assert_eq!(bench.pulls_opened(), 1);
}

/// The parent of a submodule moves in the folder of the work, never in the clone of the user.
#[test]
fn a_parent_moves_in_the_folder_of_the_work() {
    let more = "for file in ../../*/stack-*/README.md; do echo more >> $file; done";
    let code = json!({ "step": "code", "summary": "Two files" });
    let edits = |it: Plays| it.edit_file("src/total.ts", "= 1", "= 2").run(more);
    let mut bench = Bench::new(Scenario::new().turn(step("Code", edits, code)));
    let stack = bench.app.repo("stack", &[("README.md", "The stack.\n")]);
    let url = format!("git@forge.test:{}.git", crate::remote::SLUG);
    bench.app.git(&stack, &["submodule", "--quiet", "add", &url, "lib"]);
    bench.app.git(&stack, &["commit", "-q", "-m", "feat: add the library"]);
    let before = bench.app.git(&stack, &["rev-parse", "HEAD"]);
    let workspace = bench.window.workspace("Stack", &[&stack.join("lib"), &stack]);
    let repos = [stack.join("lib"), stack.clone()].map(|path| {
        let known = bench.window.replica.repos.values().find(|repo| repo.path == path);
        known.map(|repo| repo.id.clone()).unwrap()
    });
    let thread = bench.start_in(&["code"], workspace, repos.to_vec());
    bench.window.until("the end of the work", |window| window.replica.works.values().next()?.ended_at);

    let Reply::Plan(mut plan) = bench.window.ask(Query::Plan { thread: thread.clone() }).unwrap() else { panic!() };
    assert_eq!((plan.repos.len(), plan.repos[0].parent.as_ref()), (2, Some(&repos[1])));
    for repo in &mut plan.repos {
        (repo.pull, repo.push) = (None, false);
    }
    plan.follow = false;
    bench.window.command(Command::Deliver(plan)).unwrap();
    let delivery = bench.window.until("the delivery", |window| {
        window.replica.open[&thread].deliveries.values().find(|delivery| !delivery.is_open()).cloned()
    });
    assert!(delivery.steps.iter().all(|step| step.state == DeliveryState::Done), "{delivery:#?}");
    let thread = &bench.window.replica.threads[&thread];
    let [child, parent] = [0, 1].map(|at| thread.folder_of(&repos[at]).cloned().unwrap());
    let moved = bench.app.git(&child, &["rev-parse", "HEAD"]);
    assert!(bench.app.git(&parent, &["log", "-p", "--format=", "--submodule=short"]).contains(&moved));
    assert_eq!(bench.app.git(&stack, &["rev-parse", "HEAD"]), before, "the clone of the user stays as it is");
}

#[test]
fn a_paused_work_ends_its_step_and_goes_on_later() {
    let code = json!({ "step": "code", "summary": "One file" });
    let test = json!({ "name": "The total", "passes": true, "proves": "The total is 2" });
    let mut bench =
        Bench::new(
            Scenario::new()
                .turn(step("Code", |it| it.wait(800).edit_file("src/total.ts", "= 1", "= 2"), code))
                .turn(step("Tests", same, json!({ "step": "tests", "summary": "1 passes", "tests": [test] }))),
        );
    bench.start(&["code", "tests"]);
    bench.wait("code", StepState::Running);
    let pause = |on| Command::PauseWork { work: "work".into(), on };
    bench.window.command(pause(true)).unwrap();
    bench.wait("code", StepState::Done);
    assert_eq!((bench.work().step("tests").unwrap().state, bench.messages().len()), (StepState::Waiting, 1));
    bench.window.command(pause(false)).unwrap();
    bench.window.until("the end of the work", |window| window.replica.works.values().next()?.ended_at);
    assert_eq!(bench.work().step("tests").unwrap().result.as_ref().unwrap().tests.len(), 1);
}

#[test]
fn a_step_that_starts_again_two_times_in_a_row_has_all_the_words() {
    let code = json!({ "step": "code", "summary": "One file" });
    let cut = Plays::on("Step \"Code\"").edit_file("src/total.ts", "= 1", "= 5").hang();
    let next = step("Code", |it| it.edit_file("src/total.ts", "= 5", "= 2"), code);
    let mut bench = Bench::new(Scenario::new().turn(cut).turn(next));
    let thread = bench.start(&["code"]);
    bench.window.until("the first edit", |window| {
        let folder = window.replica.threads[&thread].cwd.clone()?;
        std::fs::read_to_string(folder.join(FILE.0)).ok().filter(|text| text.contains("= 5"))
    });
    for note in ["The total is 2", "Keep the name"] {
        let redo = Command::RedoStep { work: "work".into(), step: "code".into(), note: note.into() };
        bench.window.command(redo).unwrap();
    }
    bench.window.until("the end of the work", |window| window.replica.works.values().next()?.ended_at);
    let last = bench.messages().pop().unwrap();
    for part in [TICKET, "The total is 2", "Keep the name"] {
        assert!(last.contains(part), "{part} is not in {last}");
    }
    assert_eq!(bench.messages().len(), 2, "one message for the two");
}

#[test]
fn a_step_starts_again_when_claude_code_ignores_the_stop() {
    let result = json!({ "step": "code", "summary": "One file" });
    let next = Plays::on("The total is 2").edit_file("src/total.ts", "= 1", "= 2").mcp("app", "finish_step", result);
    let cut = Plays::on("Step \"Code\"").say("I look.").hang();
    let mut bench = Bench::new(Scenario::new().stubborn().turn(next).turn(cut));
    let thread = bench.start(&["code"]);
    let first = bench.window.until("the first text", |window| {
        let turn = window.replica.open.get(&thread)?.turns.values().next()?.id.clone();
        (window.story(&thread, &turn) == ["say I look."]).then_some(turn)
    });
    let redo = Command::RedoStep { work: "work".into(), step: "code".into(), note: "The total is 2".into() };
    bench.window.command(redo).unwrap();
    bench.window.until("the end of the work", |window| window.replica.works.values().next()?.ended_at);
    assert_eq!(bench.window.turn(&thread, &first).unwrap().state, TurnState::Stopped);
    assert_eq!(bench.app.claude.starts().len(), 2);
}

#[test]
fn a_step_that_the_user_stops_before_it_left_starts_with_the_whole_ticket() {
    let code = json!({ "step": "code", "summary": "One file" });
    let next = step("Code", |it| it.edit_file("src/total.ts", "= 1", "= 2"), code);
    let mut bench = Bench::new(Scenario::new().turn(next));
    let thread = bench.start(&["code"]);
    bench.window.command(Command::Stop { thread: thread.clone() }).unwrap();
    bench.wait("code", StepState::Stopped);
    bench.window.command(Command::Resume { thread }).unwrap();
    bench.window.until("the end of the work", |window| window.replica.works.values().next()?.ended_at);
    let messages = bench.messages();
    assert_eq!((messages.len(), bench.work().step("code").unwrap().runs), (1, 1), "{messages:#?}");
    assert!([TICKET, "Keep the name of the file"].iter().all(|part| messages[0].contains(part)), "{messages:#?}");
}

#[test]
fn a_step_that_the_user_stops_runs_again_with_the_whole_ticket() {
    let code = json!({ "step": "code", "summary": "One file" });
    let cut = Plays::on("Step \"Code\"").edit_file("src/total.ts", "= 1", "= 5").hang();
    let next = step("Code", |it| it.edit_file("src/total.ts", "= 5", "= 2"), code);
    let mut bench = Bench::new(Scenario::new().turn(cut).turn(next));
    let thread = bench.start(&["code"]);
    bench.window.until("the first edit", |window| {
        let folder = window.replica.threads[&thread].cwd.clone()?;
        std::fs::read_to_string(folder.join(FILE.0)).ok().filter(|text| text.contains("= 5"))
    });
    bench.window.command(Command::Stop { thread: thread.clone() }).unwrap();
    bench.wait("code", StepState::Stopped);
    let redo = Command::RedoStep { work: "work".into(), step: "code".into(), note: "The total is 2".into() };
    bench.window.command(redo).unwrap();
    bench.window.until("the end of the work", |window| window.replica.works.values().next()?.ended_at);
    let last = bench.messages().pop().unwrap();
    for part in [TICKET, "The total is 2"] {
        assert!(last.contains(part), "{part} is not in {last}");
    }
    let folder = bench.window.replica.threads[&thread].cwd.clone().unwrap();
    assert_eq!(std::fs::read_to_string(folder.join(FILE.0)).unwrap(), "export const total = 2;\n");
}
