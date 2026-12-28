//! Whole stories in memory: the user, Claude Code and the forge act, and the state follows.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use core_logic::{
    AgentFact, Context, Effect, Fact, Input, Outcome, PLAN_DONE, PullNotice, SessionFacts, State, ToolReply, decide,
    tools::AppTool,
};
use protocol::{fixtures::*, *};
use serde_json::{Value, json};
use std::time::Duration;

struct Play {
    state: State,
    ids: IdGen,
    now: Timestamp,
    effects: Vec<Effect>,
}

impl Play {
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
        Self { state, ids: IdGen::sequence(), now: Timestamp(1_000_000), effects: Vec::new() }
    }

    fn try_input(&mut self, input: Input) -> Result<Outcome, Refusal> {
        self.now = self.now + Duration::from_millis(1);
        let outcome = decide(&self.state, input, &mut Context { now: self.now, ids: &mut self.ids })?;
        for change in &outcome.changes {
            self.state.apply(change);
        }
        self.effects.extend(outcome.effects.iter().cloned());
        Ok(outcome)
    }

    fn command(&mut self, command: Command) -> Outcome {
        self.try_input(Input::Command(command)).expect("the command is valid")
    }

    fn refused(&mut self, command: Command) -> RefusalCode {
        self.try_input(Input::Command(command)).expect_err("the command is refused").code
    }

    fn fact(&mut self, fact: Fact) -> Outcome {
        self.try_input(Input::Fact(fact)).expect("a fact is always accepted")
    }

    fn agent(&mut self, thread: &str, fact: AgentFact) -> Outcome {
        self.fact(Fact::Agent { thread: thread.into(), fact })
    }

    /// Calls an MCP tool and gives the answer that Claude reads.
    fn tool(&mut self, thread: &str, name: &str, input: Value) -> Option<ToolReply> {
        self.tool_from(thread, None, name, input)
    }

    /// Calls an MCP tool from the tool call `caller` of the conversation.
    fn tool_from(&mut self, thread: &str, caller: Option<&str>, name: &str, input: Value) -> Option<ToolReply> {
        let tool = AppTool::parse(name, input).expect("the input follows the schema");
        let caller = caller.map(str::to_string);
        let outcome = self.fact(Fact::Tool { thread: thread.into(), call: "call".into(), caller, tool });
        outcome.effects.into_iter().find_map(|e| match e {
            Effect::AnswerTool { reply, .. } => Some(reply),
            _ => None,
        })
    }

    /// A subagent, or the main conversation when `agent` is `None`, calls a team tool. Gives the text it reads.
    fn team(&mut self, thread: &str, agent: Option<&str>, name: &str, input: Value) -> String {
        let caller = format!("{}-{name}-{}", agent.unwrap_or("main"), self.effects.len());
        self.agent(thread, tool_start(&caller, agent));
        match self.tool_from(thread, Some(&caller), name, input) {
            Some(ToolReply::Text(text) | ToolReply::Error(text)) => text,
            other => panic!("a team tool answers with a text, not {other:?}"),
        }
    }

    fn open_thread(&mut self, id: &str) {
        self.command(Command::CreateThread(NewThread {
            id: id.into(),
            workspace: "ws".into(),
            subjects: vec![Subject::Repo { repo: "repo".into() }],
            mode: Mode::Auto,
            model: None,
            effort: None,
        }));
    }

    fn say(&mut self, thread: &str, turn: &str, text: &str, when: SendWhen) {
        self.command(Command::Send(Outgoing {
            thread: thread.into(),
            turn: turn.into(),
            text: text.into(),
            attachments: Vec::new(),
            when,
        }));
    }

    fn end(&mut self, thread: &str) {
        self.agent(
            thread,
            AgentFact::TurnEnd { usage: Usage::default(), stopped: false, error: None, alone: false, reply: None },
        );
    }

    fn thread(&self, id: &str) -> &Thread {
        &self.state.threads[&id.into()]
    }

    fn turn(&self, id: &str) -> &Turn {
        &self.state.turns[&id.into()]
    }

    fn took(&mut self, wanted: impl Fn(&Effect) -> bool) -> bool {
        let found = self.effects.iter().position(wanted);
        if let Some(position) = found {
            self.effects.drain(..=position);
        }
        found.is_some()
    }

    fn permission(&mut self, thread: &str, call: &str) -> DecisionId {
        self.permission_for(thread, call, "Bash")
    }

    fn permission_for(&mut self, thread: &str, call: &str, tool: &str) -> DecisionId {
        self.agent(
            thread,
            AgentFact::Permission {
                call: call.into(),
                tool: tool.into(),
                verb: ToolVerb::Run,
                target: "npm test".into(),
                input: json!({ "command": "npm test" }),
                rule: None,
            },
        );
        self.state.decisions.values().next_back().expect("a decision opened").id.clone()
    }

    fn see_pull(&mut self, pull: Pull) {
        self.fact(Fact::PullSeen { pull, notice: Some(PullNotice::Arrived), workspace: Some("ws".into()) });
    }

    fn launch(&mut self) -> String {
        self.command(Command::LaunchReview(ReviewLaunch {
            pull: "p".into(),
            workspace: "ws".into(),
            intent: " Nothing breaks for the nodes ".into(),
            focus: String::new(),
            repos: vec!["nodes".into()],
            fresh: false,
        }));
        self.state.pulls[&"p".into()].review.thread.as_ref().expect("the review has a thread").to_string()
    }

    fn draft(&mut self, thread: &str, line: u32) -> MessageId {
        let reply = self.tool(thread, "add_point", message_input(line, "let x = row.full_text;"));
        let id = self.state.messages.values().find(|m| m.anchor.line == line).expect("the draft exists").id.clone();
        assert_eq!(reply, Some(ToolReply::Text(format!("Draft saved. Its id is `{}`.", id.as_str()))));
        id
    }
}

fn tool_start(call: &str, parent: Option<&str>) -> AgentFact {
    AgentFact::ToolStart {
        call: call.into(),
        name: "Agent".into(),
        verb: ToolVerb::Other,
        target: String::new(),
        input: json!({}),
        parent: parent.map(str::to_string),
    }
}

fn message_input(line: u32, proof: &str) -> Value {
    json!({
        "path": "src/store.py", "line": line, "side": "old", "line_text": "\"full_text\": text,",
        "kind": "blocking", "title": "A reader remains", "text": "The node still reads this key.",
        "proof": { "repo": "nodes", "path": "node.ts", "line": 12, "text": proof, "proven": "reproduced",
            "ran": "npm test: the node fails" },
    })
}

fn finish(verdict: &str) -> Value {
    json!({ "verdict": verdict, "general": "The key leaves. A node still reads it.", "reason": "1 blocking point",
        "holds": ["The migration runs", " "], "not_run": ["The load test: no data"] })
}

#[test]
fn a_message_starts_claude_and_names_the_thread() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "Find why the pages are cut. Then fix it.", SendWhen::Now);
    assert_eq!(play.thread("a").title, "Find why the pages are cut");
    assert_eq!(play.thread("a").status, ThreadStatus::Working);
    play.open_thread("b");
    play.say("b", "t2", "The total of src/cart.ts is wrong. Correct it.", SendWhen::Now);
    assert_eq!(play.thread("b").title, "The total of src/cart.ts is wrong");
    assert_eq!(play.thread("a").cwd.as_deref(), Some("/code/repo".as_ref()));
    assert!(play.took(|e| matches!(e, Effect::Checkpoint { .. })), "the checkpoint comes before the work");
    assert!(play.took(|e| matches!(e, Effect::Prompt { .. })));
}

#[test]
fn claude_names_the_thread_until_the_user_names_it() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "J'aimerai que tu fasses une visionneuse pour les images.", SendWhen::Now);
    assert_eq!(
        play.tool("a", "name_thread", json!({ "title": "Visionneuse d'images." })),
        Some(ToolReply::Text("Named.".into()))
    );
    assert_eq!(play.thread("a").title, "Visionneuse d'images");
    play.command(Command::Rename { thread: "a".into(), title: "Viewer".into() });
    let refused = play.tool("a", "name_thread", json!({ "title": "Autre nom" }));
    assert!(matches!(refused, Some(ToolReply::Error(_))));
    assert_eq!(play.thread("a").title, "Viewer");
}

#[test]
fn a_thread_names_its_agents_and_keeps_the_start_of_its_work() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "Critique the design", SendWhen::Now);
    let started = play.thread("a").busy_since;
    assert!(started.is_some());
    let agent = |call: &str, target: &str| AgentFact::ToolStart {
        call: call.into(),
        name: "Agent".into(),
        verb: ToolVerb::Agent,
        target: target.into(),
        input: json!({}),
        parent: None,
    };
    play.agent("a", agent("c1", "Critique as the user"));
    play.agent("a", agent("c2", "Critique of the information"));
    for call in ["c1", "c2"] {
        play.agent("a", AgentFact::Backgrounded { call: call.into() });
    }
    play.now = play.now + Duration::from_secs(60);
    play.end("a");
    assert_eq!(play.thread("a").agents, ["Critique as the user", "Critique of the information"]);
    assert_eq!(play.thread("a").busy_since, started, "the agents go on with the work of the turn");
    play.agent("a", AgentFact::TaskEnd { call: "c1".into(), state: ToolState::Done, summary: Blob::inline("Done") });
    play.agent("a", AgentFact::TaskEnd { call: "c2".into(), state: ToolState::Done, summary: Blob::inline("Done") });
    assert!(play.thread("a").agents.is_empty());
    assert_eq!(play.thread("a").busy_since, None);
}

#[test]
fn the_same_command_has_one_effect() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "Hello", SendWhen::Now);
    play.effects.clear();
    play.say("a", "t1", "Hello", SendWhen::Now);
    assert!(play.effects.is_empty());
    assert_eq!(play.state.next_turn[&"a".into()], 1);
}

#[test]
fn a_draft_stays_until_its_message_leaves() {
    let mut play = Play::new();
    play.open_thread("a");
    let before = play.thread("a").updated_at;
    let draft = |text: &str| Command::Draft { thread: "a".into(), text: text.into() };
    play.command(draft("Corrige le test"));
    assert_eq!(play.thread("a").draft.as_ref().map(|draft| draft.text.as_str()), Some("Corrige le test"));
    assert_eq!(play.thread("a").updated_at, before, "a draft does not move the thread in the lists");
    let kept = play.thread("a").draft.clone();
    assert!(play.command(draft("Corrige le test")).changes.is_empty(), "the same text changes nothing");
    assert_eq!(play.thread("a").draft, kept, "it keeps its time");
    play.command(draft("  "));
    assert_eq!(play.thread("a").draft, None, "an empty text removes it");

    play.command(draft("Corrige le test"));
    play.say("a", "t1", "Corrige le test", SendWhen::Now);
    assert_eq!(play.thread("a").draft, None, "the message took it");
    assert_eq!(play.refused(Command::Draft { thread: "nope".into(), text: "x".into() }), RefusalCode::NotFound);
}

