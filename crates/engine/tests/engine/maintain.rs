//! The session that watches the errors of the app.

use crate::app::{App, Window, until};
use fake_claude::{Scenario, Turn as Plays};
use protocol::*;
use serde_json::json;

const SOURCE: (&str, &str) = ("crates/store/src/write.rs", "fn commit() {}\n");

fn report(code: &str) -> FaultReport {
    FaultReport {
        code: code.into(),
        message: "The commit failed".into(),
        crash: false,
        process: Process::Window,
        file: SOURCE.0.into(),
        line: 1,
        build: "1.0.0-test".into(),
        spans: vec!["commit".into()],
        trail: vec!["send".into()],
        backtrace: (0..200).map(|frame| format!("store::frame_{frame}")).collect(),
        thread: None,
        count: 1,
        at: Timestamp::now(),
    }
}

fn study() -> Plays {
    Plays::new()
        .mcp(
            "app",
            "propose_fix",
            json!({ "cause": "The disk is full.", "change": "Keep 10 MB for the commit", "sure": "likely",
                    "diff": "--- a/crates/store/src/write.rs\n+++ b/crates/store/src/write.rs\n@@ -1 +1 @@\n-fn commit() {}\n+fn commit() { room(); }\n",
                    "test": "a_full_disk_keeps_the_commit" }),
        )
        .say("The disk is full.")
}

fn fault(window: &Window, code: &str) -> Option<Fault> {
    window.replica.faults.values().find(|fault| fault.last.code == code).cloned()
}

#[test]
fn an_error_is_studied_and_its_correction_waits_for_the_user() {
    let app = App::new(Scenario::new().turn(study()).turn(Plays::new().say("Nothing found.")));
    let source = app.repo("source", &[SOURCE]);
    let mut window = app.window();
    let workspace = window.workspace("Work", &[]);
    window.command(Command::ReportFault(report("store.commit"))).unwrap();
    let known = window.until("the error", |window| fault(window, "store.commit"));
    assert_eq!(known.state, FaultState::New, "nobody reads it before the link");
    assert_eq!(app.claude.starts().len(), 0);

    window.command(Command::LinkMaintainer { workspace, source }).unwrap();
    let studied = window
        .until("the study", |window| fault(window, "store.commit").filter(|fault| fault.state == FaultState::Studied));
    assert_eq!(studied.cure.as_ref().map(|cure| cure.cause.as_str()), Some("The disk is full."));
    let decision = window.until("the notice", |window| {
        let is = |d: &&Decision| d.kind == DecisionKind::FaultStudied { fault: studied.id.clone() } && d.is_open();
        window.replica.decisions.values().find(is).cloned()
    });
    let watcher = window.replica.threads[decision.thread.as_ref().unwrap()].clone();
    assert_eq!(watcher.kind, ThreadKind::Maintain);
    let asked = app.asked().remove(0);
    let whole = report("store.commit").backtrace.iter().all(|frame| asked.contains(&format!("\n  {frame}\n")));
    assert!(whole && asked.contains("The commit failed"), "{asked}");
    let args = app.claude.starts().remove(0);
    assert!(
        args.windows(3).any(|tools| tools == ["Edit", "Write", "NotebookEdit"]),
        "the study writes no file: {args:?}"
    );
    assert!(args.iter().any(|arg| arg.contains(r#""disableAllHooks":true"#)), "no hook of the project runs: {args:?}");

    window.command(Command::ReportFault(report("store.commit"))).unwrap();
    window.until("the count", |window| (fault(window, "store.commit")?.count == 2).then_some(()));
    window.command(Command::ReportFault(report("map.read"))).unwrap();
    let other = window.until("the second study", |window| {
        fault(window, "map.read").filter(|fault| fault.state == FaultState::Studied)
    });
    assert_eq!(other.cure, None, "Claude found no cause");

    let thread = ThreadId::new();
    window.command(Command::FixFault { fault: studied.id.clone(), thread: thread.clone() }).unwrap();
    let fixing = fault(&window, "store.commit").unwrap();
    assert_eq!((fixing.state, fixing.thread), (FaultState::Fixing, Some(thread.clone())));
    assert!(!window.replica.decisions[&decision.id].is_open());
    assert_eq!(window.replica.threads[&thread].title, "Keep 10 MB for the commit");
    let asked = until("the correction", || app.asked().into_iter().find(|text| text.starts_with("Correct the error")));
    let parts =
        ["The disk is full.", "Keep 10 MB for the commit", "a_full_disk_keeps_the_commit", "+fn commit() { room(); }"];
    assert!(parts.iter().all(|part| asked.contains(part)), "{asked}");
}

#[test]
fn an_ignored_error_is_not_studied() {
    let app = App::new(Scenario::new().turn(study()));
    let source = app.repo("source", &[SOURCE]);
    let mut window = app.window();
    let workspace = window.workspace("Work", &[]);
    window.command(Command::ReportFault(report("store.commit"))).unwrap();
    let id = window.until("the error", |window| fault(window, "store.commit")).id;
    window.command(Command::IgnoreFault { fault: id, ignored: true }).unwrap();
    window.command(Command::LinkMaintainer { workspace, source }).unwrap();
    window.until("the source", |window| window.replica.settings.maintainer.as_ref()?.repo.clone());
    assert_eq!(fault(&window, "store.commit").unwrap().state, FaultState::Ignored);
    assert_eq!(app.claude.starts().len(), 0);
}
