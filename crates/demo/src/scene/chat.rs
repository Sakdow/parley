//! The states of a conversation that the scene of the afternoon does not show: a folder that moved, a plan that
//! runs.

use super::{
    DAY, HOUR, MINUTE, ago,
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
            stopped: false,
            resumes: None,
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
        before: Vec::new(),
        next: None,
    }));
}

impl Demo {
    /// Claude is signed out in the middle of a conversation.
    pub fn signed_out() -> Self {
        let mut demo = Self::new();
        chairs(&mut demo, SIGNED_OUT);
        demo.claude.login = Login::Out;
        demo
    }

    /// Claude Code stopped by itself in the middle of a conversation.
    pub fn stopped_alone() -> Self {
        let mut demo = Self::new();
        chairs(&mut demo, "Claude Code stopped by itself (AbortError)");
        demo
    }

    /// A conversation without a repository, where Claude writes a letter.
    pub fn letter() -> Self {
        let mut demo = Self::new();
        letter(&mut demo);
        demo
    }
}

/// A conversation without a repository: the user wants a letter, and Claude writes it.
fn letter(demo: &mut Demo) {
    let thread = Thread {
        cwd: None,
        fill: Some(ContextFill { used: 4_000, size: 200_000 }),
        ..thread("th_letter", "Letter to the club", Vec::new(), DAY)
    };
    let letter = "## The room stays closed on Tuesdays\n\nHello,\n\nThe room of the club is closed since Tuesday the \
                  8th. Two groups came for nothing, and nobody answers the phone.\n\nCan you tell us before Friday when \
                  it opens again? We can move the lesson if we know it three days before.\n\nThank you.";
    Script::new(demo, thread)
        .ask(
            Origin::You,
            "Write a short letter to the club. The room is closed on Tuesdays, and nobody told us.",
            DAY + MINUTE,
            Some(DAY),
        )
        .say(letter);
}

/// The last turn of this conversation failed for this reason.
fn chairs(demo: &mut Demo, reason: &str) {
    let status = ThreadStatus::Failed { reason: reason.into() };
    let thread = Thread {
        cwd: None,
        status,
        fill: Some(ContextFill { used: 4_000, size: 200_000 }),
        ..thread("th_chairs", "Chairs for the concert", Vec::new(), HOUR)
    };
    let mut script = Script::new(demo, thread);
    script
        .ask(Origin::You, "How many chairs go in the hall with an aisle of 1.20 m?", 2 * HOUR, Some(2 * HOUR - MINUTE))
        .say("It takes 14 rows of 12 chairs, so 168 chairs. The aisle stays free up to the door.");
    script.ask(Origin::You, "And with two aisles?", HOUR + MINUTE, Some(HOUR)).fails(reason);
}

/// The same kind of conversation, with a question that waits in the message box.
pub fn trip(demo: &mut Demo) {
    let thread = Thread {
        cwd: None,
        status: ThreadStatus::Waiting,
        activity: Activity::Asking,
        fill: Some(ContextFill { used: 9_000, size: 200_000 }),
        ..thread("th_trip", "Train to the coast", Vec::new(), 2 * HOUR)
    };
    Script::new(demo, thread)
        .ask(
            Origin::You,
            "We go to the coast by train with two children, in April. Never more than 4 hours in one train.",
            2 * HOUR + MINUTE,
            None,
        )
        .say(
            "It works in two days, with a night on the way. The longest train takes 3 h 40.\n\n\
             | Day | Train | Time | What the children do | What can go wrong |\n|---|---|---|---|---|\n\
             | Friday | From home to the old town, without a change | 3 h 40 | There is a car for the families, with \
             games and a place to sleep | The seats of this car go fast, so buy them in February |\n\
             | Saturday | From the old town to the coast, with one change of 25 minutes | 2 h 50 | A picnic at the \
             station of the change | The second train does not wait for the first one |",
        );
    let choices = [
        ("Near the lake (Recommended)", "Two trains on the first day, only one on the second."),
        ("In the old town, a shorter day", "3 h 10 on the first day, about 6 h on the second."),
        ("With a sleeping car", "One night in the train, and no hotel."),
    ];
    let choices = choices.map(|(label, detail)| Choice { label: label.into(), detail: detail.into() });
    demo.put(Change::Decision(Decision {
        id: "dec_trip".into(),
        workspace: "ws_support".into(),
        thread: Some("th_trip".into()),
        turn: Some("th_trip_t0".into()),
        kind: DecisionKind::Question { text: "Where do you sleep?".into(), choices: choices.into(), many: false },
        created_at: ago(2 * HOUR),
        answer: None,
        answered_at: None,
        expired: false,
        before: Vec::new(),
        next: None,
    }));
}