#[test]
fn an_empty_message_is_refused() {
    let mut play = Play::new();
    play.open_thread("a");
    let code = play.refused(Command::Send(Outgoing {
        thread: "a".into(),
        turn: "t".into(),
        text: "  ".into(),
        attachments: Vec::new(),
        when: SendWhen::Now,
    }));
    assert_eq!(code, RefusalCode::Invalid);
}

#[test]
fn a_message_after_the_turn_waits_for_its_end() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    play.effects.clear();
    play.say("a", "t2", "Two", SendWhen::AfterTurn);
    assert!(!play.took(|e| matches!(e, Effect::Prompt { .. })), "nothing leaves during the turn");
    assert_eq!(play.state.turns[&"t2".into()].state, TurnState::Queued);
    play.end("a");
    assert!(play.took(|e| matches!(e, Effect::Prompt { turn, .. } if turn.as_str() == "t2")));
    assert_eq!(play.state.turns[&"t2".into()].state, TurnState::Running);
    assert_eq!(play.thread("a").status, ThreadStatus::Working);
}

#[test]
fn a_message_that_joins_the_turn_leaves_one_time() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    play.effects.clear();
    play.say("a", "t2", "No, the other file", SendWhen::Now);
    assert!(play.took(|e| matches!(e, Effect::Prompt { turn, .. } if turn.as_str() == "t2")));
    assert_eq!(play.turn("t2").state, TurnState::Queued);

    play.agent("a", AgentFact::Took { turn: "t2".into() });
    assert!(!play.state.turns.contains_key(&"t1".into()), "the first turn is finished");
    assert_eq!(play.turn("t2").state, TurnState::Running);
    assert!(play.took(|e| matches!(e, Effect::Measure { turn, .. } if turn.as_str() == "t1")));
    assert!(play.took(|e| matches!(e, Effect::Checkpoint { turn, .. } if turn.as_str() == "t2")));

    play.end("a");
    assert!(!play.effects.iter().any(|e| matches!(e, Effect::Prompt { .. })));
    assert_eq!(play.thread("a").status, ThreadStatus::Idle);
}

#[test]
fn the_session_of_a_thread_cannot_take_the_message_of_another_thread() {
    let mut play = Play::new();
    play.open_thread("a");
    play.open_thread("b");
    play.say("a", "t1", "One", SendWhen::Now);
    play.say("a", "t2", "Two", SendWhen::Now);
    play.agent("b", AgentFact::Took { turn: "t2".into() });
    play.agent("b", AgentFact::Dropped { turn: "t2".into() });
    assert_eq!((play.turn("t1").state.clone(), play.turn("t2").state.clone()), (TurnState::Running, TurnState::Queued));
}

#[test]
fn a_message_that_came_too_late_for_the_turn_starts_the_next_one() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    play.say("a", "t2", "After", SendWhen::AfterTurn);
    play.say("a", "t3", "Now", SendWhen::Now);
    play.effects.clear();
    play.end("a");
    assert_eq!(play.thread("a").status, ThreadStatus::Working, "Claude Code starts with the third message by itself");
    assert!(!play.effects.iter().any(|e| matches!(e, Effect::Prompt { .. })));

    play.agent("a", AgentFact::Took { turn: "t3".into() });
    assert_eq!(play.turn("t3").state, TurnState::Running);
    play.end("a");
    assert!(play.took(|e| matches!(e, Effect::Prompt { turn, .. } if turn.as_str() == "t2")));
}

fn queued(turn: &str, action: QueuedAction) -> Command {
    Command::Queued { turn: turn.into(), action }
}

fn prompt_of(turn: &str) -> impl Fn(&Effect) -> bool + '_ {
    move |e| matches!(e, Effect::Prompt { turn: t, .. } if t.as_str() == turn)
}

#[test]
fn a_message_that_waits_changes_or_goes_until_it_leaves() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    play.say("a", "t2", "Two", SendWhen::AfterTurn);
    play.say("a", "t3", "Three", SendWhen::AfterTurn);
    let edit = |text: &str| QueuedAction::Edit { text: text.into() };
    play.command(queued("t2", edit("Two, with the tests")));
    assert_eq!(play.turn("t2").text, "Two, with the tests");
    assert_eq!(play.refused(queued("t2", edit("  "))), RefusalCode::Invalid);
    let gone = play.command(queued("t3", QueuedAction::Remove));
    assert!(matches!(&gone.changes[..], [Change::TurnGone(_, turn)] if turn.as_str() == "t3"));
    assert!(!play.state.turns.contains_key(&"t3".into()));
    assert_eq!(play.refused(queued("t1", edit("Late"))), RefusalCode::WrongState, "the turn that runs stays");

    play.effects.clear();
    play.end("a");
    assert!(play.took(prompt_of("t2")));
    assert!(!play.took(prompt_of("t3")));
    assert_eq!(play.turn("t2").state, TurnState::Running);
}

#[test]
fn a_message_sent_now_joins_the_turn_or_starts_when_none_runs() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    play.say("a", "t2", "Two", SendWhen::AfterTurn);
    play.effects.clear();
    play.command(queued("t2", QueuedAction::SendNow));
    assert!(play.took(prompt_of("t2")), "Claude reads it at its next step");
    assert!(play.turn("t2").sent);
    assert_eq!(play.refused(queued("t2", QueuedAction::SendNow)), RefusalCode::WrongState, "it left one time");

    play.say("a", "t3", "Three", SendWhen::AfterTurn);
    play.fact(Fact::EngineStarted);
    assert_eq!(play.turn("t3").state, TurnState::Queued, "the crash keeps the message that waits");
    play.effects.clear();
    play.command(queued("t3", QueuedAction::SendNow));
    assert!(play.took(prompt_of("t3")));
    assert_eq!(play.turn("t3").state, TurnState::Running);
    assert_eq!(play.thread("a").status, ThreadStatus::Working);
}

#[test]
fn a_message_that_claude_never_read_leaves_again_after_a_crash() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    play.say("a", "t2", "Two", SendWhen::Now);
    play.agent("a", AgentFact::Exited { code: Some(1), detail: String::new(), memory: None });
    assert!(matches!(play.thread("a").status, ThreadStatus::Failed { .. }));
    assert!(!play.turn("t2").sent);
    play.effects.clear();
    play.command(Command::Resume { thread: "a".into() });
    play.end("a");
    assert!(play.took(|e| matches!(e, Effect::Prompt { turn, .. } if turn.as_str() == "t2")));
}

#[test]
fn a_stop_takes_the_waiting_messages_with_it() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    play.say("a", "t2", "Two", SendWhen::Now);
    play.command(Command::Stop { thread: "a".into() });
    assert!(play.took(|e| matches!(e, Effect::Interrupt { .. })));
    play.agent(
        "a",
        AgentFact::TurnEnd { usage: Usage::default(), stopped: true, error: None, alone: false, reply: None },
    );
    play.agent("a", AgentFact::Dropped { turn: "t2".into() });
    assert_eq!(play.turn("t2").state, TurnState::Stopped);
    assert_eq!(play.thread("a").status, ThreadStatus::Idle);
}

#[test]
fn a_task_in_the_background_starts_a_turn_without_a_message() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    play.agent("a", tool_start("agent", None));
    play.agent(
        "a",
        AgentFact::ToolEnd { call: "agent".into(), output: Blob::inline("started"), state: ToolState::Done },
    );
    play.agent("a", tool_start("inside", Some("agent")));
    play.end("a");
    assert_eq!(play.state.calls.len(), 1, "the subagent still works");
    play.agent("a", tool_start("later", Some("agent")));
    assert_eq!(play.state.calls.len(), 2, "its next step belongs to the turn that started it");
    assert_eq!(play.thread("a").status, ThreadStatus::Idle);

    play.agent("a", AgentFact::Woke);
    let turn = play.state.turns.values().find(|t| t.origin == Origin::Background).expect("a new turn").clone();
    assert_eq!((turn.state, play.thread("a").status.clone()), (TurnState::Running, ThreadStatus::Working));
    assert!(play.state.turns.contains_key(&"t1".into()), "its calls still need it");
    play.agent(
        "a",
        AgentFact::TurnEnd { usage: Usage::default(), stopped: false, error: None, alone: true, reply: None },
    );
    assert_eq!(play.thread("a").status, ThreadStatus::Idle);
}

#[test]
fn remote_control_follows_the_thread_and_a_message_from_the_claude_app_is_a_turn() {
    let mut play = Play::new();
    play.open_thread("a");
    play.command(Command::SetRemote { thread: "a".into(), on: true });
    assert_eq!(play.thread("a").remote, Remote::Connecting);
    assert!(play.effects.iter().any(|e| matches!(e, Effect::Remote { on: true, .. })));
    let url = "https://claude.ai/code/session_a".to_owned();
    play.agent("a", AgentFact::Remote(Remote::On { url: url.clone() }));
    assert_eq!(play.thread("a").remote, Remote::On { url });

    play.agent("a", AgentFact::Prompted { text: "From the phone".into() });
    let turn = play.state.turns.values().find(|t| t.origin == Origin::Remote).expect("a turn").clone();
    assert_eq!((turn.text.as_str(), turn.state.clone(), turn.sent), ("From the phone", TurnState::Queued, true));
    play.agent("a", AgentFact::Took { turn: turn.id.clone() });
    assert_eq!(
        (play.turn(turn.id.as_str()).state.clone(), play.thread("a").status.clone()),
        (TurnState::Running, ThreadStatus::Working)
    );
    play.end("a");

    play.command(Command::SetRemote { thread: "a".into(), on: false });
    assert!(play.effects.iter().any(|e| matches!(e, Effect::Remote { on: false, .. })));
    play.agent("a", AgentFact::Remote(Remote::On { url: "late".into() }));
    assert_eq!(play.thread("a").remote, Remote::Off, "a late answer does not turn it back on");

    play.command(Command::SetRemote { thread: "a".into(), on: true });
    play.agent("a", AgentFact::Exited { code: Some(0), detail: String::new(), memory: None });
    assert!(matches!(play.thread("a").remote, Remote::Failed { .. }), "the link ends with Claude Code");
    play.command(Command::SetRemote { thread: "a".into(), on: true });
    play.fact(Fact::EngineStarted);
    assert_eq!(play.thread("a").remote, Remote::Off, "a new engine has no link");
}

#[test]
fn a_call_in_the_background_works_after_its_turn_until_its_task_ends() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    let AgentFact::ToolStart { call, name, target, input, parent, .. } = tool_start("agent", None) else {
        unreachable!()
    };
    play.agent("a", AgentFact::ToolStart { call, name, verb: ToolVerb::Agent, target, input, parent });
    play.agent("a", tool_start("sleep", None));
    play.agent("a", AgentFact::Backgrounded { call: "sleep".into() });
    assert_eq!(play.thread("a").launched, 2, "the subagent and the command");
    play.agent("a", AgentFact::ToolEnd { call: "agent".into(), output: Blob::inline("done"), state: ToolState::Done });
    play.end("a");
    assert_eq!(play.state.calls.len(), 1, "the command still works");
    assert_eq!(play.thread("a").launched, 1);

    let summary = Blob::inline("Background command completed");
    play.agent("a", AgentFact::TaskEnd { call: "agent".into(), state: ToolState::Failed, summary: summary.clone() });
    play.agent("a", AgentFact::TaskEnd { call: "sleep".into(), state: ToolState::Done, summary });
    assert!(play.state.calls.is_empty());
    assert_eq!(play.thread("a").launched, 0);
}

