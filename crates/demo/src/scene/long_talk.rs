//! A conversation with all the kinds of tools: at work, paused, and with a summary of its context.

use super::{
    HOUR, MINUTE, ago,
    threads::{Script, repo, thread},
};
use crate::{Demo, Later};
use core_logic::{
    Fact,
    tools::{AppTool, NameThread},
};
use protocol::*;
use serde_json::{Value, json};
use std::{path::PathBuf, time::Duration};

impl Demo {
    /// A picture and a text of the disk, for a file that the user drops on a window.
    pub fn picture() -> PathBuf {
        PathBuf::from(crate::disk::ASSETS).join("pipeline.png")
    }

    pub fn note() -> PathBuf {
        PathBuf::from(crate::disk::ASSETS).join("readme.md")
    }

    /// The message of the user has a picture and a text.
    pub fn pictured() -> Self {
        let mut demo = Self::new();
        let mut script = Script::new(&mut demo, retries("th_picture", 44_000));
        script
            .ask(
                Origin::You,
                "This is the page of the held orders. Why is the last step empty?",
                5 * MINUTE,
                Some(MINUTE),
            )
            .with(|turn| {
                turn.attachments =
                    vec![Attachment::Image { path: Self::picture() }, Attachment::Path { path: Self::note() }]
            })
            .say("The last step shows its text only after the first answer of Orbit.");
        demo
    }

    /// Claude works. Each kind of tool, with what Claude gave to it and what it gave back.
    pub fn tools() -> Self {
        let mut demo = Self::new();
        let thread = Thread {
            status: ThreadStatus::Working,
            busy_since: Some(ago(2 * MINUTE)),
            activity: Activity::Running { command: "npm run lint".into() },
            ..retries("th_tools", 44_000)
        };
        let mut script = Script::new(&mut demo, thread);
        asked(&mut script, 2 * MINUTE, None);
        worked(&mut script);
        script.call("Bash", ToolVerb::Run, "npm run lint", None, None);
        demo
    }

    /// Claude gives a name to the conversation one second later.
    pub fn named_later() -> Self {
        let mut demo = Self::tools();
        let tool = AppTool::NameThread(NameThread { title: "Three tries for a held order".into() });
        let named = Fact::Tool { thread: "th_tools".into(), call: RequestId::new(), caller: None, tool };
        demo.after(Duration::from_secs(1), Later::Fact(Box::new(named)));
        demo
    }

    /// The user stopped Claude in the middle of its work.
    pub fn paused() -> Self {
        let mut demo = Self::new();
        let mut script = Script::new(&mut demo, retries("th_paused", 44_000));
        asked(&mut script, 2 * MINUTE, Some(MINUTE));
        script.with(|turn| turn.state = TurnState::Stopped);
        worked(&mut script);
        demo
    }

    /// Claude writes a summary of the context.
    pub fn summarizing() -> Self {
        let mut demo = Self::new();
        let thread = Thread {
            status: ThreadStatus::Working,
            busy_since: Some(ago(2_000)),
            activity: Activity::Quiet,
            ..retries("th_summary", 168_000)
        };
        let mut script = Script::new(&mut demo, thread);
        talked(&mut script);
        script.ask(Origin::You, "/compact", 2_000, None);
        demo
    }

    /// Claude has the older messages only in a summary.
    pub fn summarized() -> Self {
        let mut demo = Self::new();
        let mut script = Script::new(&mut demo, retries("th_summary", 24_000));
        talked(&mut script);
        script.ask(Origin::You, "/compact", 4 * MINUTE, Some(3 * MINUTE)).with(|turn| turn.summarized = true);
        script.ask(Origin::You, "Now write the note for the team.", 2 * MINUTE, Some(MINUTE));
        script.say("The note says when the client tries again, and what a person must do after the third time.");
        demo
    }
}

fn retries(id: &str, used: u32) -> Thread {
    Thread {
        fill: Some(ContextFill { used, size: 200_000 }),
        ..thread(id, "Retry the held orders", vec![repo("repo_nodes")], MINUTE)
    }
}

fn asked(script: &mut Script, from: i64, until: Option<i64>) {
    let text = "Orbit answers 409 while it holds an order. Try again some seconds later.";
    script.ask(Origin::You, text, from, until);
}