/// Claude follows a plan of four items and runs the tests of the second one.
pub fn live(demo: &mut Demo) {
    let thread = Thread {
        status: ThreadStatus::Working,
        busy_since: Some(ago(4 * MINUTE)),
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
            stopped: false,
            resumes: None,
        }))
        .tool("Edit", ToolVerb::Edit, "crates/window/src/words.rs", "+38 −0")
        .tool("Edit", ToolVerb::Edit, "crates/window/src/thread/draw.rs", "+71 −22")
        .say("I run the copy test in the test window.")
        .call("Bash", ToolVerb::Run, "cargo test -p window --test copy", None, None);
}

/// The user follows the thread in the Claude app, and its second message comes from there.
pub fn remote(demo: &mut Demo) {
    let thread = Thread {
        remote: Remote::On { url: "https://claude.ai/code/session_demo".into() },
        ..thread("th_remote", "Flaky sync test", vec![repo("repo_nodes")], 9 * MINUTE)
    };
    Script::new(demo, thread)
        .ask(Origin::You, "The sync test fails one time in ten. Find out why.", 30 * MINUTE, Some(24 * MINUTE))
        .tool("Read", ToolVerb::Read, "crates/sync/tests/sync.rs", "212 lines")
        .say("The test reads the clock two times. When a second passes between the two reads, the dates differ.")
        .ask(Origin::Remote, "Use a fixed clock in the test and run it 50 times.", 12 * MINUTE, Some(9 * MINUTE))
        .tool("Edit", ToolVerb::Edit, "crates/sync/tests/sync.rs", "+6 −3")
        .say("The test uses a fixed clock now. It passed 50 times out of 50.");
}

/// Two messages wait for the end of the turn of `live`.
pub fn queued(demo: &mut Demo) {
    live(demo);
    let readme = Attachment::File { repo: "repo_nodes".into(), path: "README.md".into() };
    let messages = [
        ("Do the same for Claude’s answers, copying the Markdown.", Vec::new()),
        ("Run clippy and all the tests.", vec![readme]),
    ];
    for (at, (text, attachments)) in (1..).zip(messages) {
        demo.put(Change::Turn(Turn {
            id: format!("th_live_q{at}").into(),
            thread: "th_live".into(),
            index: at,
            origin: Origin::You,
            text: text.into(),
            attachments,
            state: TurnState::Queued,
            sent: false,
            during: false,
            started_at: ago(MINUTE / i64::from(at)),
            ended_at: None,
            usage: None,
            report: Vec::new(),
            changed: Vec::new(),
            checkpoint: None,
            failure: None,
            reply: None,
            summarized: false,
            step: None,
        }));
    }
}

/// Clippy fails in the middle of a turn. Its output is longer than the head that the step keeps.
pub fn failed_command(demo: &mut Demo) {
    let thread = Thread {
        status: ThreadStatus::Working,
        busy_since: Some(ago(4 * MINUTE)),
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
            output: Some(Blob { bytes: whole.len() as u64, hash: Some("blob_clippy".into()), ..Blob::inline(head) }),
            state: ToolState::Failed,
            ended_at: Some(ago(MINUTE)),
            parent: None,
            cause: None,
            background: false,
            stopped: false,
            resumes: None,
        }))
        .say("Clippy rejects an unwrap in draw.rs. I replace it with a let else.")
        .call("Edit", ToolVerb::Edit, "crates/window/src/thread/draw.rs", None, None);
}