#[test]
fn a_task_notification_does_not_end_a_call_that_waits_for_its_result() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    play.agent("a", tool_start("sleep", None));
    let summary = Blob::inline("Sleep for 3 seconds");
    play.agent("a", AgentFact::TaskEnd { call: "sleep".into(), state: ToolState::Done, summary });
    assert_eq!(play.state.calls.len(), 1, "its result ends it");
}

#[test]
fn a_claude_that_exits_ends_the_calls_in_the_background() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    play.agent("a", tool_start("sleep", None));
    play.agent("a", AgentFact::Backgrounded { call: "sleep".into() });
    play.agent("a", AgentFact::Exited { code: Some(0), detail: String::new(), memory: None });
    assert!(play.state.calls.is_empty());
    assert_eq!(play.thread("a").launched, 0);
}

#[test]
fn stop_all_marks_the_subagents_of_the_background_and_asks_claude_code_to_end_them() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    assert_eq!(play.refused(Command::StopAgents { thread: "a".into() }), RefusalCode::WrongState);
    let agent = AgentFact::ToolStart {
        call: "bench".into(),
        name: "Agent".into(),
        verb: ToolVerb::Agent,
        target: String::new(),
        input: json!({}),
        parent: None,
    };
    play.agent("a", agent);
    play.agent("a", AgentFact::Backgrounded { call: "bench".into() });
    play.command(Command::StopAgents { thread: "a".into() });
    assert!(play.took(|effect| matches!(effect, Effect::StopAgents { thread } if thread.as_str() == "a")));
    let stopped = play.state.calls.values().any(|step| matches!(&step.body, StepBody::Tool(tool) if tool.stopped));
    assert!(stopped, "the agent shows as stopped before Claude Code ends it");
    assert_eq!(play.refused(Command::StopAgents { thread: "a".into() }), RefusalCode::WrongState, "it stops once");
    let end = AgentFact::TaskEnd { call: "bench".into(), state: ToolState::Failed, summary: Blob::inline("Stopped") };
    play.agent("a", end);
    assert!(play.state.calls.is_empty());
    assert_eq!(play.turn("t1").state, TurnState::Running, "Claude goes on with its turn");
}

#[test]
fn a_turn_that_claude_starts_alone_does_not_end_the_turn_of_a_message() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    play.agent("a", AgentFact::Woke);
    play.agent(
        "a",
        AgentFact::TurnEnd { usage: Usage::default(), stopped: false, error: None, alone: true, reply: None },
    );
    assert_eq!(play.turn("t1").state, TurnState::Running);
}

#[test]
fn a_review_whose_pass_fails_stops_and_starts_again() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let thread = play.launch();
    let error = Some("no clone".into());
    play.agent(
        &thread,
        AgentFact::TurnEnd { usage: Usage::default(), stopped: false, error, alone: false, reply: None },
    );
    let pull = &play.state.pulls[&"p".into()];
    assert_eq!(pull.review.stage, ReviewStage::New, "nothing waits for the user");
    let thread_id: ThreadId = thread.as_str().into();
    assert!(play.state.turns.values().filter(|turn| turn.thread == thread_id).all(|turn| !turn.state.is_open()));

    play.launch();
    assert_eq!(play.state.pulls[&"p".into()].review.stage, ReviewStage::Running);
    let open = play.state.turns.values().filter(|turn| turn.thread == thread_id && turn.state.is_open()).count();
    assert_eq!(open, 1, "one pass");
}

#[test]
fn a_review_runs_one_pass_at_a_time() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    play.launch();
    let again = ReviewLaunch {
        pull: "p".into(),
        workspace: "ws".into(),
        intent: String::new(),
        focus: String::new(),
        repos: Vec::new(),
        fresh: true,
    };
    assert_eq!(play.refused(Command::LaunchReview(again)), RefusalCode::WrongState);
}

#[test]
fn a_pass_from_scratch_drops_the_drafts_of_claude_and_its_conversation() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let old = play.launch();
    let claude = play.draft(&old, 316);
    play.command(Command::AddMessage {
        pull: "p".into(),
        anchor: Anchor { path: "a".into(), side: DiffSide::New, line: 1, text: String::new() },
        kind: MessageKind::Question,
        text: "Why?".into(),
    });
    play.tool(&old, "finish_review", finish("request_changes"));
    play.end(&old);

    let fresh = ReviewLaunch {
        pull: "p".into(),
        workspace: "ws".into(),
        intent: String::new(),
        focus: String::new(),
        repos: Vec::new(),
        fresh: true,
    };
    play.command(Command::LaunchReview(fresh));
    let review = &play.state.pulls[&"p".into()].review;
    let new = review.thread.clone().expect("a new conversation");
    assert_ne!(new.as_str(), old);
    assert!(review.general.is_empty() && review.conclusion.is_none());
    assert_eq!(review.stage, ReviewStage::Running);
    assert!(play.thread(&old).archived, "the old conversation stays in the archive");
    assert!(!play.state.messages.contains_key(&claude), "the draft of Claude goes");
    assert_eq!(play.state.messages.len(), 1, "the message of the user stays");
}

#[test]
fn a_message_that_did_not_leave_ends_its_turn_with_the_reason() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let thread = play.launch();
    let running = play.state.turns.values().find(|turn| turn.state == TurnState::Running).unwrap().id.clone();
    let refusal = Refusal::new(RefusalCode::NoClone, "no clone of team/repo");
    play.agent(&thread, AgentFact::NotSent { turn: running.clone(), refusal: refusal.clone() });
    let turn = &play.state.turns[&running];
    assert!(matches!(turn.state, TurnState::Failed { .. }), "{:?}", turn.state);
    assert_eq!(turn.failure, Some(TurnFailure::NotSent(refusal)));
    assert_eq!(play.state.pulls[&"p".into()].review.stage, ReviewStage::New);
}

#[test]
fn a_pull_request_takes_its_clone_as_soon_as_the_folder_opens() {
    let mut play = Play::new();
    let other = Pull { id: "q".into(), slug: "team/other".into(), ..pull("q") };
    play.see_pull(Pull { slug: "Team/Front".into(), ..pull("p") });
    play.see_pull(other);
    play.fact(Fact::RepoOpened { workspace: "ws".into(), repo: repo("front", "/code/front") });
    assert_eq!(play.state.pulls[&"p".into()].repo, Some("front".into()));
    assert_eq!(play.state.pulls[&"q".into()].repo, None);
}

#[test]
fn a_question_in_the_middle_of_a_review_does_not_end_the_review() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let thread = play.launch();
    play.say(&thread, "mine", "Look at the tests too", SendWhen::Now);
    play.agent(&thread, AgentFact::Took { turn: "mine".into() });
    assert_eq!(play.state.pulls[&"p".into()].review.stage, ReviewStage::Running);
    play.end(&thread);
    assert_eq!(play.state.pulls[&"p".into()].review.stage, ReviewStage::Ready);
}

#[test]
fn a_permission_moves_the_thread_to_the_user_and_back() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "Test it", SendWhen::Now);
    let decision = play.permission("a", "call-1");
    assert_eq!(play.thread("a").status, ThreadStatus::Waiting);
    play.command(Command::Decide { decision: decision.clone(), answer: Answer::Allow { always: false } });
    assert_eq!(play.thread("a").status, ThreadStatus::Working);
    assert!(play.took(|e| matches!(e, Effect::AnswerPermission { allow: true, call, .. } if call == "call-1")));
    let again = play.refused(Command::Decide { decision: decision.clone(), answer: Answer::Allow { always: false } });
    assert_eq!(again, RefusalCode::Expired, "a closed decision is out of memory");
    play.command(Command::Decide { decision, answer: Answer::Dismiss });
}

#[test]
fn two_permissions_keep_the_thread_waiting_until_the_last_answer() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "Test it", SendWhen::Now);
    let first = play.permission("a", "call-1");
    let second = play.permission("a", "call-2");
    play.command(Command::Decide { decision: first, answer: Answer::Deny { reason: None } });
    assert_eq!(play.thread("a").status, ThreadStatus::Waiting);
    play.command(Command::Decide { decision: second, answer: Answer::Allow { always: false } });
    assert_eq!(play.thread("a").status, ThreadStatus::Working);
}

#[test]
fn stop_interrupts_the_turn_and_empties_the_queue() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    play.say("a", "t2", "Two", SendWhen::AfterTurn);
    let permission = play.permission("a", "call-1");
    play.command(Command::Stop { thread: "a".into() });
    assert!(play.took(|e| matches!(e, Effect::Interrupt { .. })));
    assert!(!play.state.decisions.contains_key(&permission), "the permission expired");
    play.agent(
        "a",
        AgentFact::TurnEnd { usage: Usage::default(), stopped: true, error: None, alone: false, reply: None },
    );
    assert_eq!(play.thread("a").status, ThreadStatus::Idle);
    assert!(play.state.turns.values().all(|t| t.state == TurnState::Stopped));
}

#[test]
fn a_question_answered_after_the_end_of_the_turn_starts_a_new_one() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "Choose", SendWhen::Now);
    let question = json!({ "question": "Which cache?", "choices": [{ "label": "Redis", "detail": "Shared" }] });
    assert_eq!(play.tool("a", "ask_decision", question), None, "Claude waits");
    assert_eq!(play.thread("a").status, ThreadStatus::Waiting);
    play.agent("a", AgentFact::Exited { code: None, detail: String::new(), memory: None });
    assert!(play.state.decisions.contains_key(&"call".into()), "the question survives its turn");
    play.effects.clear();
    play.command(Command::Decide { decision: "call".into(), answer: Answer::Choose { picked: vec![0], text: None } });
    assert!(play.took(|e| matches!(e, Effect::Prompt { .. })));
    let last = play.state.turns.values().max_by_key(|t| t.index).expect("a turn exists");
    assert_eq!(last.text, "Which cache?\n\nRedis");
}

#[test]
fn a_question_answered_in_time_goes_to_the_tool_call() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "Choose", SendWhen::Now);
    play.tool("a", "ask_decision", json!({ "question": "Which cache?" }));
    play.command(Command::Decide {
        decision: "call".into(),
        answer: Answer::Choose { picked: Vec::new(), text: Some("None".into()) },
    });
    let answer = ToolReply::Text("None".into());
    assert!(play.took(|e| matches!(e, Effect::AnswerTool { reply, .. } if *reply == answer)));
    assert_eq!(play.thread("a").status, ThreadStatus::Working);
}

