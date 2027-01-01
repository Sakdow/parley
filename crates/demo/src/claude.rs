use crate::{Demo, Later, scene};
use core_logic::{
    AgentFact, Fact,
    tools::{AppTool, ProposeFix},
};
use protocol::*;
use std::time::Duration;

const ANSWER: &str = "I’ll read the file, then answer.\n\nThe node now reads **all the parts** of the page. It strips the header of each one, then the text that two neighbors share.\n\n- Short pages do not change.\n- A page of 40 parts takes a single SQL query.\n\nThe integration tests remain. They start a Postgres in Docker.";

pub fn end(thread: &ThreadId, stopped: bool) -> Fact {
    let usage = Usage { input: 1_200, output: 640, cache_read: 41_000, cache_write: 900 };
    Fact::Agent {
        thread: thread.clone(),
        fact: AgentFact::TurnEnd { usage, stopped, error: None, alone: false, reply: Some(format!("said_{thread}")) },
    }
}

fn is_stop(later: &Later, of: &ThreadId) -> bool {
    let Later::Fact(fact) = later else { return false };
    matches!(&**fact, Fact::Agent { thread, fact: AgentFact::TurnEnd { stopped: true, .. } } if thread == of)
}

impl Demo {
    /// Plays a turn: a file to read, a text that arrives word by word, then the end.
    pub(crate) fn false_claude(&mut self, thread: ThreadId, turn: TurnId) {
        let origin = self.state.turns.get(&turn).map(|turn| turn.origin.clone());
        if let Some(Origin::Fault { fault }) = origin {
            return self.study(thread, turn, &fault);
        }
        if self.state.turns.get(&turn).is_some_and(|turn| turn.text.trim() == "/compact") {
            return self.summarize(&thread, turn);
        }
        let step = self.state.turns.get(&turn).and_then(|turn| turn.step.clone());
        let work = self.state.threads.get(&thread).and_then(|thread| self.state.works.get(thread.work.as_ref()?));
        if let Some(step) = step.and_then(|key| work?.step(&key).cloned()) {
            return self.play_step(thread, turn, &step);
        }
        // Claude Code ends the turn that the user stopped before it reads the next message.
        let stop = self.later.iter().find(|(_, later)| is_stop(later, &thread)).map(|(at, _)| at.since(self.now));
        let mut at = 200 + stop.unwrap_or_default().as_millis() as u64;
        let mut fact = |demo: &mut Self, wait: u64, fact: AgentFact| {
            at += wait;
            let fact = Fact::Agent { thread: thread.clone(), fact };
            demo.after(Duration::from_millis(at), Later::Fact(Box::new(fact)));
        };
        fact(self, 0, AgentFact::Took { turn: turn.clone(), after: None });
        let call = format!("call_{turn}");
        fact(
            self,
            200,
            AgentFact::ToolStart {
                call: call.clone(),
                name: "Read".into(),
                verb: ToolVerb::Read,
                target: "search/db.ts".into(),
                input: serde_json::json!({ "file_path": "search/db.ts" }),
                parent: None,
            },
        );
        fact(self, 600, AgentFact::ToolEnd { call, output: Blob::inline("96 lines"), state: ToolState::Done });

        let mut live = Duration::from_millis(at);
        for word in ANSWER.split_inclusive(' ') {
            live += Duration::from_millis(40);
            let text = Live::Text { thread: thread.clone(), turn: turn.clone(), text: word.into() };
            self.after(live, Later::Live(Box::new(text)));
        }
        live += Duration::from_millis(40);
        self.after(live, Later::Live(Box::new(Live::TextDone { thread: thread.clone(), turn })));
        let said = Fact::Agent { thread: thread.clone(), fact: AgentFact::Text { text: ANSWER.into(), parent: None } };
        self.after(live, Later::Fact(Box::new(said)));
        self.after(live + Duration::from_millis(40), Later::Fact(Box::new(end(&thread, false))));
    }

    /// Writes a summary of the context, long enough to see the line that reads the conversation.
    fn summarize(&mut self, thread: &ThreadId, turn: TurnId) {
        let claude = |fact| Fact::Agent { thread: thread.clone(), fact };
        let facts = [
            (200, claude(AgentFact::Took { turn, after: None })),
            (8_000, claude(AgentFact::Compacted)),
            (8_000, claude(AgentFact::Fill(ContextFill { used: 24_000, size: 200_000 }))),
            (8_000, end(thread, false)),
        ];
        for (at, fact) in facts {
            self.after(Duration::from_millis(at), Later::Fact(Box::new(fact)));
        }
    }

    /// Reads a file, then gives the result of the step.
    fn play_step(&mut self, thread: ThreadId, turn: TurnId, step: &WorkStep) {
        let call = format!("call_{turn}");
        let claude = |fact| Fact::Agent { thread: thread.clone(), fact };
        let read = AgentFact::ToolStart {
            call: call.clone(),
            name: "Read".into(),
            verb: ToolVerb::Read,
            target: "search/db.ts".into(),
            input: serde_json::json!({ "file_path": "search/db.ts" }),
            parent: None,
        };
        let done = scene::finished(step);
        let said = AgentFact::Text { text: format!("{}.", done.summary), parent: None };
        let tool = AppTool::FinishStep(done);
        let facts = [
            (200, claude(AgentFact::Took { turn, after: None })),
            (400, claude(read)),
            (1_600, claude(AgentFact::ToolEnd { call, output: Blob::inline("136 lines"), state: ToolState::Done })),
            (1_800, claude(said)),
            (2_000, Fact::Tool { thread: thread.clone(), call: RequestId::new(), caller: None, tool }),
            (2_200, end(&thread, false)),
        ];
        for (at, fact) in facts {
            self.after(Duration::from_millis(at), Later::Fact(Box::new(fact)));
        }
    }

    /// Reads the place of an error of the app, then proposes a correction.
    fn study(&mut self, thread: ThreadId, turn: TurnId, fault: &FaultId) {
        let Some(report) = self.state.faults.get(fault).map(|fault| fault.last.clone()) else { return };
        let call = format!("call_{turn}");
        let claude = |fact| Fact::Agent { thread: thread.clone(), fact };
        let read = AgentFact::ToolStart {
            call: call.clone(),
            name: "Read".into(),
            verb: ToolVerb::Read,
            target: report.file.clone(),
            input: serde_json::json!({ "file_path": report.file }),
            parent: None,
        };
        let line = report.line;
        let cure = ProposeFix {
            cause: "The function reads the value before it checks that it exists.".into(),
            change: "Check the value, then return an empty list.".into(),
            diff: format!(
                "--- a/{file}\n+++ b/{file}\n@@ -{line},2 +{line},2 @@\n-    let found = items[at];\n+    let Some(found) = items.get(at) else {{ return Vec::new() }};\n     found.rows()\n",
                file = report.file
            ),
            test: "a_missing_item_gives_no_row".into(),
            sure: Sure::Likely,
        };
        let mut facts = vec![
            (200, claude(AgentFact::Took { turn, after: None })),
            (400, claude(read)),
            (2_000, claude(AgentFact::ToolEnd { call, output: Blob::inline("240 lines"), state: ToolState::Done })),
        ];
        if !self.twist.no_cure {
            let tool = AppTool::ProposeFix(cure);
            facts.push((2_200, Fact::Tool { thread: thread.clone(), call: RequestId::new(), caller: None, tool }));
        }
        facts.push((2_400, end(&thread, false)));
        for (at, fact) in facts {
            self.after(Duration::from_millis(at), Later::Fact(Box::new(fact)));
        }
    }
}
