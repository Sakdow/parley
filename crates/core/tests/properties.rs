//! Random stories of the user and of Claude Code on two threads. Whatever the order, `decide` does not stop and the
//! rules of the state stay true. A failure prints the shortest story that breaks a rule.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use core_logic::{AgentFact, Context, Fact, Input, State, decide};
use proptest::{prelude::*, test_runner::RngSeed};
use protocol::{fixtures::*, *};
use serde_json::json;
use std::time::Duration;

const THREADS: [&str; 2] = ["a", "b"];

#[derive(Debug, Clone)]
enum Act {
    Send { thread: usize, after: bool },
    Took { thread: usize, turn: usize },
    Tool { thread: usize, call: usize },
    ToolEnd { thread: usize, call: usize },
    Permission { thread: usize, call: usize },
    Answer { decision: usize, allow: bool },
    Text { thread: usize },
    End { thread: usize, stopped: bool },
    NotSent { thread: usize, turn: usize },
    Queued { turn: usize, action: u8 },
    Stop { thread: usize },
    Minute,
}

fn act() -> impl Strategy<Value = Act> {
    let thread = 0..THREADS.len();
    prop_oneof![
        3 => (thread.clone(), any::<bool>()).prop_map(|(thread, after)| Act::Send { thread, after }),
        2 => (thread.clone(), 0..6usize).prop_map(|(thread, turn)| Act::Took { thread, turn }),
        2 => (thread.clone(), 0..3usize).prop_map(|(thread, call)| Act::Tool { thread, call }),
        2 => (thread.clone(), 0..3usize).prop_map(|(thread, call)| Act::ToolEnd { thread, call }),
        1 => (thread.clone(), 0..3usize).prop_map(|(thread, call)| Act::Permission { thread, call }),
        1 => (0..4usize, any::<bool>()).prop_map(|(decision, allow)| Act::Answer { decision, allow }),
        1 => thread.clone().prop_map(|thread| Act::Text { thread }),
        2 => (thread.clone(), any::<bool>()).prop_map(|(thread, stopped)| Act::End { thread, stopped }),
        1 => (thread.clone(), 0..6usize).prop_map(|(thread, turn)| Act::NotSent { thread, turn }),
        2 => (0..6usize, 0..3u8).prop_map(|(turn, action)| Act::Queued { turn, action }),
        1 => thread.prop_map(|thread| Act::Stop { thread }),
        1 => Just(Act::Minute),
    ]
}

struct Story {
    state: State,
    ids: IdGen,
    now: Timestamp,
    sent: usize,
}

impl Story {
    fn new() -> Self {
        let mut state = State::default();
        state.apply(&Change::Workspace(Workspace {
            id: "ws".into(),
            name: "Work".into(),
            repos: vec!["repo".into()],
            opened_at: Timestamp(0),
            look: WorkspaceLook::default(),
        }));
        state.apply(&Change::Repo(repo("repo", "/code/repo")));
        let mut story = Self { state, ids: IdGen::sequence(), now: Timestamp(1_000_000), sent: 0 };
        for thread in THREADS {
            story.input(Input::Command(Command::CreateThread(NewThread {
                id: thread.into(),
                workspace: "ws".into(),
                subjects: vec![Subject::Repo { repo: "repo".into() }],
                mode: Mode::Auto,
                model: None,
                effort: None,
            })));
        }
        story
    }

    /// A refusal is a normal answer. Only a stop of `decide` or a broken rule fails.
    fn input(&mut self, input: Input) {
        self.now = self.now + Duration::from_millis(1);
        if let Ok(outcome) = decide(&self.state, input, &mut Context { now: self.now, ids: &mut self.ids }) {
            for change in &outcome.changes {
                self.state.apply(change);
            }
        }
    }

    fn agent(&mut self, thread: usize, fact: AgentFact) {
        self.input(Input::Fact(Fact::Agent { thread: THREADS[thread].into(), fact }));
    }

    /// A turn of the story by its number, sent or not.
    fn turn(&self, at: usize) -> TurnId {
        format!("t{}", at % self.sent.max(1)).into()
    }