#[test]
fn a_hook_that_the_turn_waits_for_shows_in_the_activity() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "Go", SendWhen::Now);
    play.agent("a", AgentFact::Ready(SessionFacts { session: "s-1".into(), model: None }));
    play.agent("a", AgentFact::Hook { event: Some("Stop".into()) });
    assert_eq!(play.thread("a").activity, Activity::Hook { event: "Stop".into() });
    play.agent("a", AgentFact::Hook { event: None });
    assert_eq!(
        play.thread("a").activity,
        Activity::Thinking,
        "a hook that blocks the end gives the turn back to Claude"
    );
    play.end("a");
    play.agent("a", AgentFact::Hook { event: Some("Stop".into()) });
    assert_eq!(play.thread("a").activity, Activity::Quiet, "a hook after the turn changes nothing");
}

#[test]
fn tools_become_steps_with_an_end() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "Read", SendWhen::Now);
    play.agent("a", AgentFact::Ready(SessionFacts { session: "s-1".into(), model: None }));
    for call in ["c1", "c2"] {
        play.agent(
            "a",
            AgentFact::ToolStart {
                call: call.into(),
                name: "Read".into(),
                verb: ToolVerb::Read,
                target: format!("{call}.rs"),
                input: json!({}),
                parent: None,
            },
        );
    }
    assert_eq!(play.thread("a").activity, Activity::Reading { files: 2 });
    assert_eq!(play.thread("a").session.as_deref(), Some("s-1"));
    let outcome =
        play.agent("a", AgentFact::ToolEnd { call: "c1".into(), output: Blob::inline("text"), state: ToolState::Done });
    let Change::Step(step) = &outcome.changes[0] else { panic!("a step changes") };
    assert_eq!(step.index, 0);
    let StepBody::Tool(tool) = &step.body else { panic!("a tool step") };
    assert_eq!(tool.state, ToolState::Done);
    assert_eq!(play.state.calls.len(), 1);
    play.end("a");
    assert!(play.state.calls.is_empty(), "a call without an end fails with its turn");
}

#[test]
fn an_unknown_message_becomes_a_raw_step() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "Go", SendWhen::Now);
    let outcome = play.agent("a", AgentFact::Unknown { kind: "hologram".into(), json: json!({ "x": 1 }) });
    assert!(
        matches!(&outcome.changes[0], Change::Step(Step { body: StepBody::Raw { kind, .. }, .. }) if kind == "hologram")
    );
}

fn told_end(play: &mut Play, turn: &str) -> bool {
    play.took(|e| matches!(e, Effect::NotifyEnd { turn: t } if t.as_str() == turn))
}

#[test]
fn the_end_of_the_work_is_told_once_its_files_are_counted() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    play.say("a", "t2", "Two", SendWhen::AfterTurn);
    play.end("a");
    assert!(!told_end(&mut play, "t1"), "another message follows");
    play.end("a");
    assert!(told_end(&mut play, "t2"), "without a checkpoint, nothing counts the files");

    play.say("a", "t3", "Three", SendWhen::Now);
    let checkpoint =
        Checkpoint { id: "c3".into(), thread: "a".into(), turn: "t3".into(), repos: Vec::new(), at: play.now };
    play.fact(Fact::CheckpointMade { checkpoint });
    play.end("a");
    assert!(!told_end(&mut play, "t3"), "the files are not counted yet");
    play.fact(Fact::Measured { turn: "t3".into(), changed: Vec::new() });
    assert!(told_end(&mut play, "t3"));

    play.say("a", "t4", "Four", SendWhen::Now);
    play.command(Command::Stop { thread: "a".into() });
    play.agent(
        "a",
        AgentFact::TurnEnd { usage: Usage::default(), stopped: true, error: None, alone: false, reply: None },
    );
    assert!(!told_end(&mut play, "t4"), "the user stopped it");
}

#[test]
fn the_files_of_a_turn_make_the_thread_ready_to_ship() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "Fix it", SendWhen::Now);
    play.tool("a", "report_turn", json!({ "items": [{ "kind": "done", "title": "Fixed" }] }));
    play.end("a");
    let stat = |path: &str| FileStat { repo: "repo".into(), path: path.into(), added: 1, removed: 0 };
    play.fact(Fact::Measured { turn: "t1".into(), changed: vec![stat("src/db.ts"), stat("src/other.ts")] });
    assert_eq!(play.state.turns[&"t1".into()].report, [ReportItem::new(ReportKind::Done, "Fixed", "")]);
    assert_eq!(play.thread("a").activity, Activity::ReadyToShip { files: 2 });
}

#[test]
fn a_second_writer_gets_a_worktree() {
    let mut play = Play::new();
    play.open_thread("a");
    play.open_thread("b");
    play.say("a", "t1", "Write", SendWhen::Now);
    play.say("b", "t2", "Write too", SendWhen::Now);
    assert_eq!(play.thread("b").cwd, None);
    let order: Vec<_> = play
        .effects
        .iter()
        .filter(|e| matches!(e, Effect::Worktree { .. } | Effect::Prompt { .. }))
        .map(|e| matches!(e, Effect::Worktree { .. }))
        .collect();
    assert_eq!(order, [false, true, false], "the worktree comes before the second message");
}

#[test]
fn an_accepted_plan_lets_claude_write() {
    let mut play = Play::new();
    play.open_thread("a");
    play.command(Command::SetMode { thread: "a".into(), mode: Mode::Plan });
    play.say("a", "t1", "Plan the work", SendWhen::Now);
    let decision = play.permission_for("a", "plan", PLAN_DONE);
    play.command(Command::Decide { decision, answer: Answer::Allow { always: false } });
    assert_eq!(play.thread("a").mode, Mode::Auto);
    assert!(play.took(|e| matches!(e, Effect::AnswerPermission { allow: true, .. })));
    assert!(play.took(|e| matches!(e, Effect::SetMode { mode: Mode::Auto, .. })));
}

#[test]
fn a_new_effort_restarts_claude_and_the_same_one_does_nothing() {
    let mut play = Play::new();
    play.open_thread("a");
    play.command(Command::SetEffort { thread: "a".into(), effort: Some(Effort::High) });
    assert_eq!(play.thread("a").effort, Some(Effort::High));
    assert!(play.took(|e| matches!(e, Effect::Reconfigure { .. })));
    play.command(Command::SetEffort { thread: "a".into(), effort: Some(Effort::High) });
    assert!(!play.took(|e| matches!(e, Effect::Reconfigure { .. })));
}

#[test]
fn after_a_crash_nothing_is_lost_and_the_user_can_continue() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "Work", SendWhen::Now);
    play.say("a", "t2", "And this", SendWhen::AfterTurn);
    play.permission("a", "call-1");
    play.fact(Fact::EngineStarted);
    assert!(matches!(play.thread("a").status, ThreadStatus::Interrupted { .. }));
    assert!(play.state.decisions.is_empty());
    assert!(!play.state.turns.contains_key(&"t1".into()), "the turn is finished");
    assert_eq!(play.turn("t2").state, TurnState::Queued, "the message that waited is still there");
    play.effects.clear();
    play.command(Command::Resume { thread: "a".into() });
    assert!(play.took(|e| matches!(e, Effect::Prompt { .. })));
}

#[test]
fn a_new_pull_request_asks_and_starts_nothing() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    assert_eq!(play.state.decisions.len(), 1);
    assert!(!play.took(|e| matches!(e, Effect::Prompt { .. })));
    play.see_pull(pull("p"));
    assert_eq!(play.state.pulls.len(), 1);
}

#[test]
fn a_pass_ends_with_its_points_and_its_conclusion() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let thread = play.launch();
    assert!(play.state.decisions.is_empty(), "the notice closes");
    assert_eq!(play.effects.iter().filter(|e| matches!(e, Effect::Prompt { .. })).count(), 1);
    let review = &play.state.pulls[&"p".into()].review;
    assert_eq!((review.intent.as_str(), review.repos.len()), ("Nothing breaks for the nodes", 1));

    play.draft(&thread, 316);
    let proof = play.state.messages.values().next().and_then(|m| m.proof.clone()).expect("a proof");
    assert_eq!((proof.proven, proof.ran.as_str()), (Proven::Reproduced, "npm test: the node fails"));
    let reply = play.tool(&thread, "finish_review", finish("approve"));
    assert!(matches!(reply, Some(ToolReply::Error(_))), "a blocking point refuses the approval");
    play.tool(&thread, "finish_review", finish("request_changes"));
    play.end(&thread);

    let review = &play.state.pulls[&"p".into()].review;
    let conclusion = review.conclusion.as_ref().expect("a conclusion");
    assert_eq!((conclusion.verdict, review.verdict), (Verdict::RequestChanges, Verdict::RequestChanges));
    assert_eq!(conclusion.holds, ["The migration runs"], "an empty line goes");
    assert_eq!(review.general, "The key leaves. A node still reads it.");
    assert_eq!(review.stage, ReviewStage::Ready);
    assert!(
        play.state.decisions.values().any(|d| matches!(d.kind, DecisionKind::MessagesReady { count: 1, .. })),
        "the user learns that the messages are ready"
    );
}

#[test]
fn a_review_message_without_a_proof_is_refused() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let thread = play.launch();
    let reply = play.tool(&thread, "add_point", message_input(3, " "));
    assert!(matches!(reply, Some(ToolReply::Error(_))));
    assert!(play.state.messages.is_empty());
}

#[test]
fn an_unconfirmed_point_does_not_block() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let thread = play.launch();
    let mut input = message_input(3, "let x = row.full_text;");
    input["proof"]["proven"] = json!("unconfirmed");
    let reply = play.tool(&thread, "add_point", input.clone());
    assert!(matches!(reply, Some(ToolReply::Error(_))));
    input["kind"] = json!("question");
    play.tool(&thread, "add_point", input);
    assert_eq!(play.state.messages.len(), 1);
}

#[test]
fn a_point_that_claude_ran_says_what_it_ran() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let thread = play.launch();
    let mut input = message_input(3, "let x = row.full_text;");
    input["proof"]["ran"] = json!(" ");
    let reply = play.tool(&thread, "add_point", input.clone());
    assert!(matches!(reply, Some(ToolReply::Error(_))));
    input["proof"]["proven"] = json!("read");
    play.tool(&thread, "add_point", input);
    assert_eq!(play.state.messages.values().next().and_then(|m| m.proof.as_ref()).map(|p| p.ran.as_str()), Some(""));
}

#[test]
fn the_review_of_my_own_pull_request_sends_a_comment() {
    let mut play = Play::new();
    play.see_pull(Pull { mine: true, ..pull("p") });
    let thread = play.launch();
    play.tool(&thread, "finish_review", finish("approve"));
    let review = &play.state.pulls[&"p".into()].review;
    assert_eq!(review.conclusion.as_ref().map(|c| c.verdict), Some(Verdict::Approve));
    assert_eq!(review.verdict, Verdict::Comment, "the forge refuses another verdict on my own pull request");
}

#[test]
fn a_review_joins_one_thread_at_a_time() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    play.open_thread("a");
    play.open_thread("b");
    play.command(Command::JoinReview { pull: "p".into(), thread: "a".into() });
    play.command(Command::JoinReview { pull: "p".into(), thread: "b".into() });
    assert_eq!(play.thread("a").pulls().count(), 0);
    assert_eq!(play.thread("b").pulls().count(), 1);
    play.command(Command::DetachReview { pull: "p".into() });
    assert_eq!(play.thread("b").pulls().count(), 0);
    assert_eq!(play.state.pulls[&"p".into()].review.joined, None);
}

