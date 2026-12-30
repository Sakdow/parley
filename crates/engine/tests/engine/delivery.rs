//! The work of a thread from the files on the disk to the pull request on the forge.

use crate::{
    app::{App, Window},
    remote::{ME, Remote, SLUG},
};
use fake_claude::{Scenario, Turn as Plays};
use fake_gitea::PullSpec;
use protocol::*;
use serde_json::json;
use std::fs;

const FILE: (&str, &str) = ("src/total.ts", "export const total = 1;\n");

fn work() -> Scenario {
    let report = json!({ "items": [
        { "kind": "done", "title": "Le total vaut 2" }, { "kind": "not_done", "title": "Les tests" }] });
    Scenario::new().turn(
        Plays::new().edit_file("src/total.ts", "= 1", "= 2").mcp("app", "report_turn", report).say("The total is 2."),
    )
}

fn plan(window: &mut Window, thread: &ThreadId) -> DeliveryPlan {
    let Reply::Plan(plan) = window.ask(Query::Plan { thread: thread.clone() }).unwrap() else { panic!("no plan") };
    plan
}

fn delivery(window: &Window, thread: &ThreadId) -> Option<Delivery> {
    window.replica.open[thread].deliveries.values().next_back().cloned()
}

fn states(delivery: &Delivery) -> Vec<(DeliveryKind, DeliveryState)> {
    delivery.steps.iter().map(|step| (step.kind, step.state.clone())).collect()
}

#[test]
fn the_work_becomes_a_pull_request() {
    let app = App::new(work());
    let remote = Remote::new(&app, &[FILE]);
    let mut window = app.window();
    let workspace = window.workspace("Work", &[&remote.clone]);
    remote.connect(&mut window, 1);
    let repo = window.repo("app");
    let thread = window.thread(&workspace, vec![Subject::Repo { repo: repo.clone() }]);
    let turn = window.send(&thread, "Corrige le total");
    window.end(&thread, &turn);
    window.until("the files of the turn", |w| (!w.turn(&thread, &turn)?.changed.is_empty()).then_some(()));
    fs::write(remote.clone.join("notes.txt"), "mine\n").unwrap();

    let mut plan = plan(&mut window, &thread);
    let proposed = &plan.repos[0];
    assert_eq!(proposed.files, ["src/total.ts"], "the file of the user stays out of the commit");
    assert_eq!((proposed.base.as_str(), proposed.commit.as_deref()), ("main", Some("Corrige le total")));
    assert!(proposed.branch.starts_with("wip/corrige-le-total-"), "{}", proposed.branch);
    assert_eq!(proposed.pull.as_ref().unwrap().body, "- Le total vaut 2\n\nNot done yet\n\n- Les tests");
    assert_eq!((&*plan.risks, plan.tested), (&[DeliveryRisk::NotTested { repo }][..], None));
    assert_eq!(remote.gitea.writes().len(), 0, "a plan sends nothing");

    let branch = "fix/total".to_string();
    plan.repos[0] = RepoDelivery {
        branch: branch.clone(),
        commit: Some("fix: correct the total".into()),
        pull: Some(PullDraft { title: "fix: correct the total".into(), body: "Le total vaut 2.".into() }),
        ..plan.repos[0].clone()
    };
    window.command(Command::Deliver(plan)).unwrap();
    let delivery = window.until("the pull request", |window| {
        let delivery = delivery(window, &thread)?;
        (delivery.steps[2].state == DeliveryState::Done).then_some(delivery)
    });
    assert_eq!(
        states(&delivery)[..3],
        [DeliveryKind::Commit, DeliveryKind::Push, DeliveryKind::Pull].map(|kind| (kind, DeliveryState::Done))
    );
    let tip = remote.tip(&app, &branch);
    assert_eq!(app.git(&remote.clone, &["rev-parse", "HEAD"]), tip);
    assert_eq!(
        app.git(&remote.clone, &["show", "--format=%s", "--name-only", "HEAD"]),
        "fix: correct the total\n\nsrc/total.ts"
    );
    assert_eq!(app.git(&remote.clone, &["status", "--short"]), "?? notes.txt");
    let pull = window.until("the pull request in Reviews", |window| {
        window.replica.pulls.values().find(|pull| pull.head.branch == branch).cloned()
    });
    assert_eq!((pull.title.as_str(), pull.mine, pull.slug.as_str()), ("fix: correct the total", true, SLUG));
    assert_eq!(delivery.steps[2].detail, pull.url);
}