    fn play(&mut self, act: Act) {
        match act {
            Act::Send { thread, after } => {
                let turn = format!("t{}", self.sent).into();
                self.sent += 1;
                let when = if after { SendWhen::AfterTurn } else { SendWhen::Now };
                let text = "Fix the test".into();
                let outgoing = Outgoing { thread: THREADS[thread].into(), turn, text, attachments: Vec::new(), when };
                self.input(Input::Command(Command::Send(outgoing)));
            }
            Act::Took { thread, turn } => self.agent(thread, AgentFact::Took { turn: self.turn(turn), after: None }),
            Act::Tool { thread, call } => self.agent(thread, tool(call)),
            Act::ToolEnd { thread, call } => {
                let (call, output, state) = (format!("c{call}"), Blob::inline("done"), ToolState::Done);
                self.agent(thread, AgentFact::ToolEnd { call, output, state });
            }
            Act::Permission { thread, call } => self.agent(thread, permission(call)),
            Act::Answer { decision, allow } => {
                let Some(id) = self.state.decisions.keys().nth(decision).cloned() else { return };
                let answer = if allow { Answer::Allow { always: false } } else { Answer::Deny { reason: None } };
                self.input(Input::Command(Command::Decide { decision: id, answer }));
            }
            Act::Text { thread } => self.agent(thread, AgentFact::Text { text: "Done.".into(), parent: None }),
            Act::End { thread, stopped } => {
                let end =
                    AgentFact::TurnEnd { usage: Usage::default(), stopped, error: None, alone: false, reply: None };
                self.agent(thread, end);
            }
            Act::NotSent { thread, turn } => {
                let refusal = Refusal::new(RefusalCode::Offline, "the process is gone");
                self.agent(thread, AgentFact::NotSent { turn: self.turn(turn), refusal });
            }
            Act::Queued { turn, action } => {
                let action = match action {
                    0 => QueuedAction::Edit { text: "Another text".into() },
                    1 => QueuedAction::Remove,
                    _ => QueuedAction::SendNow,
                };
                self.input(Input::Command(Command::Queued { turn: self.turn(turn), action }));
            }
            Act::Stop { thread } => self.input(Input::Command(Command::Stop { thread: THREADS[thread].into() })),
            Act::Minute => self.input(Input::Fact(Fact::MinutePassed)),
        }
    }

    /// The rules that no story may break. The message says which one.
    fn broken(&self) -> Option<String> {
        let state = &self.state;
        for thread in state.threads.keys() {
            let running = state.turns.values().filter(|t| &t.thread == thread && t.state == TurnState::Running);
            if running.count() > 1 {
                return Some(format!("the thread {thread} has two running turns"));
            }
        }
        for turn in state.turns.values() {
            if !state.threads.contains_key(&turn.thread) {
                return Some(format!("the turn {} has no thread", turn.id));
            }
            if turn.state == TurnState::Queued && state.next_step.get(&turn.id).is_some_and(|next| *next > 0) {
                return Some(format!("the waiting turn {} has a step", turn.id));
            }
        }
        for step in state.calls.values() {
            let turn = state.turns.get(&step.turn);
            if turn.is_none_or(|turn| turn.state == TurnState::Queued) {
                return Some(format!("the open call {} is not in a turn that started", step.id));
            }
        }
        let lost = state.decisions.values().find(|d| d.thread.as_ref().is_some_and(|t| !state.threads.contains_key(t)));
        lost.map(|decision| format!("the decision {} has no thread", decision.id))
    }
}

fn tool(call: usize) -> AgentFact {
    AgentFact::ToolStart {
        call: format!("c{call}"),
        name: "Bash".into(),
        verb: ToolVerb::Run,
        target: "npm test".into(),
        input: json!({ "command": "npm test" }),
        parent: None,
    }
}

fn permission(call: usize) -> AgentFact {
    AgentFact::Permission {
        call: format!("p{call}"),
        tool: "Bash".into(),
        verb: ToolVerb::Run,
        target: "npm test".into(),
        input: json!({ "command": "npm test" }),
        rule: None,
    }
}

proptest! {
    // One seed, so a run on another computer finds the same stories. A new seed is a new search.
    #![proptest_config(ProptestConfig {
        cases: 400,
        rng_seed: RngSeed::Fixed(1),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn no_story_breaks_a_rule_of_the_state(acts in prop::collection::vec(act(), 1..60)) {
        let mut story = Story::new();
        for (at, act) in acts.into_iter().enumerate() {
            story.play(act);
            if let Some(rule) = story.broken() {
                prop_assert!(false, "after step {at}: {rule}");
            }
        }
    }
}