#[test]
fn correct_needs_a_joined_thread() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let review = play.launch();
    let message = play.draft(&review, 316);
    let code = play.refused(Command::Fix { message: message.clone(), thread: FixTarget::Joined });
    assert_eq!(code, RefusalCode::NotFound, "the window asks which thread");
    play.command(Command::Fix {
        message: message.clone(),
        thread: FixTarget::New { workspace: "ws".into(), thread: "new".into() },
    });
    assert_eq!(play.thread("new").pulls().count(), 1);
    let last = play.state.turns.values().filter(|t| t.thread.as_str() == "new").max_by_key(|t| t.index);
    assert_eq!(last.map(|t| &t.origin), Some(&Origin::Fix { message }));
}

#[test]
fn messages_leave_after_the_delay() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let thread = play.launch();
    let message = play.draft(&thread, 316);
    play.command(Command::SendReview { pull: "p".into() });
    play.fact(Fact::HoldElapsed { pull: "p".into() });
    assert!(!play.took(|e| matches!(e, Effect::SendReview { .. })), "five seconds did not pass");
    play.command(Command::CancelSend { pull: "p".into() });
    assert_eq!(play.state.messages[&message].state, MessageState::Draft);

    play.command(Command::SendReview { pull: "p".into() });
    play.now = play.now + Duration::from_secs(6);
    play.fact(Fact::HoldElapsed { pull: "p".into() });
    assert!(play.took(|e| matches!(e, Effect::SendReview { messages, .. } if messages.len() == 1)));
    play.fact(Fact::MessagesSent { pull: "p".into(), sent: vec![(message.clone(), 99)] });
    assert!(matches!(play.state.messages[&message].state, MessageState::Sent { remote: 99, .. }));
    assert_eq!(play.state.pulls[&"p".into()].review.stage, ReviewStage::Sent);
    let late = play.refused(Command::EditMessage { message, text: Some("Other".into()), kind: None });
    assert_eq!(late, RefusalCode::WrongState);
}

#[test]
fn a_refused_send_gives_the_draft_back() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let thread = play.launch();
    let message = play.draft(&thread, 316);
    play.command(Command::SendReview { pull: "p".into() });
    play.now = play.now + Duration::from_secs(6);
    play.fact(Fact::HoldElapsed { pull: "p".into() });
    play.fact(Fact::SendFailed { pull: "p".into(), messages: vec![message.clone()], reason: "422".into() });
    assert!(play.state.messages[&message].state.is_editable());
    assert_eq!(play.state.pulls[&"p".into()].review.send, SendState::Failed { reason: "422".into() });
}

#[test]
fn an_approval_leaves_without_a_message() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    play.command(Command::EditReview { pull: "p".into(), general: None, verdict: Some(Verdict::Approve) });
    play.command(Command::SendReview { pull: "p".into() });
    play.command(Command::CancelSend { pull: "p".into() });
    play.now = play.now + Duration::from_secs(6);
    play.fact(Fact::HoldElapsed { pull: "p".into() });
    assert!(!play.took(|e| matches!(e, Effect::SendReview { .. })), "the user canceled");

    play.command(Command::SendReview { pull: "p".into() });
    play.now = play.now + Duration::from_secs(6);
    play.fact(Fact::HoldElapsed { pull: "p".into() });
    assert!(play.took(|e| matches!(e, Effect::SendReview { messages, .. } if messages.is_empty())));
    play.fact(Fact::MessagesSent { pull: "p".into(), sent: Vec::new() });
    let review = &play.state.pulls[&"p".into()].review;
    assert_eq!((review.stage, &review.send), (ReviewStage::Sent, &SendState::Idle));
}

#[test]
fn a_message_left_out_stays_out_of_the_review() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let thread = play.launch();
    let (first, second) = (play.draft(&thread, 316), play.draft(&thread, 320));
    play.command(Command::Discard { message: second.clone() });
    play.command(Command::SendReview { pull: "p".into() });
    assert_eq!(play.refused(Command::SendReview { pull: "p".into() }), RefusalCode::WrongState, "one send at a time");
    play.now = play.now + Duration::from_secs(6);
    play.fact(Fact::HoldElapsed { pull: "p".into() });
    assert!(play.took(|e| matches!(e, Effect::SendReview { messages, .. } if *messages == [first.clone()])));
    assert_eq!(play.state.messages[&second].state, MessageState::Discarded);
}

#[test]
fn a_message_taken_back_is_a_draft_with_the_others_of_its_review() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let thread = play.launch();
    let (first, second) = (play.draft(&thread, 316), play.draft(&thread, 320));
    assert_eq!(play.refused(Command::TakeBack { message: first.clone() }), RefusalCode::WrongState);
    play.fact(Fact::MessagesSent { pull: "p".into(), sent: vec![(first.clone(), 7), (second.clone(), 8)] });
    play.command(Command::TakeBack { message: first });
    assert!(play.took(|e| matches!(e, Effect::TakeBack { remote: 7, .. })));
    play.fact(Fact::TakenBack { pull: "p".into(), remotes: vec![7, 8] });
    assert_eq!(play.state.messages[&second].state, MessageState::Draft);
    assert_eq!(play.state.pulls[&"p".into()].review.stage, ReviewStage::Ready);
}

#[test]
fn my_own_pull_request_accepts_only_a_comment() {
    let mut play = Play::new();
    play.see_pull(Pull { mine: true, ..pull("p") });
    play.command(Command::AddMessage {
        pull: "p".into(),
        anchor: Anchor { path: "a".into(), side: DiffSide::New, line: 1, text: String::new() },
        kind: MessageKind::Question,
        text: "Why?".into(),
    });
    play.command(Command::EditReview { pull: "p".into(), general: None, verdict: Some(Verdict::Approve) });
    let code = play.refused(Command::SendReview { pull: "p".into() });
    assert_eq!(code, RefusalCode::WrongState);
}

#[test]
fn a_draft_follows_its_line_or_is_lost() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let thread = play.launch();
    let message = play.draft(&thread, 316);
    play.fact(Fact::AnchorsMoved { moves: vec![(message.clone(), None)] });
    assert_eq!(play.state.messages[&message].state, MessageState::Lost);
    let anchor = Anchor { path: "src/store.py".into(), side: DiffSide::Old, line: 320, text: "x".into() };
    play.fact(Fact::AnchorsMoved { moves: vec![(message.clone(), Some(anchor))] });
    assert_eq!(play.state.messages[&message].anchor.line, 320);
    assert_eq!(play.state.messages[&message].state, MessageState::Draft);
}

#[test]
fn a_proposed_rule_waits_for_the_user() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "Remember it", SendWhen::Now);
    let rule = json!({ "folder": "/code/repo/nodes", "name": "Nodes rules", "text": "Read the schema.", "reason": "Shared table." });
    play.tool("a", "propose_rule", rule);
    let decision = play.state.decisions.values().next().expect("a decision").clone();
    let DecisionKind::Rule(rule) = &decision.kind else { panic!("a rule") };
    assert_eq!(rule.path, ".claude/rules/nodes-rules.md");
    assert!(rule.text.contains("\"nodes/**\""));
    assert_eq!(play.thread("a").status, ThreadStatus::Working, "Claude does not wait for a rule");
    play.command(Command::Decide { decision: decision.id, answer: Answer::SaveRule { text: "Edited".into() } });
    assert!(play.took(|e| matches!(e, Effect::WriteRule { text, .. } if text == "Edited")));
}

#[test]
fn a_delivery_runs_once_and_marks_the_thread() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "Fix", SendWhen::Now);
    play.end("a");
    let stat = FileStat { repo: "repo".into(), path: "a.ts".into(), added: 1, removed: 0 };
    play.fact(Fact::Measured { turn: "t1".into(), changed: vec![stat] });
    let plan = DeliveryPlan {
        thread: "a".into(),
        follow: false,
        risks: Vec::new(),
        repos: vec![RepoDelivery {
            repo: "repo".into(),
            branch: "fix".into(),
            base: "main".into(),
            files: vec!["a.ts".into()],
            commit: Some("fix: a".into()),
            pull: None,
            push: false,
            parent: None,
        }],
    };
    play.command(Command::Deliver(plan.clone()));
    assert_eq!(play.refused(Command::Deliver(plan)), RefusalCode::WrongState);
    let id = play.state.deliveries.keys().next().expect("a delivery").clone();
    let (state, detail) = (DeliveryState::Done, "abc".into());
    play.fact(Fact::DeliveryMoved { delivery: id, step: 0, state, detail, failure: None });
    assert_eq!(play.thread("a").activity, Activity::Shipped);
}

#[test]
fn the_thread_keeps_the_pull_request_that_its_delivery_opened() {
    let mut play = Play::new();
    play.open_thread("a");
    let opened = pull("p");
    play.see_pull(opened.clone());
    let repo = RepoDelivery {
        repo: "repo".into(),
        branch: "fix".into(),
        base: "main".into(),
        files: vec!["a.ts".into()],
        commit: Some("fix: a".into()),
        pull: Some(PullDraft { title: "fix: a".into(), body: String::new() }),
        push: true,
        parent: None,
    };
    play.command(Command::Deliver(DeliveryPlan {
        thread: "a".into(),
        follow: false,
        risks: Vec::new(),
        repos: vec![repo],
    }));
    let delivery = play.state.deliveries.values().next().expect("a delivery").clone();
    let step = delivery.steps.iter().position(|step| step.kind == DeliveryKind::Pull).expect("a pull request") as u32;
    assert_eq!(play.thread("a").delivered, None);
    let (state, detail) = (DeliveryState::Done, opened.url.clone());
    play.fact(Fact::DeliveryMoved { delivery: delivery.id, step, state, detail, failure: None });
    assert_eq!(play.thread("a").delivered, Some(opened.id));
}

#[test]
fn a_delivery_to_an_open_pull_request_sends_the_branch_only() {
    let mut play = Play::new();
    play.open_thread("a");
    let repo = RepoDelivery {
        repo: "repo".into(),
        branch: "fix".into(),
        base: "main".into(),
        files: vec!["a.ts".into()],
        commit: Some("fix: a".into()),
        pull: None,
        push: true,
        parent: None,
    };
    let plan = DeliveryPlan { thread: "a".into(), follow: true, risks: Vec::new(), repos: vec![repo] };
    play.command(Command::Deliver(plan));
    let delivery = play.state.deliveries.values().next().expect("a delivery");
    let kinds: Vec<DeliveryKind> = delivery.steps.iter().map(|step| step.kind).collect();
    assert_eq!(kinds, [DeliveryKind::Commit, DeliveryKind::Push, DeliveryKind::Follow]);
}