#[test]
fn a_file_with_a_new_name_is_one_file_in_the_plan() {
    let app = App::new(Scenario::new().turn(Plays::on("Rename").run("git mv src/total.ts src/sum.ts").say("Done.")));
    let folder = app.repo("app", &[("src/total.ts", "export const total = 1;\nexport const half = 0.5;\n")]);
    let mut window = app.window();
    let workspace = window.workspace("Work", &[&folder]);
    let thread = window.thread(&workspace, vec![Subject::Repo { repo: window.repo("app") }]);
    let turn = window.send(&thread, "Rename the file");
    window.end(&thread, &turn);
    window.until("the files of the turn", |w| (!w.turn(&thread, &turn)?.changed.is_empty()).then_some(()));
    let plan = plan(&mut window, &thread);
    assert_eq!((&*plan.repos[0].files, plan.repos[0].moved), (&["src/sum.ts".into(), "src/total.ts".into()][..], 1));
}

#[test]
fn a_turn_that_changes_files_without_a_report_asks_claude_for_it() {
    let report = |title: &str| json!({ "items": [{ "kind": "done", "title": title }] });
    let scenario = Scenario::new()
        .turn(Plays::on("Corrige").edit_file("src/total.ts", "= 1", "= 2").say("The total is 2."))
        .turn(Plays::on("report_turn").mcp("app", "report_turn", report("Le total vaut 2")))
        .turn(Plays::on("Explique").say("It adds the lines."))
        .turn(Plays::on("report_turn").mcp("app", "report_turn", report("Rien")));
    let app = App::new(scenario);
    let folder = app.repo("app", &[FILE]);
    let mut window = app.window();
    let workspace = window.workspace("Work", &[&folder]);
    let thread = window.thread(&workspace, vec![Subject::Repo { repo: window.repo("app") }]);
    let turn = window.send(&thread, "Corrige le total");
    let ended = window.end(&thread, &turn);
    assert_eq!(ended.report.first().map(|item| item.title.as_str()), Some("Le total vaut 2"));
    let turn = window.send(&thread, "Explique");
    let ended = window.end(&thread, &turn);
    assert!(ended.report.is_empty(), "a turn that changes no file needs no report: {:?}", ended.report);
}

#[test]
fn claude_receives_the_checks_that_failed() {
    let app = App::new(Scenario::new().turn(Plays::new().say("The tests pass now.")));
    let remote = Remote::new(&app, &[FILE]);
    let mut window = app.window();
    let workspace = window.workspace("Work", &[&remote.clone]);
    let spec = PullSpec::new(SLUG, 3, "fix: correct the total", ME).branches("fix/total", "main");
    let spec = spec.check("lint", "success", "").check("tests", "failure", "2 tests fail in total.test.ts");
    remote.gitea.add_pull(spec.job(Some("expected 3, found 2")));
    remote.connect(&mut window, 1);
    let failed = |pull: &&Pull| pull.checks.as_ref().is_some_and(|checks| checks.state == Some(CheckState::Failure));
    let pull = window.until("the checks", |window| window.replica.pulls.values().find(failed).map(|p| p.id.clone()));
    let thread = window.thread(&workspace, vec![Subject::Repo { repo: window.repo("app") }]);
    let turn = TurnId::new();
    window.command(Command::FixChecks { thread: thread.clone(), turn: turn.clone(), pull }).unwrap();
    let said = window.until("the message", |window| window.turn(&thread, &turn).map(|turn| turn.text.clone()));
    assert!(said.contains("- `tests`: 2 tests fail in total.test.ts") && said.contains("`fix/total`"), "{said}");
    assert!(!said.contains("lint"), "only the failed checks go: {said}");
    let log = said.split_once("Log: the file `").and_then(|(_, rest)| rest.split('`').next()).unwrap();
    assert_eq!(fs::read_to_string(log).unwrap(), "expected 3, found 2");
}