/// The turn is over. A command goes on in the background, and Claude waits for its end.
pub fn waits(demo: &mut Demo) {
    let thread = Thread {
        launched: 1,
        busy_since: Some(ago(9 * MINUTE)),
        ..thread("th_waits", "Check the retry of the webhooks", vec![repo("repo_nodes")], 6 * MINUTE)
    };
    let command = "cd /home/you/dev/nodes && npm run test:all -- --retries 2";
    Script::new(demo, thread)
        .ask(Origin::You, "Run all the tests on the retry.", 9 * MINUTE, Some(6 * MINUTE))
        .tool("Edit", ToolVerb::Edit, "nodes/webhooks/retry.ts", "+6 −2")
        .step(StepBody::Tool(ToolStep {
            call: "call_all_tests".into(),
            name: "Bash".into(),
            verb: ToolVerb::Run,
            target: command.into(),
            input: json!({ "command": command, "description": "Run all the tests", "run_in_background": true }),
            output: None,
            state: ToolState::Running,
            ended_at: None,
            parent: None,
            cause: None,
            background: true,
            stopped: false,
            resumes: None,
        }))
        .say("All the tests run now. I give you the result when they end.");
}

/// Claude reads files outside the repositories: an image, a long text, and an image that the app did not keep.
pub fn read_files(demo: &mut Demo) {
    let line = |n| format!("{n:>6}\t12:{:02}:{:02} search: page {n} in {} ms\n", n / 60, n % 60, 20 + n * 7 % 90);
    let log: String = (1..=2_000).map(line).collect();
    demo.twist.blobs.insert("blob_log".into(), log.clone());
    let head = log.lines().take(90).collect::<Vec<_>>().join("\n");
    let log = Blob { bytes: log.len() as u64, hash: Some("blob_log".into()), ..Blob::inline(head) };
    let image = Blob { images: [crate::disk::OUTPUT_IMAGE.into()].into(), ..Blob::inline("") };
    Script::new(demo, thread("th_read", "Check the pipeline", vec![repo("repo_nodes")], 4 * MINUTE))
        .ask(
            Origin::You,
            "Compare /tmp/before.png and /tmp/after.png, then read the log.",
            6 * MINUTE,
            Some(4 * MINUTE),
        )
        .read("/tmp/before.png", Blob::inline(Blob::LOST_IMAGE))
        .read("/tmp/after.png", image)
        .read("/tmp/search.log", log)
        .say("The new drawing has one more step, and the log has no slow page.");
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
        during: false,
        started_at: ago(3 * MINUTE),
        ended_at: Some(ago(3 * MINUTE)),
        usage: None,
        report: Vec::new(),
        changed: Vec::new(),
        checkpoint: None,
        failure: Some(TurnFailure::NotSent(refusal)),
        reply: None,
        summarized: false,
        step: None,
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

/// Claude splits a slow task between four subagents. Two of them still work.
pub fn team(demo: &mut Demo) {
    let thread = Thread {
        status: ThreadStatus::Working,
        busy_since: Some(ago(4 * MINUTE)),
        activity: Activity::Thinking,
        ..thread("th_team", "Big files", vec![repo("repo_nodes")], MINUTE)
    };
    let (map, bench, tests, fix) = ("call_map", "call_bench", "call_tests", "call_fix");
    let agent = |call: &str| Member::Agent(call.into());
    let task = |text: &str| {
        format!(
            "{text}\n\nThe editor takes 2 s to show the first frame of a 40k-line file. Say what you find in two lines. Do not change files that another agent owns."
        )
    };
    Script::new(demo, thread)
        .ask(Origin::You, "Opening a 40k-line file takes 2 s. Find why and fix it. Split the work.", 6 * MINUTE, None)
        .tool("Read", ToolVerb::Read, "crates/editor/src/buffer.rs", "412 lines")
        .tool("Read", ToolVerb::Read, "crates/editor/src/open.rs", "96 lines")
        .task(None, "TaskCreate", json!({ "subject": "Find why a big file opens slowly" }), "Task #1 created successfully")
        .task(None, "TaskCreate", json!({ "subject": "Fix the first frame", "activeForm": "Fixing the first frame" }), "Task #2 created successfully")
        .task(None, "TaskCreate", json!({ "subject": "Run the tests of the editor" }), "Task #3 created successfully")
        .task(None, "TaskUpdate", json!({ "taskId": "1", "status": "completed" }), "Updated task #1 status")
        .task(None, "TaskUpdate", json!({ "taskId": "2", "status": "in_progress" }), "Updated task #2 status")
        .say("I start four agents. One maps the code path, one measures, one writes a test that fails, one fixes.")
        .agent(map, "Map the open path", "Explore", &task("Find the code path from a click on a file to its first frame."),
            Some("Found it: `load_text` reads all 40,000 lines before the first frame.\n\nThe call is in `crates/editor/src/buffer.rs`, line 88."))
        .agent(bench, "Bench big files", "general-purpose", &task("Measure the first frame at 1k, 10k and 40k lines."),
            Some("1.9 s at 40k lines, 40 ms at 1k. The time grows with the lines."))
        .agent(tests, "Test the first frame", "general-purpose", &task("Write a test that fails while the first frame takes more than 100 ms."), None)
        .agent(fix, "Fix load_text", "general-purpose", &task("Load the file in parts, so the first frame needs only the first screen."), None)
        .by(map, ToolVerb::Search, "fn load_text", Some("3 matches"))
        .by(map, ToolVerb::Read, "crates/editor/src/buffer.rs", Some("412 lines"))
        .says(map, "`load_text` reads the whole file before it returns.")
        .by(bench, ToolVerb::Run, "cargo build --release", Some("Finished in 31 s"))
        .by(bench, ToolVerb::Run, "open_bench 1k 10k 40k", Some("40 ms, 410 ms, 1.9 s"))
        .by(tests, ToolVerb::Write, "crates/editor/tests/big_file.rs", Some("64 lines"))
        .says(tests, "`a_big_file_opens_fast` is written. It fails at 1.9 s, as expected.")
        .by(tests, ToolVerb::Run, "cargo test -p editor --test big_file", None)
        .task(Some(fix), "TaskCreate", json!({ "subject": "Read load_text" }), "Task #1 created successfully")
        .task(Some(fix), "TaskCreate", json!({ "subject": "Load the file in parts", "activeForm": "Loading the file in parts" }), "Task #2 created successfully")
        .task(Some(fix), "TaskCreate", json!({ "subject": "Make a_big_file_opens_fast pass" }), "Task #3 created successfully")
        .task(Some(fix), "TaskUpdate", json!({ "taskId": "1", "status": "completed" }), "Updated task #1 status")
        .task(Some(fix), "TaskUpdate", json!({ "taskId": "2", "status": "in_progress" }), "Updated task #2 status")
        .by(fix, ToolVerb::Read, "crates/editor/src/buffer.rs", Some("412 lines"))
        .says(fix, "I read the file in parts of 4,000 lines. The first part comes before the first frame.")
        .by(fix, ToolVerb::Edit, "crates/editor/src/buffer.rs", None)
        .post(agent(map), None, PostKind::Fact, "`load_text` reads the whole file and splits every line before the first frame.", None)
        .post(agent(fix), Some(agent(map)), PostKind::Question, "Does anything else call `load_text`?", None)
        .post(agent(map), Some(agent(fix)), PostKind::Answer, "Two callers: the open path and the search index. The index needs every line.", Some(1))
        .post(agent(bench), None, PostKind::Report, "1k lines: 40 ms. 10k: 410 ms. 40k: 1.9 s.", None)
        .post(agent(tests), Some(agent(fix)), PostKind::Task, "`a_big_file_opens_fast` fails at 1.9 s. Make it pass under 100 ms.", None)
        .post(agent(fix), Some(Member::You), PostKind::Question, "Load the file in parts, or keep one read and colour only the lines on screen?", None);
}