#[test]
fn open_in_face_finds_the_deepest_repository() {
    let mut play = Play::new();
    play.state.apply(&Change::Repo(repo("inner", "/code/repo/inner")));
    play.open_thread("a");
    play.tool("a", "open_in_face", json!({ "path": "/code/repo/inner/src/a.ts", "line": 4 }));
    let target = ShowTarget::File { repo: "inner".into(), path: "src/a.ts".into(), line: 4, until: None };
    assert!(play.took(|e| matches!(e, Effect::Show { target: t, .. } if *t == target)));
    let reply = play.tool("a", "open_in_face", json!({ "path": "/etc/passwd" }));
    assert!(matches!(reply, Some(ToolReply::Error(_))));
}

#[test]
fn a_fresh_thread_takes_the_place_of_the_old_one() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    play.open_thread("a");
    play.say("a", "t1", "Long work", SendWhen::Now);
    play.agent("a", AgentFact::Ready(SessionFacts { session: "s".into(), model: None }));
    play.end("a");
    play.command(Command::JoinReview { pull: "p".into(), thread: "a".into() });
    play.command(Command::StartFresh { thread: "a".into() });
    assert!(play.took(|e| matches!(e, Effect::Summarize { .. })));
    play.fact(Fact::Summarized { thread: "a".into(), summary: "State of the work".into() });
    assert!(play.thread("a").archived);
    let joined = play.state.pulls[&"p".into()].review.joined.clone().expect("still joined");
    assert_ne!(joined.as_str(), "a");
    assert_eq!(play.state.threads[&joined].title, "Long work");
    assert_eq!(play.state.threads[&joined].status, ThreadStatus::Working);
}

mod maintainer {
    use super::*;

    fn fix() -> Value {
        json!({ "cause": "A lock stays.", "change": "Free the lock.", "diff": "--- a\n+++ b\n", "sure": "likely" })
    }

    fn linked() -> Play {
        let mut play = Play::new();
        play.command(Command::LinkMaintainer { workspace: "ws".into(), source: "/code/repo".into() });
        play
    }

    fn watcher(play: &Play) -> String {
        play.state.settings.maintainer.as_ref().unwrap().thread.as_ref().expect("a study started").to_string()
    }

    fn state_of(play: &Play, code: &str) -> FaultState {
        play.state.faults[&fault(code).id()].state
    }

    #[test]
    fn an_error_without_a_maintainer_only_counts() {
        let mut play = Play::new();
        play.command(Command::ReportFault(fault("a.b")));
        play.command(Command::ReportFault(FaultReport { count: 4, line: 99, ..fault("a.b") }));
        assert_eq!(play.state.faults.len(), 1, "a line that moves is the same error");
        assert_eq!(play.state.faults[&fault("a.b").id()].count, 5);
        assert!(play.state.threads.is_empty(), "nothing starts without the click of the user");
    }

    #[test]
    fn an_error_gives_a_notice_with_a_correction_and_changes_no_file() {
        let mut play = linked();
        play.command(Command::ReportFault(fault("a.b")));
        let watcher = watcher(&play);
        assert_eq!(play.thread(&watcher).kind, ThreadKind::Maintain);
        assert_eq!(state_of(&play, "a.b"), FaultState::Studying);

        play.tool(&watcher, "propose_fix", fix());
        play.end(&watcher);
        assert_eq!(state_of(&play, "a.b"), FaultState::Studied);
        assert!(play.took(|e| matches!(e, Effect::Notify { .. })));
        assert_eq!(play.state.threads.len(), 1, "the correction waits for the user");

        play.command(Command::FixFault { fault: fault("a.b").id(), thread: "fix".into() });
        assert_eq!(play.thread("fix").mode, Mode::Auto);
        assert_eq!(state_of(&play, "a.b"), FaultState::Fixing);
        assert!(play.state.decisions.is_empty(), "the notice closes");
    }

    #[test]
    fn an_error_from_outside_the_app_gets_a_verdict_and_no_correction() {
        let mut play = linked();
        play.command(Command::ReportFault(fault("session.not_sent")));
        let watcher = watcher(&play);
        let outside = json!({
            "app": false,
            "label": "Dossier déplacé",
            "cause": "The folder of the repository moved.",
            "advice": "Choose the new folder in the thread."
        });
        let reply = play.tool(&watcher, "classify_error", outside);
        assert!(matches!(reply, Some(ToolReply::Text(text)) if text.contains("Do not call `propose_fix`")));
        play.end(&watcher);
        let fault = &play.state.faults[&fault("session.not_sent").id()];
        assert_eq!(fault.state, FaultState::Studied);
        let verdict = fault.verdict.as_ref().expect("a verdict");
        assert_eq!((verdict.app, verdict.by_user, verdict.label.as_str()), (false, false, "Dossier déplacé"));
    }

    #[test]
    fn the_verdict_of_the_user_wins_over_the_study_and_stays_when_the_error_comes_back() {
        let mut play = linked();
        play.command(Command::ReportFault(fault("a")));
        let watcher = watcher(&play);
        let network = json!({ "app": false, "label": "Réseau", "cause": "The network is down." });
        play.tool(&watcher, "classify_error", network.clone());
        play.end(&watcher);

        play.command(Command::ClassifyFault { fault: fault("a").id(), app: true });
        assert_eq!(state_of(&play, "a"), FaultState::Studying, "an error of the app needs a correction");
        play.tool(&watcher, "classify_error", network);
        let is_app = |play: &Play| play.state.faults[&fault("a").id()].verdict.as_ref().map(|v| (v.app, v.by_user));
        assert_eq!(is_app(&play), Some((true, true)));
        play.tool(&watcher, "propose_fix", fix());
        play.end(&watcher);

        play.command(Command::MarkFaultFixed { fault: fault("a").id(), fixed: true });
        play.command(Command::ReportFault(FaultReport { build: "0.2.0".into(), ..fault("a") }));
        assert_eq!(is_app(&play), Some((true, true)));
    }

    #[test]
    fn a_correction_without_a_verdict_makes_an_error_of_the_app() {
        let mut play = linked();
        play.command(Command::ReportFault(fault("a")));
        let watcher = watcher(&play);
        play.tool(&watcher, "propose_fix", fix());
        let verdict = play.state.faults[&fault("a").id()].verdict.clone().expect("a verdict");
        assert!(verdict.app && !verdict.by_user);
        assert_eq!(verdict.cause, "A lock stays.");
    }

    #[test]
    fn a_study_goes_on_after_a_command_in_the_background() {
        let mut play = linked();
        play.command(Command::ReportFault(fault("a")));
        let watcher = watcher(&play);
        play.agent(&watcher, tool_start("build", None));
        play.agent(&watcher, AgentFact::Backgrounded { call: "build".into() });
        play.end(&watcher);
        assert_eq!(state_of(&play, "a"), FaultState::Studying, "the build still works");

        let summary = Blob::inline("Background command completed");
        play.agent(&watcher, AgentFact::TaskEnd { call: "build".into(), state: ToolState::Done, summary });
        play.agent(&watcher, AgentFact::Woke);
        let reply = play.tool(&watcher, "propose_fix", fix());
        assert!(!matches!(reply, Some(ToolReply::Error(_))), "the turn that Claude starts alone goes on with it");
        let end = AgentFact::TurnEnd { usage: Usage::default(), stopped: false, error: None, alone: true, reply: None };
        play.agent(&watcher, end);
        assert_eq!(state_of(&play, "a"), FaultState::Studied);
        assert!(play.state.faults[&fault("a").id()].cure.is_some());
    }

    #[test]
    fn a_study_ends_with_its_session() {
        let mut play = linked();
        play.command(Command::ReportFault(fault("a")));
        let watcher = watcher(&play);
        play.agent(&watcher, tool_start("build", None));
        play.agent(&watcher, AgentFact::Backgrounded { call: "build".into() });
        play.end(&watcher);
        play.agent(&watcher, AgentFact::Exited { code: Some(0), detail: String::new(), memory: None });
        assert_eq!(state_of(&play, "a"), FaultState::Studied);
    }

    #[test]
    fn the_session_studies_one_error_at_a_time_and_stops_at_the_limit_of_the_hour() {
        let mut play = linked();
        for code in ["a", "b", "c", "d", "e", "f"] {
            play.command(Command::ReportFault(fault(code)));
        }
        let studied = |play: &Play| play.state.faults.values().filter(|f| f.studied_at.is_some()).count();
        assert_eq!(studied(&play), 1);
        let watcher = watcher(&play);
        for _ in 0..6 {
            play.end(&watcher);
        }
        assert_eq!(studied(&play), 4);
        play.now = play.now + Duration::from_secs(3700);
        play.fact(Fact::MinutePassed);
        assert_eq!(studied(&play), 5);
    }

    #[test]
    fn a_crash_comes_first() {
        let mut play = linked();
        play.command(Command::ReportFault(fault("busy")));
        play.command(Command::ReportFault(FaultReport { count: 900, ..fault("often") }));
        play.command(Command::ReportFault(FaultReport { crash: true, ..fault("panic") }));
        play.end(&watcher(&play));
        let studying = play.state.faults.values().find(|f| f.state == FaultState::Studying).unwrap();
        assert!(studying.last.crash);
    }

    #[test]
    fn an_error_that_this_version_brings_comes_before_an_older_one() {
        let mut play = linked();
        play.command(Command::ReportFault(fault("busy")));
        play.command(Command::ReportFault(FaultReport { build: "0.0.9".into(), ..fault("old") }));
        play.command(Command::ReportFault(fault("old")));
        play.command(Command::ReportFault(FaultReport { count: 2, ..fault("fresh") }));
        let old = &play.state.faults[&fault("old").id()];
        assert_eq!((old.first_build.as_str(), old.is_new()), ("0.0.9", false));
        assert!(play.state.faults[&fault("fresh").id()].is_new());

        play.end(&watcher(&play));
        assert_eq!(state_of(&play, "fresh"), FaultState::Studying, "both came twice");
    }

    #[test]
    fn an_error_of_the_study_does_not_start_a_study() {
        let mut play = linked();
        play.command(Command::ReportFault(fault("a")));
        let watcher = watcher(&play);
        play.command(Command::ReportFault(FaultReport { thread: Some(watcher.as_str().into()), ..fault("own") }));
        play.end(&watcher);
        assert_eq!(state_of(&play, "own"), FaultState::New);
        assert!(play.state.faults.values().all(|f| f.state != FaultState::Studying));
    }

    #[test]
    fn a_corrected_error_that_comes_back_in_a_new_version_is_new() {
        let mut play = linked();
        play.command(Command::ReportFault(fault("a")));
        let watcher = watcher(&play);
        play.tool(&watcher, "propose_fix", fix());
        play.end(&watcher);
        play.command(Command::FixFault { fault: fault("a").id(), thread: "fix".into() });
        play.command(Command::ReportFault(fault("a")));
        assert_eq!(state_of(&play, "a"), FaultState::Fixing, "the old version still runs");
        play.command(Command::ReportFault(FaultReport { build: "0.2.0".into(), ..fault("a") }));
        assert_eq!(state_of(&play, "a"), FaultState::Studying);
        assert!(play.state.faults[&fault("a").id()].is_new(), "the new version brings it again");
    }

