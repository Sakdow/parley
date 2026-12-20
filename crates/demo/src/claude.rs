use crate::{Demo, Later};
use core_logic::{
    AgentFact, Fact,
    tools::{AppTool, ProposeFix},
};
use protocol::*;
use std::time::Duration;

const ANSWER: &str = "Je regarde le fichier, puis je réponds.\n\nLe node lit maintenant **toutes les parties** de la page. Il enlève l’en-tête de chacune, puis le texte que deux voisines ont en commun.\n\n- Les pages courtes ne changent pas.\n- Une page de 40 parties demande une seule requête SQL.\n\nIl reste les tests d’intégration. Ils démarrent un Postgres dans Docker.";

pub fn end(thread: &ThreadId, stopped: bool) -> Fact {
    let usage = Usage { input: 1_200, output: 640, cache_read: 41_000, cache_write: 900 };
    Fact::Agent {
        thread: thread.clone(),
        fact: AgentFact::TurnEnd { usage, stopped, error: None, alone: false, reply: Some(format!("said_{thread}")) },
    }
}

impl Demo {
    /// Plays a turn: a file to read, a text that arrives word by word, then the end.
    pub(crate) fn false_claude(&mut self, thread: ThreadId, turn: TurnId) {
        let origin = self.state.turns.get(&turn).map(|turn| turn.origin.clone());
        if let Some(Origin::Fault { fault }) = origin {
            return self.study(thread, turn, &fault);
        }
        let mut at = 200;
        let mut fact = |demo: &mut Self, wait: u64, fact: AgentFact| {
            at += wait;
            let fact = Fact::Agent { thread: thread.clone(), fact };
            demo.after(Duration::from_millis(at), Later::Fact(Box::new(fact)));
        };
        fact(self, 0, AgentFact::Took { turn: turn.clone() });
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
            cause: "La fonction lit la valeur avant de vérifier qu’elle existe.".into(),
            change: "Vérifier la valeur, puis rendre une liste vide.".into(),
            diff: format!(
                "--- a/{file}\n+++ b/{file}\n@@ -{line},2 +{line},2 @@\n-    let found = items[at];\n+    let Some(found) = items.get(at) else {{ return Vec::new() }};\n     found.rows()\n",
                file = report.file
            ),
            test: "a_missing_item_gives_no_row".into(),
            sure: Sure::Likely,
        };
        let mut facts = vec![
            (200, claude(AgentFact::Took { turn })),
            (400, claude(read)),
            (2_000, claude(AgentFact::ToolEnd { call, output: Blob::inline("240 lines"), state: ToolState::Done })),
        ];
        if !self.twist.no_cure {
            let tool = AppTool::ProposeFix(cure);
            facts.push((2_200, Fact::Tool { thread: thread.clone(), call: RequestId::new(), tool }));
        }
        facts.push((2_400, end(&thread, false)));
        for (at, fact) in facts {
            self.after(Duration::from_millis(at), Later::Fact(Box::new(fact)));
        }
    }
}
