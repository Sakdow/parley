//! The last hours of the agents, minute by minute.

use super::{
    MINUTE, ago,
    threads::{Script, repo, thread},
};
use crate::Demo;
use protocol::*;
use serde_json::json;

/// What an agent does from a minute to another one before now, with the target of each step.
struct Spell(i64, i64, ToolVerb, &'static str);

const WRITES: [Spell; 6] = [
    Spell(96, 88, ToolVerb::Read, "export/page.ts"),
    Spell(86, 80, ToolVerb::Search, "renderTable"),
    Spell(76, 48, ToolVerb::Edit, "export/table.ts"),
    Spell(44, 40, ToolVerb::Run, "npm test -- export"),
    Spell(34, 14, ToolVerb::Edit, "export/page.ts"),
    Spell(8, 0, ToolVerb::Run, "npm test -- export"),
];
const READS: [Spell; 3] = [
    Spell(100, 92, ToolVerb::Search, "exportPage"),
    Spell(90, 74, ToolVerb::Read, "pages/open.ts"),
    Spell(72, 70, ToolVerb::Fetch, "The format of a page"),
];
const PROVES: [Spell; 3] = [
    Spell(60, 52, ToolVerb::Read, "docs/checks.md"),
    Spell(50, 36, ToolVerb::Write, "export/page.test.ts"),
    Spell(30, 1, ToolVerb::Run, "npm test -- export/page"),
];

struct Day<'a> {
    demo: &'a mut Demo,
    turn: Turn,
    step: u32,
}

impl Day<'_> {
    fn put(&mut self, at: Timestamp, tool: ToolStep) {
        self.step += 1;
        self.demo.put(Change::Step(Step {
            id: format!("{}_day{}", self.turn.id, self.step).into(),
            thread: self.turn.thread.clone(),
            turn: self.turn.id.clone(),
            index: 1_000 + self.step,
            at,
            body: StepBody::Tool(tool),
        }));
    }

    fn tool(&self, call: String, verb: ToolVerb, target: &str) -> ToolStep {
        ToolStep {
            call,
            name: "Tool".into(),
            verb,
            target: target.into(),
            input: json!({ "target": target }),
            output: Some(Blob::inline("Done")),
            state: ToolState::Done,
            ended_at: None,
            parent: None,
            cause: None,
            background: false,
            stopped: false,
            resumes: None,
        }
    }

    /// Claude starts an agent. `until` is empty for one that still works.
    fn agent(&mut self, call: &str, name: &str, kind: &str, from: i64, until: Option<i64>) {
        let input = json!({ "description": name, "subagent_type": kind, "prompt": name });
        let state = if until.is_some() { ToolState::Done } else { ToolState::Running };
        let output = until.map(|_| Blob::inline("The page exports with its tables."));
        let tool = self.tool(call.into(), ToolVerb::Agent, name);
        let (name, ended_at) = ("Task".into(), until.map(|until| ago(until * MINUTE)));
        self.put(ago(from * MINUTE), ToolStep { name, input, state, output, ended_at, background: true, ..tool });
    }

    /// Some minutes have more steps than others, and one of them in twenty fails.
    fn work(&mut self, by: Option<&str>, spells: &[Spell], later: i64) {
        for Spell(from, until, verb, target) in spells {
            for minute in (until + later..=from + later).rev() {
                for step in 0..1 + (minute * 7 + from) % 5 / 2 {
                    let at = ago(minute * MINUTE - step * 9_000);
                    let call = format!("day_{}_{}", self.turn.thread, self.step);
                    let state = if minute % 20 == 9 && step == 0 { ToolState::Failed } else { ToolState::Done };
                    let ended_at = Some(Timestamp(at.0 + 2_000));
                    let tool = self.tool(call, *verb, target);
                    self.put(at, ToolStep { parent: by.map(String::from), state, ended_at, ..tool });
                }
            }
        }
    }
}

fn day<'a>(demo: &'a mut Demo, thread: Thread, text: &str, from: i64, until: Option<i64>) -> Day<'a> {
    let id = thread.id.clone();
    let until = until.map(|until| until * MINUTE);
    Script::new(demo, thread).ask(Origin::You, text, from * MINUTE, until);
    let turn = demo.pages[&id].turns.last().cloned();
    Day { turn: turn.unwrap_or_else(|| unreachable!("the script asked")), demo, step: 0 }
}

/// Three agents share a task for an hour and a half, and a thread of the morning is over. `more` agents help them.
pub fn activity(demo: &mut Demo, more: usize) {
    let export = Thread {
        status: ThreadStatus::Working,
        activity: Activity::Thinking,
        launched: 2,
        ..thread("th_export", "Export a page as a file", vec![repo("repo_pages")], MINUTE)
    };
    let mut now = day(demo, export, "Export a page with its tables.", 102, None);
    now.work(None, &[Spell(102, 98, ToolVerb::Read, "export/README.md"), Spell(66, 62, ToolVerb::Read, "notes.md")], 0);
    now.agent("call_export_reader", "Read the export of today", "reader", 100, Some(69));
    now.work(Some("call_export_reader"), &READS, 0);
    now.agent("call_export_writer", "Write the export", "writer", 97, None);
    now.work(Some("call_export_writer"), &WRITES, 0);
    now.agent("call_export_tester", "Prove the export", "tester", 61, None);
    now.work(Some("call_export_tester"), &PROVES, 0);
    for number in 0..more {
        let call = format!("call_export_{number}");
        now.agent(&call, &format!("Export the page {number}"), "writer", 95, None);
        now.work(Some(&call), &WRITES, 0);
    }
    let links = thread("th_links", "Find the dead links", vec![repo("repo_pages")], 118 * MINUTE);
    let mut before = day(demo, links, "Find the links that go nowhere.", 230, Some(118));
    before.work(None, &[Spell(230, 226, ToolVerb::Read, "links.md")], 0);
    before.agent("call_links_reader", "Read each link", "reader", 226, Some(196));
    before.work(Some("call_links_reader"), &READS, 126);
    before.agent("call_links_writer", "Repair the links", "writer", 194, Some(120));
    before.work(Some("call_links_writer"), &WRITES[..4], 80);
}