    #[test]
    fn an_error_marked_fixed_waits_for_a_new_version_and_opens_again_by_hand() {
        let mut play = Play::new();
        play.command(Command::ReportFault(fault("a")));
        play.command(Command::MarkFaultFixed { fault: fault("a").id(), fixed: true });
        play.command(Command::ReportFault(fault("a")));
        assert_eq!(state_of(&play, "a"), FaultState::Fixed, "the old version still runs");
        assert_eq!(play.state.faults[&fault("a").id()].count, 2);
        play.command(Command::ReportFault(FaultReport { build: "0.2.0".into(), ..fault("a") }));
        assert_eq!(state_of(&play, "a"), FaultState::New, "the new version still has it");

        play.command(Command::MarkFaultFixed { fault: fault("a").id(), fixed: true });
        play.command(Command::MarkFaultFixed { fault: fault("a").id(), fixed: false });
        assert_eq!(state_of(&play, "a"), FaultState::New);
    }

    #[test]
    fn a_fixed_error_is_not_studied() {
        let mut play = Play::new();
        play.command(Command::ReportFault(fault("a")));
        play.command(Command::MarkFaultFixed { fault: fault("a").id(), fixed: true });
        play.command(Command::LinkMaintainer { workspace: "ws".into(), source: "/code/repo".into() });
        assert_eq!(state_of(&play, "a"), FaultState::Fixed);
        assert!(play.state.threads.is_empty());
    }

    #[test]
    fn a_source_folder_that_the_app_does_not_know_opens_first() {
        let mut play = Play::new();
        play.command(Command::ReportFault(fault("a")));
        play.command(Command::LinkMaintainer { workspace: "ws".into(), source: "/code/app".into() });
        assert!(play.took(|e| matches!(e, Effect::OpenRepo { .. })));
        assert_eq!(state_of(&play, "a"), FaultState::New);
        play.fact(Fact::RepoOpened { workspace: "ws".into(), repo: repo("app", "/code/app") });
        assert_eq!(state_of(&play, "a"), FaultState::Studying);
    }

    #[test]
    fn the_link_stops_and_the_errors_wait_again() {
        let mut play = linked();
        play.command(Command::ReportFault(fault("a")));
        let watcher = watcher(&play);
        play.command(Command::UnlinkMaintainer);
        assert!(play.took(|e| matches!(e, Effect::CloseSession { .. })));
        assert!(play.thread(&watcher).archived);
        assert_eq!(state_of(&play, "a"), FaultState::New);
        assert_eq!(play.state.settings.maintainer, None);
    }

    #[test]
    fn a_window_cannot_change_the_source_through_the_settings() {
        let mut play = linked();
        let mut settings = play.state.settings.clone();
        let maintainer = settings.maintainer.as_mut().unwrap();
        maintainer.source = "/elsewhere".into();
        maintainer.on = false;
        play.command(Command::UpdateSettings(settings.into()));
        let maintainer = play.state.settings.maintainer.as_ref().unwrap();
        assert_eq!(maintainer.source, std::path::Path::new("/code/repo"));
        assert!(!maintainer.on);
    }
}

#[test]
fn a_block_goes_out_of_its_file_only_between_turns_and_leaves_a_note() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "Fix it", SendWhen::Now);
    let checkpoint =
        Checkpoint { id: "c1".into(), thread: "a".into(), turn: "t1".into(), repos: Vec::new(), at: play.now };
    play.fact(Fact::CheckpointMade { checkpoint });
    let block = RevertedBlock {
        repo: "repo".into(),
        path: "src/db.ts".into(),
        line: 12,
        context: "fn read()".into(),
        back: false,
    };
    let revert = Command::RevertBlock { checkpoint: "c1".into(), block: block.clone(), old_path: None };
    assert_eq!(play.refused(revert.clone()), RefusalCode::WrongState, "Claude still writes");
    play.end("a");
    play.command(revert);
    assert!(play.took(|e| matches!(e, Effect::RevertBlock { paths, .. } if paths == &["src/db.ts"])));
    let gone = Command::RevertBlock { checkpoint: "c9".into(), block: block.clone(), old_path: None };
    assert_eq!(play.refused(gone), RefusalCode::NotFound);

    play.fact(Fact::Restored { checkpoint: "c1".into(), files: 1, block: Some(block.clone()) });
    let note = play.state.turns.values().max_by_key(|turn| turn.index).unwrap();
    assert_eq!(note.origin, Origin::Restored { checkpoint: "c1".into(), files: 1, block: Some(block) });
    assert!(!note.origin.calls_claude(), "the note waits for the next message");
}

fn rewind(turn: &str, text: Option<&str>) -> Command {
    Command::Rewind { thread: "a".into(), turn: turn.into(), files: false, text: text.map(Into::into) }
}

#[test]
fn the_conversation_goes_back_only_between_two_turns() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    assert_eq!(play.refused(rewind("t1", None)), RefusalCode::WrongState);
    play.end("a");
    assert_eq!(play.refused(rewind("t1", Some("  "))), RefusalCode::Invalid);
    play.effects.clear();
    play.command(rewind("t1", None));
    assert!(play.took(|e| matches!(e, Effect::Rewind { turn, files: false, text: None, .. } if turn.as_str() == "t1")));
}

#[test]
fn a_rewound_thread_forgets_the_turns_and_resumes_at_the_last_kept_answer() {
    let mut play = Play::new();
    play.open_thread("a");
    play.agent("a", AgentFact::Ready(SessionFacts { session: "s1".into(), model: None }));
    play.say("a", "t1", "One", SendWhen::Now);
    play.end("a");
    play.say("a", "t2", "Two", SendWhen::Now);
    play.end("a");
    play.effects.clear();
    play.fact(Fact::Rewound { thread: "a".into(), at: Some("m1".into()), dropped: vec!["t2".into()], text: None });
    assert!(!play.state.turns.contains_key(&"t2".into()));
    assert_eq!(play.thread("a").resume_at, Some(ResumeAt { message: "m1".into(), fork: false }));
    assert_eq!(play.thread("a").session.as_deref(), Some("s1"));
    assert!(play.took(|e| matches!(e, Effect::Reconfigure { .. })), "the next start takes the new point");
    play.agent("a", AgentFact::Ready(SessionFacts { session: "s1".into(), model: None }));
    assert_eq!(play.thread("a").resume_at, None, "a start uses the point once");
}

#[test]
fn a_changed_message_replaces_its_turn_and_leaves_at_once() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    play.end("a");
    play.effects.clear();
    let text = Some("One, but shorter".to_string());
    play.fact(Fact::Rewound { thread: "a".into(), at: None, dropped: vec!["t1".into()], text });
    assert_eq!(play.thread("a").session, None, "without an answer to keep, a new conversation starts");
    let turn = play.state.turns.values().find(|turn| turn.text == "One, but shorter").unwrap();
    assert_eq!(turn.state, TurnState::Running);
    assert!(play.took(|e| matches!(e, Effect::Prompt { .. })));
}

#[test]
fn a_branch_is_a_new_thread_that_continues_the_old_conversation() {
    let mut play = Play::new();
    play.open_thread("a");
    play.agent("a", AgentFact::Ready(SessionFacts { session: "s1".into(), model: None }));
    play.say("a", "t1", "Find why the pages are cut", SendWhen::Now);
    play.end("a");
    play.effects.clear();
    let branch = || Command::Branch { id: "b".into(), thread: "a".into(), turn: "t1".into() };
    play.command(branch());
    assert!(play.took(|e| matches!(e, Effect::Branch { id, .. } if id.as_str() == "b")));
    play.fact(Fact::Branched { id: "b".into(), thread: "a".into(), turn: 0, at: "m1".into() });
    let (old, new) = (play.thread("a").clone(), play.thread("b").clone());
    assert_eq!((new.title, new.session, new.cwd), (old.title, old.session, old.cwd));
    assert_eq!(new.resume_at, Some(ResumeAt { message: "m1".into(), fork: true }));
    assert_eq!(new.branched_from, Some(Branched { thread: "a".into(), turn: 0 }));
    play.command(branch());
    assert!(!play.took(|e| matches!(e, Effect::Branch { .. })), "the same branch opens once");
}

#[test]
fn a_workspace_keeps_the_look_that_the_user_chose() {
    let mut play = Play::new();
    let look =
        WorkspaceLook { hue: Some(2), art: Some(Art::Dots), emblem: 3, top_line: false, ..WorkspaceLook::default() };
    play.command(Command::SetWorkspaceLook { workspace: "ws".into(), look: look.clone() });
    play.command(Command::RenameWorkspace { workspace: "ws".into(), name: "Lab".into() });
    assert_eq!(play.state.workspaces[&"ws".into()].look, look);
    let gone = Command::SetWorkspaceLook { workspace: "gone".into(), look };
    assert_eq!(play.refused(gone), RefusalCode::NotFound);
}

#[test]
fn an_image_of_the_user_goes_through_a_copy_and_a_dropped_one_is_cleaned() {
    let mut play = Play::new();
    let source = "/home/you/photo.jpg".into();
    play.command(Command::SetWorkspaceImage { workspace: "ws".into(), slot: ImageSlot::Band, source });
    assert!(play.took(|e| matches!(e, Effect::KeepImage { slot: ImageSlot::Band, .. })));
    let file: std::path::PathBuf = "/state/images/a-1024.png".into();
    play.fact(Fact::ImageKept { workspace: "ws".into(), slot: ImageSlot::Band, file: file.clone() });
    let look = play.state.workspaces[&"ws".into()].look.clone();
    assert_eq!(look.band_image, Some(Picture::new(file.clone())));
    let framed = Picture { zoom: 150, x: -12, ..Picture::new(file) };
    let framed = WorkspaceLook { band_image: Some(framed), ..look };
    play.command(Command::SetWorkspaceLook { workspace: "ws".into(), look: framed.clone() });
    assert!(!play.took(|e| matches!(e, Effect::SweepImages)), "a new frame keeps the copy");
    let dropped = WorkspaceLook { band_image: None, ..framed };
    play.command(Command::SetWorkspaceLook { workspace: "ws".into(), look: dropped });
    assert!(play.took(|e| matches!(e, Effect::SweepImages)), "the copy that no workspace shows goes");
    let gone =
        Command::SetWorkspaceImage { workspace: "gone".into(), slot: ImageSlot::Emblem, source: "/a.png".into() };
    assert_eq!(play.refused(gone), RefusalCode::NotFound);
}