fn tool(name: &str, verb: ToolVerb, target: &str, input: Value, output: &str) -> StepBody {
    StepBody::Tool(ToolStep {
        call: format!("call_{name}_{target}"),
        name: name.into(),
        verb,
        target: target.into(),
        input,
        output: Some(Blob::inline(output)),
        state: ToolState::Done,
        ended_at: Some(ago(MINUTE)),
        parent: None,
        cause: None,
        background: false,
        stopped: false,
        resumes: None,
    })
}

fn worked(script: &mut Script) {
    let client = "export async function send(order: Order) {\n  const answer = await orbit.post(order);\n  if (!answer.ok) throw new OrbitError(answer);\n  return answer.body;\n}";
    let lines: String = client.lines().enumerate().map(|(at, line)| format!("{:>6}\t{line}\n", at + 1)).collect();
    let old = "  const answer = await orbit.post(order);\n  if (!answer.ok) throw new OrbitError(answer);";
    let new = "  const answer = await again(() => orbit.post(order), isHeld);\n  if (!answer.ok) throw new OrbitError(answer);";
    let test = "import { again } from './again';\n\ntest('tries a held order again', async () => {\n  const post = held(2);\n  await again(post, isHeld);\n  expect(post).toHaveBeenCalledTimes(3);\n});\n";
    let passed: String = (1..=16).map(|at| format!("ok {at} orbit/again.test.ts\n")).collect();
    script
        .say("I look for the place that reads the answer of Orbit.")
        .step(tool(
            "Grep",
            ToolVerb::Search,
            "orbit.post",
            json!({ "pattern": "orbit.post", "path": "orbit" }),
            "orbit/client.ts:2:  const answer = await orbit.post(order);\norbit/stock.ts:18:  await orbit.post(level);",
        ))
        .step(tool("Read", ToolVerb::Read, "orbit/client.ts", json!({ "file_path": "orbit/client.ts" }), &lines))
        .step(tool("Read", ToolVerb::Read, "orbit/stock.ts", json!({ "file_path": "orbit/stock.ts" }), &lines))
        .say("The client gives up at the first 409. I add a wait between the tries.")
        .step(tool(
            "Edit",
            ToolVerb::Edit,
            "orbit/client.ts",
            json!({ "file_path": "orbit/client.ts", "old_string": old, "new_string": new }),
            "The file orbit/client.ts has been updated.",
        ))
        .step(tool(
            "Write",
            ToolVerb::Write,
            "orbit/again.test.ts",
            json!({ "file_path": "orbit/again.test.ts", "content": test }),
            "File created.",
        ))
        .step(tool(
            "Bash",
            ToolVerb::Run,
            "npm test -- orbit",
            json!({ "command": "npm test -- orbit", "description": "Run the tests of the client" }),
            &format!("{passed}\n16 passed"),
        ));
}

/// Three exchanges, long enough to fill the page.
fn talked(script: &mut Script) {
    let talk = [
        (
            "Orbit answers 409 while it holds an order. Try again some seconds later.",
            "The client gives up at the first 409, so the order never leaves. I add three tries, with a wait of 2, 4 and 8 seconds between them.\n\nThe other errors stop at once, as they do today.",
        ),
        (
            "What happens after the third time?",
            "The order goes to the list of the orders that wait for a person. The page of the list says why, and it has a button that sends the order again.\n\n- The three tries take 14 seconds in all.\n- A new deployment does not lose a try: the count is in the database.",
        ),
        (
            "Do the same for the stock levels.",
            "The stock levels use the same function now. A level that is held for too long is not sent again: the next one replaces it.\n\nThe 16 tests pass.",
        ),
    ];
    for (at, (question, answer)) in (0..).zip(talk) {
        let from = HOUR - at * 10 * MINUTE;
        script.ask(Origin::You, question, from, Some(from - 3 * MINUTE));
        script.tool("Read", ToolVerb::Read, "orbit/client.ts", "96 lines");
        script.tool("Edit", ToolVerb::Edit, "orbit/client.ts", "ok");
        script.say(answer);
    }
}
