//! The states of a conversation that the scene of the afternoon does not show: a folder that moved, a plan that
//! runs.

use super::{
    HOUR, MINUTE, ago,
    threads::{Script, repo, thread},
};
use crate::Demo;
use protocol::*;
use serde_json::json;

/// In the Plan mode, Claude proposes a plan of four steps and waits for the user.
pub fn proposed_plan(demo: &mut Demo) {
    let thread = Thread {
        status: ThreadStatus::Waiting,
        activity: Activity::Asking,
        mode: Mode::Plan,
        ..thread("th_plan", "Moved folder", vec![repo("repo_nodes")], MINUTE)
    };
    let plan = "1. Add a command that changes the folder of a repository, in `protocol/src/command.rs`.\n\
        2. In the core, change the path of the repository, of its threads and of the maintainer.\n\
        3. In the engine, check the new folder with git. Look for a nearby folder with the same history.\n\
        4. In the window, offer the found folder on the failure card and in Settings.";
    let input = json!({ "plan": plan });
    Script::new(demo, thread)
        .ask(Origin::You, "Fix the moved folder error. I want to pick the new folder.", 3 * MINUTE, None)
        .tool("Read", ToolVerb::Read, "crates/engine/src/sessions/launch.rs", "88 lines")
        .tool("Read", ToolVerb::Read, "crates/core/src/thread/mod.rs", "402 lines")
        .say("Here is my plan. I change nothing until you approve it.")
        .step(StepBody::Tool(ToolStep {
            call: "call_plan".into(),
            name: PLAN_DONE.into(),
            verb: ToolVerb::Plan,
            target: String::new(),
            input: input.clone(),
            output: None,
            state: ToolState::Running,
            ended_at: None,
            parent: None,
            cause: None,
            background: false,
        }));
    let kind = DecisionKind::Permission {
        call: "call_plan".into(),
        tool: PLAN_DONE.into(),
        verb: ToolVerb::Plan,
        target: String::new(),
        input,
        rule: None,
    };
    demo.put(Change::Decision(Decision {
        id: "dec_plan".into(),
        workspace: "ws_support".into(),
        thread: Some("th_plan".into()),
        turn: Some("th_plan_t0".into()),
        kind,
        created_at: ago(MINUTE),
        answer: None,
        answered_at: None,
        expired: false,
    }));
}

/// Claude follows a plan of four items and runs the tests of the second one.
pub fn live(demo: &mut Demo) {
    let thread = Thread {
        status: ThreadStatus::Working,
        activity: Activity::Running { command: "cargo test".into() },
        ..thread("th_live", "Copy a message", vec![repo("repo_nodes")], MINUTE)
    };
    let todos = [
        ("Make your messages selectable", "completed"),
        ("Copy button on your messages", "completed"),
        ("Test the copy in the test window", "in_progress"),
        ("Copy button on Claude’s texts", "pending"),
    ];
    let todos: Vec<_> = todos.iter().map(|(content, status)| json!({ "content": content, "status": status })).collect();
    Script::new(demo, thread)
        .ask(Origin::You, "I can’t copy a message that I sent. I need to.", 2 * MINUTE + 14_000, None)
        .step(StepBody::Tool(ToolStep {
            call: "call_live_plan".into(),
            name: "TodoWrite".into(),
            verb: ToolVerb::Plan,
            target: String::new(),
            input: json!({ "todos": todos }),
            output: Some(Blob::inline("Todos have been modified")),
            state: ToolState::Done,
            ended_at: Some(ago(2 * MINUTE)),
            parent: None,
            cause: None,
            background: false,
        }))
        .tool("Edit", ToolVerb::Edit, "crates/window/src/words.rs", "+38 −0")
        .tool("Edit", ToolVerb::Edit, "crates/window/src/thread/draw.rs", "+71 −22")
        .say("I run the copy test in the test window.")
        .call("Bash", ToolVerb::Run, "cargo test -p window --test copy", None, None);
}

/// Two messages wait for the end of the turn of `live`.
pub fn queued(demo: &mut Demo) {
    live(demo);
    let texts = ["Do the same for Claude’s answers, copying the Markdown.", "Run clippy and all the tests."];
    for (at, text) in (1..).zip(texts) {
        demo.put(Change::Turn(Turn {
            id: format!("th_live_q{at}").into(),
            thread: "th_live".into(),
            index: at,
            origin: Origin::You,
            text: text.into(),
            attachments: Vec::new(),
            state: TurnState::Queued,
            sent: false,
            started_at: ago(MINUTE / i64::from(at)),
            ended_at: None,
            usage: None,
            report: Vec::new(),
            changed: Vec::new(),
            checkpoint: None,
            failure: None,
            reply: None,
        }));
    }
}