#[test]
fn claude_withdraws_a_point_only_when_the_user_agrees() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let thread = play.launch();
    let point = play.draft(&thread, 316);
    let withdraw = |point: &str, reason: &str| json!({ "point": point, "reason": reason });
    let refused = |reply: Option<ToolReply>| matches!(reply, Some(ToolReply::Error(_)));
    assert!(refused(play.tool(&thread, "withdraw_point", withdraw(point.as_str(), " "))), "a reason is needed");
    let unknown = play.tool(&thread, "withdraw_point", withdraw("m_none", "It holds no more."));
    assert!(matches!(unknown, Some(ToolReply::Error(text)) if text.contains("read_review")));

    let reply = play.tool(&thread, "withdraw_point", withdraw(point.as_str(), "The node cuts the text too."));
    assert_eq!(reply, None, "Claude waits for the user");
    assert!(play.state.messages.contains_key(&point), "the point stays until the user agrees");
    assert_eq!(play.thread(&thread).status, ThreadStatus::Waiting);
    let decision = DecisionId::from("call");
    assert!(
        matches!(&play.state.decisions[&decision].kind, DecisionKind::Withdraw { reason, .. } if reason == "The node cuts the text too.")
    );

    play.command(Command::Decide { decision, answer: Answer::Allow { always: false } });
    assert!(!play.state.messages.contains_key(&point), "the point is gone");
    let agreed = ToolReply::Text("The user agreed. The point is gone.".into());
    assert!(play.took(|e| matches!(e, Effect::AnswerTool { reply, .. } if *reply == agreed)));
    assert_eq!(play.thread(&thread).status, ThreadStatus::Working);
}

#[test]
fn the_user_keeps_a_point_and_tells_claude_why() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let thread = play.launch();
    let point = play.draft(&thread, 316);
    play.tool(&thread, "withdraw_point", json!({ "point": point.as_str(), "reason": "It holds no more." }));
    let answer = Answer::Deny { reason: Some(" The cut is on purpose ".into()) };
    play.command(Command::Decide { decision: "call".into(), answer });
    assert!(play.state.messages.contains_key(&point));
    let kept = ToolReply::Text("The point stays. The user says: The cut is on purpose".into());
    assert!(play.took(|e| matches!(e, Effect::AnswerTool { reply, .. } if *reply == kept)));
}

#[test]
fn claude_cannot_withdraw_a_point_of_the_user() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let thread = play.launch();
    play.command(Command::AddMessage {
        pull: "p".into(),
        anchor: Anchor { path: "a".into(), side: DiffSide::New, line: 1, text: String::new() },
        kind: MessageKind::Question,
        text: "Why?".into(),
    });
    let mine = play.state.messages.keys().next().expect("the point of the user").clone();
    let reply = play.tool(&thread, "withdraw_point", json!({ "point": mine.as_str(), "reason": "It holds no more." }));
    assert!(matches!(reply, Some(ToolReply::Error(text)) if text.contains("the user wrote this point")));
    assert!(!play.state.decisions.values().any(|d| matches!(d.kind, DecisionKind::Withdraw { .. })));
}

fn update(point: &MessageId, text: &str) -> Value {
    json!({ "point": point.as_str(), "text": text, "kind": "suggestion", "reason": "The user explained the code." })
}

#[test]
fn claude_rewrites_at_once_a_point_that_the_user_did_not_touch() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let thread = play.launch();
    let point = play.draft(&thread, 316);
    let empty = json!({ "point": point.as_str(), "text": " ", "reason": "It reads better." });
    assert!(matches!(play.tool(&thread, "update_point", empty), Some(ToolReply::Error(_))), "a text is needed");

    let reply = play.tool(&thread, "update_point", update(&point, "The node reads the key twice."));
    assert_eq!(reply, Some(ToolReply::Text("Point changed.".into())));
    let message = &play.state.messages[&point];
    assert_eq!(message.text, "The node reads the key twice.");
    assert_eq!(message.original.as_deref(), Some("The node reads the key twice."), "Restore brings back this text");
    assert_eq!((message.kind, message.title.as_str()), (MessageKind::Suggestion, "A reader remains"));
    assert!(!play.state.decisions.values().any(|d| matches!(d.kind, DecisionKind::Rewrite { .. })));
}

#[test]
fn claude_asks_before_it_replaces_the_words_of_the_user() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let thread = play.launch();
    let point = play.draft(&thread, 316);
    play.command(Command::EditMessage { message: point.clone(), text: Some("My words.".into()), kind: None });

    assert_eq!(play.tool(&thread, "update_point", update(&point, "New words.")), None, "Claude waits for the user");
    assert_eq!(play.state.messages[&point].text, "My words.");
    assert_eq!(play.thread(&thread).status, ThreadStatus::Waiting);

    play.command(Command::Decide { decision: "call".into(), answer: Answer::Allow { always: false } });
    let message = &play.state.messages[&point];
    assert_eq!((message.text.as_str(), message.original.as_deref()), ("New words.", Some("New words.")));
    assert_eq!(message.kind, MessageKind::Suggestion);
    let agreed = ToolReply::Text("The user agreed. The point has your text.".into());
    assert!(play.took(|e| matches!(e, Effect::AnswerTool { reply, .. } if *reply == agreed)));
}

#[test]
fn the_user_keeps_their_words_and_tells_claude_why() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let thread = play.launch();
    let point = play.draft(&thread, 316);
    play.command(Command::EditMessage { message: point.clone(), text: Some("My words.".into()), kind: None });
    play.tool(&thread, "update_point", update(&point, "New words."));
    let answer = Answer::Deny { reason: Some(" Mine say it better ".into()) };
    play.command(Command::Decide { decision: "call".into(), answer });
    assert_eq!(play.state.messages[&point].text, "My words.");
    let kept = ToolReply::Text("The point keeps the text of the user. The user says: Mine say it better".into());
    assert!(play.took(|e| matches!(e, Effect::AnswerTool { reply, .. } if *reply == kept)));
}

#[test]
fn claude_cannot_rewrite_a_point_of_the_user_or_block_without_proof() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let thread = play.launch();
    play.command(Command::AddMessage {
        pull: "p".into(),
        anchor: Anchor { path: "a".into(), side: DiffSide::New, line: 1, text: String::new() },
        kind: MessageKind::Question,
        text: "Why?".into(),
    });
    let mine = play.state.messages.keys().next().expect("the point of the user").clone();
    let reply = play.tool(&thread, "update_point", update(&mine, "Why this?"));
    assert!(matches!(reply, Some(ToolReply::Error(text)) if text.contains("only the user changes it")));

    let mut input = message_input(316, "let x = row.full_text;");
    input["kind"] = json!("question");
    input["proof"]["proven"] = json!("unconfirmed");
    play.tool(&thread, "add_point", input);
    let guess = play.state.messages.values().find(|m| m.anchor.line == 316).expect("the point").id.clone();
    let block = json!({ "point": guess.as_str(), "text": "It breaks.", "kind": "blocking", "reason": "Worse." });
    let reply = play.tool(&thread, "update_point", block);
    assert!(matches!(reply, Some(ToolReply::Error(text)) if text.contains("does not block")));
}

#[test]
fn the_agents_of_a_thread_post_to_each_other_and_each_reply_gives_the_new_posts() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "Find why big files are slow", SendWhen::Now);
    for (call, name) in [("bench", "Bench big files"), ("fix", "Fix the reader")] {
        let input = json!({});
        let target = name.to_string();
        let start = AgentFact::ToolStart {
            call: call.into(),
            name: "Agent".into(),
            verb: ToolVerb::Agent,
            target,
            input,
            parent: None,
        };
        play.agent("a", start);
    }

    let shared = play.team("a", Some("bench"), "share", json!({ "text": "The reader loads the whole file." }));
    assert_eq!(shared, "Posted.\n\nNo new posts.");
    play.team("a", Some("bench"), "report", json!({ "text": "Benching 40 MB" }));
    let read = play.team("a", Some("fix"), "read_team", json!({}));
    assert!(read.contains("fact from Bench big files: The reader loads the whole file."), "{read}");
    assert!(!read.contains("Benching"), "a report is for the user only");
    assert_eq!(play.team("a", Some("fix"), "read_team", json!({})), "No new posts.");

    let asked = play.team("a", Some("fix"), "ask", json!({ "text": "Stream or map the file?" }));
    let question =
        play.state.posts.values().find(|post| post.kind == PostKind::Question).expect("the question").clone();
    assert!(!asked.contains("post_"), "an agent copies the ids that it reads into its posts: {asked}");
    assert_eq!(question.to, Some(Member::You), "a question goes to the user unless it names someone");
    let posts: Vec<&Post> = play.state.posts.values().collect();
    assert!(question.asks_you(&posts));
    let main = play.team("a", None, "read_team", json!({}));
    assert!(main.contains("fact from Bench big files") && !main.contains("Stream or map"), "{main}");

    let answer = json!({ "question": question.id.as_str(), "text": "Stream it." });
    play.team("a", None, "answer", answer);
    let read = play.team("a", Some("fix"), "read_team", json!({}));
    assert!(read.contains("answer from claude to \"Stream or map the file?\": Stream it."), "{read}");
    let posts: Vec<&Post> = play.state.posts.values().collect();
    assert!(!question.asks_you(&posts), "the question has its answer");

    play.team("a", Some("fix"), "ask", json!({ "text": "Which test fails?", "to": "claude" }));
    let main = play.team("a", None, "read_team", json!({}));
    let to_claude = play.state.posts.values().find(|post| post.text == "Which test fails?").expect("the question");
    assert!(main.contains(&format!("question {} from Fix the reader: Which test fails?", to_claude.id)), "{main}");

    let lost = play.team("a", Some("fix"), "share", json!({ "text": "Done.", "to": "Nobody" }));
    assert!(lost.contains("no agent named Nobody"), "{lost}");
}

#[test]
fn a_post_of_the_user_waits_for_a_working_agent_and_goes_to_claude_otherwise() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "Find why big files are slow", SendWhen::Now);
    let start = AgentFact::ToolStart {
        call: "bench".into(),
        name: "Agent".into(),
        verb: ToolVerb::Agent,
        target: "Bench big files".into(),
        input: json!({}),
        parent: None,
    };
    play.agent("a", start);
    let post =
        |to: Option<Member>, text: &str| Command::Post { thread: "a".into(), to, text: text.into(), answers: None };
    let turns =
        |play: &Play| play.state.turns.values().filter(|turn| matches!(turn.origin, Origin::Post { .. })).count();

    play.command(post(Some(Member::Agent("bench".into())), "Measure 100k lines too."));
    assert_eq!(turns(&play), 0, "the agent reads it in its next team tool");
    let read = play.team("a", Some("bench"), "read_team", json!({}));
    assert!(read.contains("fact from the user: Measure 100k lines too."), "{read}");

    play.command(post(None, "Keep the old reader."));
    let to_all = play.state.posts.values().find(|post| post.text == "Keep the old reader.").unwrap().clone();
    let turn = play.state.turns.values().find(|turn| turn.origin == Origin::Post { post: to_all.id.clone() });
    assert_eq!(turn.map(|turn| (turn.text.as_str(), turn.sent)), Some(("Keep the old reader.", true)));
    assert_eq!(to_all.read_by, [None], "Claude has it as a message, not in its next team tool");
    assert!(play.team("a", Some("bench"), "read_team", json!({})).contains("Keep the old reader."));

    play.agent("a", AgentFact::ToolEnd { call: "bench".into(), output: Blob::inline("1.9 s"), state: ToolState::Done });
    play.command(post(Some(Member::Agent("bench".into())), "Measure it again."));
    assert_eq!(turns(&play), 2, "an agent that ended reads nothing, so Claude gets the post");
}