#[test]
fn a_second_delivery_goes_to_the_open_pull_request() {
    let app = App::new(work().turn(Plays::new().edit_file("src/total.ts", "= 2", "= 3").say("The total is 3.")));
    let remote = Remote::new(&app, &[FILE]);
    let mut window = app.window();
    let workspace = window.workspace("Work", &[&remote.clone]);
    remote.connect(&mut window, 1);
    let thread = window.thread(&workspace, vec![Subject::Repo { repo: window.repo("app") }]);
    for (text, count) in [("Corrige le total", 1), ("Encore", 2)] {
        let turn = window.send(&thread, text);
        window.end(&thread, &turn);
        window.until("the files of the turn", |w| (!w.turn(&thread, &turn)?.changed.is_empty()).then_some(()));
        let mut plan = plan(&mut window, &thread);
        plan.follow = false;
        let repo = &plan.repos[0];
        assert_eq!((repo.push, repo.pull.is_some()), (count == 2, count == 1), "the plan says what it sends");
        assert_eq!(repo.base, "main");
        let branch = repo.branch.clone();
        window.command(Command::Deliver(plan)).unwrap();
        let done = window.until("the end", |window| {
            let all = window.replica.open[&thread].deliveries.values();
            let ended: Vec<&Delivery> = all.filter(|delivery| !delivery.is_open()).collect();
            (ended.len() == count).then(|| ended[count - 1].clone())
        });
        let pull = (count == 1).then_some(DeliveryKind::Pull);
        let kinds = [DeliveryKind::Commit, DeliveryKind::Push].into_iter().chain(pull);
        assert_eq!(states(&done), kinds.map(|kind| (kind, DeliveryState::Done)).collect::<Vec<_>>());
        assert_eq!(app.git(&remote.clone, &["rev-parse", "HEAD"]), remote.tip(&app, &branch));
    }
    assert_eq!(remote.gitea.writes().len(), 1, "one pull request for the two deliveries");
}

#[test]
fn a_commit_can_stay_here_when_its_pull_request_is_open() {
    let app = App::new(work().turn(Plays::new().edit_file("src/total.ts", "= 2", "= 3").say("The total is 3.")));
    let remote = Remote::new(&app, &[FILE]);
    let mut window = app.window();
    let workspace = window.workspace("Work", &[&remote.clone]);
    remote.connect(&mut window, 1);
    let thread = window.thread(&workspace, vec![Subject::Repo { repo: window.repo("app") }]);
    let mut tip = String::new();
    for (text, count) in [("Corrige le total", 1), ("Encore", 2)] {
        let turn = window.send(&thread, text);
        window.end(&thread, &turn);
        window.until("the files of the turn", |w| (!w.turn(&thread, &turn)?.changed.is_empty()).then_some(()));
        let mut plan = plan(&mut window, &thread);
        plan.follow = false;
        plan.repos[0].push = false;
        let branch = plan.repos[0].branch.clone();
        window.command(Command::Deliver(plan)).unwrap();
        let done = window.until("the end", |window| {
            let all = window.replica.open[&thread].deliveries.values();
            let ended: Vec<&Delivery> = all.filter(|delivery| !delivery.is_open()).collect();
            (ended.len() == count).then(|| ended[count - 1].clone())
        });
        if count == 1 {
            tip = remote.tip(&app, &branch);
        } else {
            assert_eq!(states(&done), [(DeliveryKind::Commit, DeliveryState::Done)]);
            assert_eq!(remote.tip(&app, &branch), tip, "nothing left");
            assert_ne!(app.git(&remote.clone, &["rev-parse", "HEAD"]), tip);
        }
    }
}

/// The checks of a pull request can take an hour.
#[test]
fn a_delivery_leaves_while_the_checks_of_the_first_one_run() {
    let app = App::new(work().turn(Plays::new().edit_file("src/total.ts", "= 2", "= 3").say("The total is 3.")));
    let remote = Remote::new(&app, &[FILE]);
    let mut window = app.window();
    let workspace = window.workspace("Work", &[&remote.clone]);
    remote.connect(&mut window, 1);
    let thread = window.thread(&workspace, vec![Subject::Repo { repo: window.repo("app") }]);
    for (text, count) in [("Corrige le total", 1), ("Encore", 2)] {
        let turn = window.send(&thread, text);
        window.end(&thread, &turn);
        window.until("the files of the turn", |w| (!w.turn(&thread, &turn)?.changed.is_empty()).then_some(()));
        let plan = plan(&mut window, &thread);
        assert!(plan.follow, "the app follows the checks");
        let branch = plan.repos[0].branch.clone();
        window.command(Command::Deliver(plan)).unwrap();
        window.until("the checks", |window| {
            let all = window.replica.open[&thread].deliveries.values();
            let left = all.filter(|delivery| !delivery.is_sending()).count();
            (left == count).then_some(())
        });
        let first = window.replica.open[&thread].deliveries.values().next().unwrap();
        assert!(count == 2 || first.is_open(), "the checks of the first one run");
        assert_eq!(app.git(&remote.clone, &["rev-parse", "HEAD"]), remote.tip(&app, &branch));
        assert_eq!(
            app.git(&remote.clone, &["show", "HEAD:src/total.ts"]),
            format!("export const total = {};", count + 1)
        );
    }
    assert_eq!(remote.gitea.writes().len(), 1, "one pull request for the two deliveries");
}