/// Clippy fails in the middle of a turn. Its output is longer than the head that the step keeps.
pub fn failed_command(demo: &mut Demo) {
    let thread = Thread {
        status: ThreadStatus::Working,
        activity: Activity::Editing { files: 1 },
        ..thread("th_failed", "Copy the answers", vec![repo("repo_nodes")], MINUTE)
    };
    let checking: String = (1..=30).map(|n| format!("    Checking crate-{n:02} v0.1.0\n")).collect();
    let errors = "error: used `unwrap()` on an `Option` value
   --> crates/window/src/thread/draw.rs:231:18
    |
231 |         let text = self.sent.get(&turn.id).unwrap();
    |                    ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
    = help: return early with `let ... else`
error: could not compile `window` (lib) due to 2 previous errors";
    let whole = format!("Exit code 101\n{checking}{errors}");
    demo.twist.blobs.insert("blob_clippy".into(), whole.clone());
    let head: String = whole.lines().take(8).map(|line| format!("{line}\n")).collect();
    Script::new(demo, thread)
        .ask(Origin::You, "Copy Claude’s answers too, as Markdown.", 3 * MINUTE + 2_000, None)
        .say("The copy test passes. I run fmt and clippy.")
        .tool("Bash", ToolVerb::Run, "cargo test -p window --test copy", "test result: ok. 2 passed")
        .tool("Bash", ToolVerb::Run, "cargo fmt --check", "")
        .step(StepBody::Tool(ToolStep {
            call: "call_clippy".into(),
            name: "Bash".into(),
            verb: ToolVerb::Run,
            target: "cargo clippy -p window -- -D warnings".into(),
            input: json!({ "command": "cargo clippy -p window -- -D warnings" }),
            output: Some(Blob { head, bytes: whole.len() as u64, hash: Some("blob_clippy".into()), cut: false }),
            state: ToolState::Failed,
            ended_at: Some(ago(MINUTE)),
            parent: None,
            cause: None,
            background: false,
        }))
        .say("Clippy rejects an unwrap in draw.rs. I replace it with a let else.")
        .call("Edit", ToolVerb::Edit, "crates/window/src/thread/draw.rs", None, None);
}

/// The folder of `pages` is gone. The message of the thread did not leave, and `pages-v2` has the same history.
pub fn moved(demo: &mut Demo) {
    let thread = Thread {
        cwd: Some("/home/you/dev/pages".into()),
        ..thread("th_moved", "Search pagination", vec![repo("repo_pages")], 3 * MINUTE)
    };
    Script::new(demo, thread)
        .ask(Origin::You, "Add pagination to the search.", HOUR, Some(HOUR - 9 * MINUTE))
        .say("The search now returns 20 results per page, with a cursor.");
    let refusal = Refusal::new(RefusalCode::NotFound, "the folder /home/you/dev/pages does not exist");
    demo.put(Change::Turn(Turn {
        id: "th_moved_t1".into(),
        thread: "th_moved".into(),
        index: 1,
        origin: Origin::You,
        text: "Add a test for the last page.".into(),
        attachments: Vec::new(),
        state: TurnState::Failed { reason: TurnFailure::NotSent(refusal.clone()).to_string() },
        sent: true,
        started_at: ago(3 * MINUTE),
        ended_at: Some(ago(3 * MINUTE)),
        usage: None,
        report: Vec::new(),
        changed: Vec::new(),
        checkpoint: None,
        failure: Some(TurnFailure::NotSent(refusal)),
        reply: None,
    }));
    demo.twist.moved = Some(("repo_pages".into(), vec!["/home/you/dev/pages-v2".into()]));
}

/// The user started a message in the thread of the README and went to another thread.
pub fn drafted(demo: &mut Demo) {
    let Some(thread) = demo.state.threads.get(&"th_readme".into()).cloned() else { return };
    let text = "Add a case with a cursor too.\nKeep the tone of the rest of the README.".into();
    let draft = Draft { text, at: ago(20 * MINUTE) };
    demo.put(Change::Thread(Thread { draft: Some(draft), ..thread }));
}