#[test]
fn the_plan_says_the_risks() {
    let app = App::new(
        Scenario::new().turn(
            Plays::new()
                .write_file("src/total.ts", "export const total = 3;\n")
                .write_file("src/key.ts", &format!("export const key = \"ghp_{}\";\n", "a1B2".repeat(9))),
        ),
    );
    let remote = Remote::new(&app, &[FILE]);
    let mut window = app.window();
    let workspace = window.workspace("Work", &[&remote.clone]);
    remote.connect(&mut window, 1);
    let repo = window.repo("app");
    let thread = window.thread(&workspace, vec![Subject::Repo { repo: repo.clone() }]);
    let turn = window.send(&thread, "Change it");
    window.end(&thread, &turn);
    window.until("the files of the turn", |w| (w.turn(&thread, &turn)?.changed.len() == 2).then_some(()));
    // Another person changes the same line of the base.
    remote.write_base(&app, &[("src/total.ts", "export const total = 4;\n")]);
    app.git(&remote.clone, &["fetch", "-q"]);

    let risks = plan(&mut window, &thread).risks;
    let secret = DeliveryRisk::Secret { repo: repo.clone(), path: "src/key.ts".into(), line: 1, what: "token".into() };
    let conflict = DeliveryRisk::Conflict { repo: repo.clone(), paths: vec!["src/total.ts".into()] };
    assert_eq!(risks, [DeliveryRisk::NotTested { repo }, secret, conflict]);
    assert!(!app.git(&remote.clone, &["for-each-ref"]).contains("app-plans"), "the plan leaves nothing");
}

#[test]
fn a_step_that_fails_stops_the_delivery_and_says_why() {
    let app = App::new(work());
    let remote = Remote::new(&app, &[FILE]);
    let mut window = app.window();
    let workspace = window.workspace("Work", &[&remote.clone]);
    remote.connect(&mut window, 1);
    let thread = window.thread(&workspace, vec![Subject::Repo { repo: window.repo("app") }]);
    let turn = window.send(&thread, "Corrige le total");
    window.end(&thread, &turn);
    let plan = plan(&mut window, &thread);
    fs::rename(app.path("forge"), app.path("away")).unwrap();
    window.command(Command::Deliver(plan)).unwrap();
    let delivery = window.until("the end", |window| delivery(window, &thread).filter(|delivery| !delivery.is_open()));
    let states = states(&delivery);
    assert_eq!(states[0], (DeliveryKind::Commit, DeliveryState::Done));
    let DeliveryState::Failed { reason } = &states[1].1 else { panic!("{states:?}") };
    assert!(!reason.is_empty());
    assert!(matches!(&delivery.steps[1].failure, Some(DeliveryFailure::Git { output }) if !output.is_empty()));
    assert_eq!(states[2].1, DeliveryState::Waiting);
    assert_eq!(remote.gitea.writes().len(), 0);
}

#[test]
fn a_submodule_goes_first_and_its_parent_points_to_the_new_commit() {
    let app = App::new(Scenario::new().turn(Plays::new().edit_file("app/src/total.ts", "= 1", "= 2")));
    let remote = Remote::new(&app, &[FILE]);
    let stack = app.repo("stack", &[("README.md", "The stack.\n")]);
    app.git(&stack, &["submodule", "--quiet", "add", &format!("git@forge.test:{SLUG}.git"), "app"]);
    app.git(&stack, &["commit", "-q", "-m", "feat: add the app"]);
    let mut window = app.window();
    let workspace = window.workspace("Work", &[&stack.join("app"), &stack]);
    remote.connect(&mut window, 1);
    let (parent, child) = (window.repo("stack"), window.repo("app"));
    let subjects = vec![Subject::Repo { repo: parent.clone() }, Subject::Repo { repo: child.clone() }];
    let thread = window.thread(&workspace, subjects);
    let turn = window.send(&thread, "Change the total");
    window.end(&thread, &turn);

    let mut plan = plan(&mut window, &thread);
    let order: Vec<&RepoId> = plan.repos.iter().map(|repo| &repo.repo).collect();
    assert_eq!(order[0], &child, "{plan:#?}");
    assert_eq!(plan.repos[0].parent.as_ref(), Some(&parent));
    plan.repos.truncate(1);
    plan.follow = false;
    window.command(Command::Deliver(plan)).unwrap();
    let delivery = window.until("the end", |window| delivery(window, &thread).filter(|delivery| !delivery.is_open()));
    assert!(delivery.steps.iter().all(|step| step.state == DeliveryState::Done), "{delivery:#?}");
    let head = app.git(&stack.join("app"), &["rev-parse", "HEAD"]);
    assert!(app.git(&stack, &["ls-tree", "HEAD", "app"]).contains(&head), "the parent has the new commit");
}
