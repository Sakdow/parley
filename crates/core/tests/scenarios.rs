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

    fn keep(&mut self, message: &MessageId) {
        self.command(Command::KeepMessages { messages: vec![message.clone()] });
    }

    /// What the merge or the close of the pull request `p` waits for.
    fn end_of_pull(&self) -> Option<SendState> {
        self.state.pulls[&"p".into()].review.end.as_ref().map(|end| end.state.clone())
    }

    fn draft(&mut self, thread: &str, line: u32) -> MessageId {
        let reply = self.tool(thread, "add_point", message_input(line, "let x = row.full_text;"));
        let id = self.state.messages.values().find(|m| m.anchor.line == line).expect("the draft exists").id.clone();
        assert_eq!(reply, Some(ToolReply::Text(format!("Draft saved on line {line}. Its id is `{}`.", id.as_str()))));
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

    play.agent("a", AgentFact::Took { turn: "t2".into(), after: None });
    assert!(!play.state.turns.contains_key(&"t1".into()), "the first turn is finished");
    assert_eq!(play.turn("t2").state, TurnState::Running);
    assert!(play.took(|e| matches!(e, Effect::Measure { turn, .. } if turn.as_str() == "t1")));
    assert!(play.took(|e| matches!(e, Effect::Checkpoint { turn, .. } if turn.as_str() == "t2")));

    play.end("a");
    assert!(!play.effects.iter().any(|e| matches!(e, Effect::Prompt { .. })));
    assert_eq!(play.thread("a").status, ThreadStatus::Idle);
}

#[test]
fn a_turn_that_another_message_ends_names_the_last_answer_of_claude() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    play.say("a", "t2", "No, the other file", SendWhen::Now);
    let took = play.agent("a", AgentFact::Took { turn: "t2".into(), after: Some("answer".into()) });
    let reply = took.changes.iter().find_map(|change| match change {
        Change::Turn(turn) if turn.id.as_str() == "t1" => Some((turn.state.clone(), turn.reply.clone())),
        _ => None,
    });
    assert_eq!(reply, Some((TurnState::Done, Some("answer".into()))));
    assert!(play.turn("t2").during && play.turn("t2").reply.is_none());
}

#[test]
fn a_stop_before_the_message_left_says_that_claude_did_not_read_it() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    play.command(Command::Stop { thread: "a".into() });
    let ended = play.agent("a", AgentFact::Unread { turn: "t1".into() });
    let is_unread = |change: &Change| matches!(change, Change::Turn(turn) if turn.state == TurnState::Stopped && !turn.sent && turn.text == "One");
    assert!(ended.changes.iter().any(is_unread), "{:?}", ended.changes);
    assert_eq!(play.thread("a").status, ThreadStatus::Idle);
}

#[test]
fn the_session_of_a_thread_cannot_take_the_message_of_another_thread() {
    let mut play = Play::new();
    play.open_thread("a");
    play.open_thread("b");
    play.say("a", "t1", "One", SendWhen::Now);
    play.say("a", "t2", "Two", SendWhen::Now);
    play.agent("b", AgentFact::Took { turn: "t2".into(), after: None });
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

    play.agent("a", AgentFact::Took { turn: "t3".into(), after: None });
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

/// The turns of the thread in the order of the screen, without the finished ones that the core forgets.
fn in_order(play: &Play, thread: &str) -> Vec<String> {
    let mut turns: Vec<&Turn> = play.state.turns.values().filter(|turn| turn.thread.as_str() == thread).collect();
    turns.sort_by_key(|turn| turn.index);
    turns.iter().map(|turn| turn.id.to_string()).collect()
}

#[test]
fn a_message_that_passes_the_ones_that_wait_takes_its_place_before_them() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    for turn in ["t2", "t3", "t4"] {
        play.say("a", turn, turn, SendWhen::AfterTurn);
    }
    play.command(queued("t4", QueuedAction::SendNow));
    assert_eq!(in_order(&play, "a"), ["t1", "t4", "t2", "t3"], "Claude reads the fourth one before the two others");
    play.say("a", "t5", "Now", SendWhen::Now);
    assert_eq!(in_order(&play, "a"), ["t1", "t4", "t5", "t2", "t3"]);
    let places = |play: &Play| ["t2", "t3"].map(|turn| play.turn(turn).index);
    let before = places(&play);
    play.agent("a", AgentFact::Took { turn: "t4".into(), after: None });
    play.agent("a", AgentFact::Took { turn: "t5".into(), after: None });
    play.end("a");
    assert_eq!(play.turn("t2").state, TurnState::Running);
    assert_eq!(places(&play), before, "a message at its place keeps it");

    play.agent("a", tool_start("read", None));
    play.agent("a", AgentFact::Exited { code: Some(1), detail: String::new(), memory: None, stopped: false });
    play.say("a", "t6", "Six", SendWhen::AfterTurn);
    play.command(Command::Stop { thread: "a".into() });
    play.say("a", "t7", "Seven", SendWhen::Now);
    play.say("a", "t8", "Eight", SendWhen::AfterTurn);
    play.agent("a", AgentFact::Prompted { text: "From the phone".into() });
    let order = in_order(&play, "a");
    assert_eq!(order.last().map(String::as_str), Some("t8"), "a message from the phone passes it too: {order:?}");
}

#[test]
fn a_message_that_waits_leaves_after_what_happened_in_the_meantime() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    play.say("a", "t2", "Two", SendWhen::AfterTurn);
    play.command(Command::JoinReview { pull: "p".into(), thread: "a".into() });
    let joined = play.state.next_turn[&"a".into()] - 1;
    play.end("a");
    assert_eq!(play.turn("t2").state, TurnState::Running);
    assert!(play.turn("t2").index > joined, "Claude learns the review with this message");
}

#[test]
fn a_message_that_claude_never_read_leaves_again_after_a_crash() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    play.say("a", "t2", "Two", SendWhen::Now);
    play.agent("a", AgentFact::Exited { code: Some(1), detail: String::new(), memory: None, stopped: false });
    assert!(matches!(play.thread("a").status, ThreadStatus::Failed { .. }));
    assert!(!play.turn("t2").sent);
    play.effects.clear();
    play.command(Command::Resume { thread: "a".into() });
    play.end("a");
    assert!(play.took(|e| matches!(e, Effect::Prompt { turn, .. } if turn.as_str() == "t2")));
}

#[test]
fn a_message_that_did_not_leave_goes_before_the_next_one() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    let refusal = Refusal::new(RefusalCode::Offline, "no network");
    play.agent("a", AgentFact::NotSent { turn: "t1".into(), refusal });
    play.effects.clear();
    play.say("a", "t2", "Two", SendWhen::Now);
    let sent = |effect: &Effect| match effect {
        Effect::Prompt { turn, .. } => Some(turn.to_string()),
        _ => None,
    };
    assert_eq!(play.effects.iter().filter_map(sent).collect::<Vec<_>>(), ["t1", "t2"]);
    let first = play.turn("t1");
    assert_eq!((&first.state, &first.failure, first.ended_at), (&TurnState::Running, &None, None));
}

#[test]
fn a_message_that_did_not_leave_goes_before_the_ones_that_wait() {
    for resumes in [true, false] {
        let mut play = Play::new();
        play.open_thread("a");
        play.say("a", "t1", "One", SendWhen::Now);
        play.say("a", "t2", "Two", SendWhen::AfterTurn);
        let refusal = Refusal::new(RefusalCode::ClaudeMissing, "no program");
        play.agent("a", AgentFact::NotSent { turn: "t1".into(), refusal });
        assert!(matches!(play.turn("t1").state, TurnState::Failed { .. }), "the thread shows why");
        if resumes {
            play.command(Command::Resume { thread: "a".into() });
        } else {
            play.say("a", "t3", "Three", SendWhen::Now);
        }
        for turn in ["t1", "t2"] {
            assert_eq!(play.turn(turn).state, TurnState::Running, "{turn} leaves in its place");
            play.end("a");
        }
    }
}

#[test]
fn a_message_that_comes_before_the_answer_of_a_stop_leaves() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    play.command(Command::Stop { thread: "a".into() });
    play.say("a", "t2", "Two", SendWhen::AfterTurn);
    play.agent("a", AgentFact::Unread { turn: "t1".into() });
    assert_eq!(play.turn("t2").state, TurnState::Running);
}

#[test]
fn a_sign_in_does_not_read_a_merged_pull_request_again() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let review = play.launch();
    play.agent(&review, signed_out());
    play.see_pull(Pull { state: PullState::Merged, ..play.state.pulls[&"p".into()].clone() });
    play.fact(Fact::SignedIn { since: Timestamp(0) });
    assert!(!play.state.turns.values().any(|turn| turn.state.is_open()));
}

#[test]
fn a_waiting_message_that_did_not_leave_says_so_and_frees_the_thread() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    play.say("a", "t2", "Two", SendWhen::Now);
    play.end("a");
    assert_eq!(play.thread("a").status, ThreadStatus::Working, "Claude Code has the second message");
    let refusal = Refusal::new(RefusalCode::Offline, "no network");
    let ended = play.agent("a", AgentFact::NotSent { turn: "t2".into(), refusal: refusal.clone() });
    let is_told = |change: &Change| matches!(change, Change::Turn(turn) if !turn.sent && turn.failure == Some(TurnFailure::NotSent(refusal.clone())));
    assert!(ended.changes.iter().any(is_told), "{:?}", ended.changes);
    assert_eq!(play.thread("a").status, ThreadStatus::Idle);
}

#[test]
fn a_message_that_comes_after_a_stop_leaves_when_the_turn_ends() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    play.say("a", "t2", "Two", SendWhen::AfterTurn);
    play.command(Command::Stop { thread: "a".into() });
    play.say("a", "t3", "Three", SendWhen::AfterTurn);
    stop(&mut play, "a");
    assert_eq!(play.turn("t3").state, TurnState::Running);
    assert!(!play.took(prompt_of("t2")), "the stop took the message that waited before it");
}

fn signed_out() -> AgentFact {
    let error = Some(SIGNED_OUT.to_owned());
    AgentFact::TurnEnd { usage: Usage::default(), stopped: false, error, alone: false, reply: None }
}

fn limited(play: &mut Play, thread: &str) {
    let error = Some(LIMIT_REACHED.to_owned());
    play.agent(
        thread,
        AgentFact::TurnEnd { usage: Usage::default(), stopped: false, error, alone: false, reply: None },
    );
    play.agent(thread, AgentFact::Limited { until: play.now + Duration::from_secs(60) });
}

fn pass_time(play: &mut Play, secs: u64) {
    play.now = play.now + Duration::from_secs(secs);
    play.fact(Fact::LimitEnded);
}

#[test]
fn the_end_of_the_limit_starts_again_only_what_still_waits_for_it() {
    let mut play = Play::new();
    for thread in ["waits", "stopped", "archived", "wrote", "fails", "silent"] {
        play.open_thread(thread);
        play.say(thread, &format!("{thread}-1"), "Go", SendWhen::Now);
    }
    for thread in ["waits", "stopped", "archived", "wrote"] {
        limited(&mut play, thread);
        assert!(play.thread(thread).goes_on().is_some());
    }
    let ends = |error: &str| AgentFact::TurnEnd {
        usage: Usage::default(),
        stopped: false,
        error: Some(error.into()),
        alone: false,
        reply: None,
    };
    play.agent("fails", ends("API Error: 529"));
    play.agent("fails", AgentFact::Limited { until: play.now + Duration::from_secs(60) });
    play.agent("silent", ends(LIMIT_REACHED));
    play.command(Command::Stop { thread: "stopped".into() });
    play.command(Command::Archive { thread: "archived".into() });
    play.say("wrote", "wrote-2", "Something else", SendWhen::Now);
    play.end("wrote");

    pass_time(&mut play, 60);
    assert!(!play.state.turns.values().any(|turn| turn.state.is_open()), "the clock of the plan can be late");
    pass_time(&mut play, 5);
    let open: Vec<&Turn> = play.state.turns.values().filter(|turn| turn.state.is_open()).collect();
    assert_eq!(open.iter().map(|turn| turn.thread.as_str()).collect::<Vec<_>>(), ["waits"]);
    assert_eq!(open[0].text, "Continue.");
}

#[test]
fn a_thread_that_hits_the_limit_again_waits_for_the_next_end() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "a-1", "Go", SendWhen::Now);
    limited(&mut play, "a");
    let first = play.thread("a").goes_on().unwrap();
    pass_time(&mut play, 65);
    limited(&mut play, "a");
    pass_time(&mut play, 1);
    assert!(play.thread("a").status.is_limited(), "one start for each end");
    assert!(play.thread("a").goes_on().unwrap() > first);
    pass_time(&mut play, 65);
    assert_eq!(play.thread("a").status, ThreadStatus::Working);

    play.end("a");
    play.say("a", "a-2", "Then this", SendWhen::Now);
    let error = Some(LIMIT_REACHED.to_owned());
    play.agent("a", AgentFact::TurnEnd { usage: Usage::default(), stopped: false, error, alone: false, reply: None });
    play.agent("a", AgentFact::Limited { until: play.now });
    assert_eq!(play.thread("a").goes_on(), None, "a time that is over gives no wait");
    play.command(Command::Resume { thread: "a".into() });
    assert_eq!(play.thread("a").status, ThreadStatus::Working);
}

fn no_network() -> AgentFact {
    let error = Some("API Error: Unable to connect to API".to_owned());
    AgentFact::TurnEnd { usage: Usage::default(), stopped: false, error, alone: false, reply: None }
}

/// Limited, then the end of the limit: the app started the thread alone.
fn started_alone() -> Play {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "a-1", "Go", SendWhen::Now);
    limited(&mut play, "a");
    pass_time(&mut play, 65);
    assert_eq!(runs(&play), Some("Continue."));
    play
}

#[test]
fn a_start_of_the_app_that_fails_comes_again_later_each_time_and_then_waits_for_the_user() {
    let mut play = started_alone();
    for minutes in [1, 2, 5, 15, 30, 60] {
        play.effects.clear();
        play.agent("a", no_network());
        let at = play.thread("a").goes_on().expect("the app tries again");
        assert_eq!(at.since(play.now), Duration::from_secs(minutes * 60));
        assert!(!play.took(|effect| matches!(effect, Effect::NotifyEnd { .. })), "the user has nothing to do");
        pass_time(&mut play, minutes * 60 - 5);
        assert_eq!(runs(&play), None);
        play.now = play.now + Duration::from_secs(10);
        let again = play.fact(Fact::LimitEnded).changes;
        assert_eq!(runs(&play), Some("Continue."));
        let gone = again.iter().filter(|change| matches!(change, Change::TurnGone(..))).count();
        assert_eq!(gone, 1, "a start that did nothing leaves the conversation");
    }
    play.effects.clear();
    play.agent("a", no_network());
    assert_eq!(play.thread("a").goes_on(), None);
    assert!(play.took(|effect| matches!(effect, Effect::NotifyEnd { .. })));
    play.command(Command::Resume { thread: "a".into() });
    play.agent("a", no_network());
    assert_eq!(play.thread("a").goes_on(), None, "the user started this one");
}

#[test]
fn an_answer_or_a_message_ends_the_new_starts_of_the_app() {
    let mut play = started_alone();
    play.agent("a", no_network());
    pass_time(&mut play, 65);
    play.agent("a", AgentFact::Text { text: "I read the notes.".into(), parent: None });
    play.end("a");
    play.say("a", "a-2", "Then this", SendWhen::Now);
    play.agent("a", no_network());
    assert_eq!((play.thread("a").goes_on(), play.thread("a").tries), (None, 0));

    let mut play = started_alone();
    play.agent("a", no_network());
    play.say("a", "a-2", "Something else", SendWhen::Now);
    play.agent("a", no_network());
    assert_eq!(play.thread("a").goes_on(), None);
    assert_eq!(play.turn("a-2").text, "Something else");
}

#[test]
fn a_plan_that_starts_late_refuses_one_time_more_and_the_thread_still_goes_on() {
    let mut play = started_alone();
    let error = Some(LIMIT_REACHED.to_owned());
    play.agent("a", AgentFact::TurnEnd { usage: Usage::default(), stopped: false, error, alone: false, reply: None });
    play.agent("a", AgentFact::Limited { until: Timestamp(play.now.0 - 1) });
    assert!(play.thread("a").goes_on().is_some(), "the end that the plan gives is over on this computer");
    pass_time(&mut play, 65);
    assert_eq!(runs(&play), Some("Continue."));
}

#[test]
fn a_limit_that_ends_before_its_time_starts_what_waits_for_it() {
    let mut play = Play::new();
    for thread in ["waits", "tries"] {
        play.open_thread(thread);
        play.say(thread, &format!("{thread}-1"), "Go", SendWhen::Now);
    }
    limited(&mut play, "tries");
    pass_time(&mut play, 65);
    play.agent("tries", no_network());
    limited(&mut play, "waits");
    play.fact(Fact::LimitLifted);
    assert_eq!(play.thread("waits").status, ThreadStatus::Working);
    assert!(play.thread("tries").goes_on().is_some(), "it waits for the network, and not for the plan");
}

#[test]
fn the_undo_of_an_archive_gives_the_wait_back_before_its_end() {
    for (secs, waits) in [(1, true), (600, false)] {
        let mut play = Play::new();
        play.open_thread("a");
        play.say("a", "a-1", "Go", SendWhen::Now);
        limited(&mut play, "a");
        let at = play.thread("a").goes_on();
        play.command(Command::Archive { thread: "a".into() });
        assert_eq!(play.thread("a").goes_on(), None);
        pass_time(&mut play, secs);
        play.command(Command::Unarchive { thread: "a".into() });
        assert_eq!(play.thread("a").goes_on(), at.filter(|_| waits));
        assert_eq!(play.thread("a").status.is_limited(), waits);
        pass_time(&mut play, 65);
        assert_eq!(runs(&play).is_some(), waits, "a thread that comes back later starts nothing alone");
    }
}

#[test]
fn the_user_goes_on_after_a_wait_that_they_stopped() {
    for text in ["Go", "/compact keep the plan"] {
        let mut play = Play::new();
        play.open_thread("a");
        play.say("a", "a-1", text, SendWhen::Now);
        limited(&mut play, "a");
        play.command(Command::Stop { thread: "a".into() });
        pass_time(&mut play, 65);
        assert_eq!(runs(&play), None);
        play.command(Command::Resume { thread: "a".into() });
        assert_eq!(runs(&play), Some(if text == "Go" { "Continue." } else { text }));
    }
}

#[test]
fn a_pass_that_the_limit_stopped_reads_the_pull_request_again_only_if_it_is_open() {
    for state in [PullState::Open, PullState::Merged] {
        let mut play = Play::new();
        play.see_pull(pull("p"));
        let review = play.launch();
        limited(&mut play, &review);
        play.see_pull(Pull { state, ..play.state.pulls[&"p".into()].clone() });
        pass_time(&mut play, 65);
        let runs = play.state.turns.values().find(|turn| turn.state == TurnState::Running);
        let is_open = state == PullState::Open;
        assert_eq!(runs.is_some_and(|turn| matches!(turn.origin, Origin::Review { .. })), is_open);
        assert_eq!(play.thread(&review).goes_on(), None);
    }
}

#[test]
fn a_sign_in_starts_again_what_the_login_stopped() {
    let mut play = Play::new();
    for thread in ["old", "waits", "fails", "goes"] {
        play.open_thread(thread);
        play.say(thread, &format!("{thread}-1"), "Go", SendWhen::Now);
    }
    play.agent("old", signed_out());
    let since = play.now + Duration::from_millis(1);
    play.say("waits", "waits-2", "Then this", SendWhen::AfterTurn);
    play.agent("waits", signed_out());
    let error = Some("API Error: 529".to_owned());
    let failed = AgentFact::TurnEnd { usage: Usage::default(), stopped: false, error, alone: false, reply: None };
    play.agent("fails", failed);
    play.see_pull(pull("p"));
    let review = play.launch();
    play.agent(&review, signed_out());
    assert_eq!(stage(&play), ReviewStage::New);

    play.effects.clear();
    play.fact(Fact::SignedIn { since });
    let status = |play: &Play, thread: &str| play.thread(thread).status.clone();
    assert!(status(&play, "old").is_signed_out(), "it stopped before");
    assert!(matches!(status(&play, "fails"), ThreadStatus::Failed { .. }));
    assert_eq!((status(&play, "waits"), status(&play, "goes")), (ThreadStatus::Working, ThreadStatus::Working));
    let running = |play: &Play, thread: &str| {
        let is_it = |turn: &&Turn| turn.thread.as_str() == thread && turn.state == TurnState::Running;
        play.state.turns.values().find(is_it).cloned().expect("a turn runs")
    };
    assert_eq!(running(&play, "waits").text, "Continue.");
    assert_eq!(play.turn("waits-2").state, TurnState::Queued, "it waits for the end of the work");
    assert!(matches!(running(&play, &review).origin, Origin::Review { .. }), "Claude reads the pull request again");
    assert_eq!(stage(&play), ReviewStage::Running);

    play.command(Command::Resume { thread: "old".into() });
    assert_eq!(running(&play, "old").text, "Continue.");
}

#[test]
fn a_message_that_claude_never_read_leaves_before_the_ones_that_wait() {
    let crash = AgentFact::Exited { code: Some(1), detail: "No memory".into(), memory: None, stopped: false };
    let quiet = AgentFact::Exited { code: Some(0), detail: String::new(), memory: None, stopped: false };
    let stops = [
        Fact::EngineStarted,
        Fact::Agent { thread: "a".into(), fact: crash },
        Fact::Agent { thread: "a".into(), fact: quiet },
    ];
    for stop in stops {
        for resumes in [true, false] {
            let mut play = Play::new();
            play.open_thread("a");
            play.say("a", "t1", "One", SendWhen::Now);
            play.say("a", "t2", "Two", SendWhen::AfterTurn);
            play.fact(stop.clone());
            assert_eq!((&play.turn("t1").state, &play.turn("t2").state), (&TurnState::Queued, &TurnState::Queued));
            play.effects.clear();
            if resumes {
                play.command(Command::Resume { thread: "a".into() });
            } else {
                play.say("a", "t3", "Three", SendWhen::Now);
            }
            for turn in ["t1", "t2"] {
                assert!(play.took(prompt_of(turn)), "{turn} leaves in its turn");
                assert_eq!((&play.turn(turn).state, &play.turn(turn).failure), (&TurnState::Running, &None));
                play.effects.clear();
                play.end("a");
            }
            assert!(!play.state.turns.values().any(|turn| turn.text == "Continue."), "Claude has nothing to continue");
        }
    }
}

#[test]
fn a_message_that_the_process_did_not_read_before_its_end_leaves_again() {
    for (code, read, sent_again) in [(1, false, true), (0, false, true), (1, true, false), (0, true, false)] {
        let mut play = Play::new();
        play.open_thread("a");
        play.say("a", "t1", "One", SendWhen::Now);
        if read {
            play.agent("a", tool_start("read", None));
        }
        play.agent("a", AgentFact::Exited { code: Some(code), detail: "Gone".into(), memory: None, stopped: false });
        let reason = play.turn("t1").failure.as_ref().map(ToString::to_string).unwrap_or_default();
        assert_eq!(reason.contains("the code 1. Gone"), code == 1, "{reason}");
        play.effects.clear();
        play.command(Command::Resume { thread: "a".into() });
        assert_eq!(play.took(prompt_of("t1")), sent_again, "{code} {read}");
    }
}

#[test]
fn after_a_crash_a_new_message_leaves_behind_the_ones_that_wait() {
    let mut play = Play::new();
    play.open_thread("a");
    for (turn, text) in [("t1", "One"), ("t2", "Two"), ("t3", "Three")] {
        play.say("a", turn, text, SendWhen::Now);
    }
    play.agent("a", tool_start("read", None));
    play.agent("a", AgentFact::Exited { code: Some(1), detail: String::new(), memory: None, stopped: false });
    play.effects.clear();
    play.say("a", "t4", "Four", SendWhen::Now);
    assert!(!play.took(prompt_of("t4")), "it does not go in front of the third one");
    for turn in ["t2", "t3", "t4"] {
        assert!(play.took(prompt_of(turn)), "{turn} leaves in its turn");
        assert_eq!(play.turn(turn).state, TurnState::Running);
        play.effects.clear();
        play.end("a");
    }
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
    let named = |play: &Play| play.effects.iter().filter(|e| matches!(e, Effect::NameRemote { .. })).count();
    play.command(Command::Rename { thread: "a".into(), title: "Slow import".into() });
    assert_eq!(named(&play), 1, "the Claude app shows the new title");
    play.command(Command::Rename { thread: "a".into(), title: "Slow import".into() });
    assert_eq!(named(&play), 1);

    play.agent("a", AgentFact::Prompted { text: "From the phone".into() });
    let turn = play.state.turns.values().find(|t| t.origin == Origin::Remote).expect("a turn").clone();
    assert_eq!((turn.text.as_str(), turn.state.clone(), turn.sent), ("From the phone", TurnState::Queued, true));
    play.agent("a", AgentFact::Took { turn: turn.id.clone(), after: None });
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
    play.agent("a", AgentFact::Exited { code: Some(0), detail: String::new(), memory: None, stopped: false });
    assert!(matches!(play.thread("a").remote, Remote::Failed { .. }), "the link ends with Claude Code");
    play.command(Command::SetRemote { thread: "a".into(), on: true });
    play.fact(Fact::EngineStarted);
    assert_eq!(play.thread("a").remote, Remote::Off, "a new engine has no link");
}

#[test]
fn a_new_engine_stops_the_turn_and_the_background_of_a_thread_with_a_link() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    play.agent("a", tool_start("sleep", None));
    play.agent("a", AgentFact::Backgrounded { call: "sleep".into() });
    play.command(Command::SetRemote { thread: "a".into(), on: true });
    play.fact(Fact::EngineStarted);
    let thread = play.thread("a");
    assert!(matches!(thread.status, ThreadStatus::Interrupted { .. }), "{:?}", thread.status);
    assert_eq!((&thread.remote, thread.launched), (&Remote::Off, 0));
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
    play.agent("a", AgentFact::Exited { code: Some(0), detail: String::new(), memory: None, stopped: false });
    assert!(play.state.calls.is_empty());
    assert_eq!(play.thread("a").launched, 0);
}

#[test]
fn stop_all_marks_the_subagents_of_the_background_and_asks_claude_code_to_end_them() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    assert_eq!(play.refused(Command::StopAgents { thread: "a".into(), agent: None }), RefusalCode::WrongState);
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
    let other = Command::StopAgents { thread: "a".into(), agent: Some("other".into()) };
    assert_eq!(play.refused(other), RefusalCode::WrongState, "no agent has this call");
    play.command(Command::StopAgents { thread: "a".into(), agent: Some("bench".into()) });
    assert!(play.took(|effect| matches!(effect, Effect::StopAgents { thread, .. } if thread.as_str() == "a")));
    let stopped = play.state.calls.values().any(|step| matches!(&step.body, StepBody::Tool(tool) if tool.stopped));
    assert!(stopped, "the agent shows as stopped before Claude Code ends it");
    assert_eq!(
        play.refused(Command::StopAgents { thread: "a".into(), agent: None }),
        RefusalCode::WrongState,
        "it stops once"
    );
    let end = AgentFact::TaskEnd { call: "bench".into(), state: ToolState::Failed, summary: Blob::inline("Stopped") };
    play.agent("a", end);
    assert!(play.state.calls.is_empty());
    assert_eq!(play.turn("t1").state, TurnState::Running, "Claude goes on with its turn");
}

#[test]
fn a_command_of_the_background_stops_by_its_call_and_never_with_the_agents() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    play.agent("a", tool_start("watch", None));
    let stop = |call: Option<&str>| Command::StopAgents { thread: "a".into(), agent: call.map(String::from) };
    assert_eq!(play.refused(stop(Some("watch"))), RefusalCode::WrongState, "the turn has this one");
    play.agent("a", AgentFact::Backgrounded { call: "watch".into() });
    assert_eq!(play.refused(stop(None)), RefusalCode::WrongState, "no agent works");
    play.command(stop(Some("watch")));
    assert!(play.took(|effect| matches!(effect, Effect::StopAgents { agent: Some(call), .. } if call == "watch")));
    let end = AgentFact::TaskEnd { call: "watch".into(), state: ToolState::Failed, summary: Blob::inline("Stopped") };
    play.agent("a", end);
    assert_eq!(play.thread("a").launched, 0);
}

#[test]
fn a_running_command_shows_from_what_it_does() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    let folder = "/home/you/".to_string() + &"long/".repeat(30);
    let start = AgentFact::ToolStart {
        call: "test".into(),
        name: "Bash".into(),
        verb: ToolVerb::Run,
        target: format!("cd {folder} && cargo test"),
        input: json!({}),
        parent: None,
    };
    play.agent("a", start);
    assert_eq!(play.thread("a").activity, Activity::Running { command: "cargo test".into() });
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
    play.agent(&thread, AgentFact::Took { turn: "mine".into(), after: None });
    assert_eq!(play.state.pulls[&"p".into()].review.stage, ReviewStage::Running);
    play.tool(&thread, "finish_review", finish("comment"));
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

/// The user stops Claude, which ends its turn.
fn pause(play: &mut Play) {
    play.command(Command::Stop { thread: "a".into() });
    play.agent(
        "a",
        AgentFact::TurnEnd { usage: Usage::default(), stopped: true, error: None, alone: false, reply: None },
    );
    play.effects.clear();
}

#[test]
fn a_thread_that_the_user_stopped_goes_on_where_it_was() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    pause(&mut play);
    play.command(Command::Resume { thread: "a".into() });
    assert_eq!(play.thread("a").status, ThreadStatus::Working);
    let last = play.state.turns.values().max_by_key(|turn| turn.index).cloned();
    assert_eq!(last.map(|turn| (turn.text, turn.state)), Some(("Continue.".into(), TurnState::Running)));
}

#[test]
fn a_thread_that_goes_on_sends_the_messages_that_the_stop_held() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    play.say("a", "t2", "Two", SendWhen::AfterTurn);
    play.say("a", "t3", "Three", SendWhen::AfterTurn);
    pause(&mut play);
    play.command(Command::Resume { thread: "a".into() });
    let texts: Vec<_> = play.state.turns.values().map(|turn| turn.text.as_str()).collect();
    assert_eq!(texts, ["Two", "Three"], "no message comes from the app");
    assert_eq!((play.turn("t2").state.clone(), play.turn("t3").state.clone()), (TurnState::Running, TurnState::Queued));
    play.end("a");
    assert_eq!(play.turn("t3").state, TurnState::Running);
}

#[test]
fn the_end_of_a_limit_starts_nothing_that_the_user_paused() {
    let mut play = Play::new();
    for thread in ["a", "waits"] {
        play.open_thread(thread);
        play.say(thread, &format!("{thread}-1"), "Go", SendWhen::Now);
    }
    limited(&mut play, "waits");
    pause(&mut play);
    play.agent("a", AgentFact::Limited { until: play.now + Duration::from_secs(60) });
    assert_eq!(play.thread("a").goes_on(), None);
    pass_time(&mut play, 65);
    assert_eq!(play.thread("a").status, ThreadStatus::Idle);
    assert_eq!(play.thread("waits").status, ThreadStatus::Working);
}

#[test]
fn a_paused_thread_goes_on_alone_and_waits_like_the_others_when_it_hits_the_limit() {
    let mut play = Play::new();
    for thread in ["a", "waits"] {
        play.open_thread(thread);
        play.say(thread, &format!("{thread}-1"), "Go", SendWhen::Now);
    }
    limited(&mut play, "waits");
    pause(&mut play);
    let at = play.thread("waits").goes_on();
    play.command(Command::Resume { thread: "a".into() });
    assert_eq!(play.thread("a").status, ThreadStatus::Working);
    assert!(play.thread("waits").status.is_limited());
    assert_eq!(play.thread("waits").goes_on(), at);
    limited(&mut play, "a");
    assert!(play.thread("a").goes_on().is_some());
    pass_time(&mut play, 65);
    assert_eq!(play.thread("a").status, ThreadStatus::Working);
}

#[test]
fn a_limit_that_ends_the_turn_before_the_stop_arrives_leaves_the_thread_paused() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    play.command(Command::Stop { thread: "a".into() });
    let error = Some(LIMIT_REACHED.to_owned());
    play.agent("a", AgentFact::TurnEnd { usage: Usage::default(), stopped: true, error, alone: false, reply: None });
    play.agent("a", AgentFact::Limited { until: play.now + Duration::from_secs(60) });
    assert_eq!((play.thread("a").goes_on(), play.turn("t1").state.clone()), (None, TurnState::Stopped));
    pass_time(&mut play, 65);
    assert_eq!(play.thread("a").status, ThreadStatus::Idle);
    play.command(Command::Resume { thread: "a".into() });
    assert_eq!(play.thread("a").status, ThreadStatus::Working);
}

fn runs(play: &Play) -> Option<&str> {
    let turn = play.state.turns.values().find(|turn| turn.state == TurnState::Running)?;
    Some(turn.text.as_str())
}

#[test]
fn a_summary_that_a_limit_stopped_starts_again_from_its_command() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "/compact keep the plan", SendWhen::Now);
    limited(&mut play, "a");
    assert!(!play.turn("t1").summarized);
    pass_time(&mut play, 65);
    assert_eq!(runs(&play), Some("/compact keep the plan"));
    play.agent("a", AgentFact::Compacted);
    limited(&mut play, "a");
    pass_time(&mut play, 65);
    assert_eq!(runs(&play), Some("Continue."), "the summary came before the limit");
}

#[test]
fn a_summary_that_the_user_stopped_leaves_nothing_to_go_on_with() {
    let mut play = Play::new();
    play.open_thread("a");
    let resume = || Command::Resume { thread: "a".into() };
    play.say("a", "t1", "/compact", SendWhen::Now);
    pause(&mut play);
    assert_eq!(play.refused(resume()), RefusalCode::WrongState);
    play.say("a", "t2", "/compact", SendWhen::Now);
    play.say("a", "t3", "Then write the note", SendWhen::AfterTurn);
    pause(&mut play);
    play.command(resume());
    assert_eq!(runs(&play), Some("Then write the note"), "the message that waited leaves");
}

#[test]
fn a_turn_that_summarizes_the_context_says_it() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    play.end("a");
    assert!(!play.turn("t1").summarized);
    play.say("a", "t2", "/compact", SendWhen::Now);
    play.agent("a", AgentFact::Compacted);
    play.end("a");
    assert!(play.turn("t2").summarized);
}

#[test]
fn a_thread_at_rest_or_at_work_has_nothing_to_resume() {
    let mut play = Play::new();
    play.open_thread("a");
    let resume = || Command::Resume { thread: "a".into() };
    assert_eq!(play.refused(resume()), RefusalCode::WrongState, "no message yet");
    play.say("a", "t1", "One", SendWhen::Now);
    assert_eq!(play.refused(resume()), RefusalCode::WrongState, "Claude works");
    play.end("a");
    assert_eq!(play.refused(resume()), RefusalCode::WrongState, "the turn is done");
}

#[test]
fn a_question_answered_after_the_end_of_the_turn_starts_a_new_one() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "Choose", SendWhen::Now);
    let question = json!({ "question": "Which cache?", "choices": [{ "label": "Redis", "detail": "Shared" }] });
    assert_eq!(play.tool("a", "ask_decision", question), None, "Claude waits");
    assert_eq!(play.thread("a").status, ThreadStatus::Waiting);
    play.agent("a", AgentFact::Exited { code: None, detail: String::new(), memory: None, stopped: false });
    assert!(play.state.decisions.contains_key(&"call".into()), "the question survives its turn");
    play.effects.clear();
    play.command(Command::Decide { decision: "call".into(), answer: Answer::Choose { picked: vec![0], text: None } });
    assert!(play.took(|e| matches!(e, Effect::Prompt { .. })));
    let last = play.state.turns.values().max_by_key(|t| t.index).expect("a turn exists");
    assert_eq!(last.text, "Which cache?\n\nRedis");
}

#[test]
fn an_archived_thread_comes_back_by_hand_or_with_a_message() {
    let mut play = Play::new();
    play.open_thread("a");
    play.command(Command::Archive { thread: "a".into() });
    play.command(Command::Unarchive { thread: "a".into() });
    assert!(!play.thread("a").archived);
    play.command(Command::Archive { thread: "a".into() });
    play.say("a", "t1", "One more thing", SendWhen::Now);
    assert!(!play.thread("a").archived);
}

#[test]
fn a_thread_that_comes_back_takes_its_review_if_no_other_thread_has_it() {
    let mut play = Play::new();
    for thread in ["a", "b"] {
        play.open_thread(thread);
    }
    play.see_pull(pull("p"));
    let joined = |play: &Play| play.state.pulls[&"p".into()].review.joined.clone();
    play.command(Command::JoinReview { pull: "p".into(), thread: "a".into() });
    play.command(Command::Archive { thread: "a".into() });
    assert_eq!(joined(&play), None);
    play.command(Command::Unarchive { thread: "a".into() });
    assert_eq!(joined(&play), Some("a".into()));
    play.command(Command::Archive { thread: "a".into() });
    play.command(Command::JoinReview { pull: "p".into(), thread: "b".into() });
    play.say("a", "t1", "One more thing", SendWhen::Now);
    assert_eq!(joined(&play), Some("b".into()));
}

#[test]
fn a_question_that_nobody_waits_for_closes_without_a_new_message() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "Choose", SendWhen::Now);
    let question = json!({ "question": "Which cache?", "choices": [{ "label": "Redis", "detail": "Shared" }] });
    play.tool("a", "ask_decision", question);
    play.agent("a", AgentFact::Exited { code: None, detail: String::new(), memory: None, stopped: false });
    play.effects.clear();
    play.command(Command::Decide { decision: "call".into(), answer: Answer::Dismiss });
    assert!(!play.took(|e| matches!(e, Effect::Prompt { .. } | Effect::AnswerTool { .. })));
    assert_eq!((play.state.decisions.len(), play.state.turns.values().filter(|t| t.state.is_open()).count()), (0, 0));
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
    play.fact(Fact::Measured { turn: "t3".into(), changed: Vec::new(), left: 0 });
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
    let stat = |path: &str| FileStat { repo: "repo".into(), path: path.into(), old_path: None, added: 1, removed: 0 };
    play.fact(Fact::Measured { turn: "t1".into(), changed: vec![stat("src/db.ts"), stat("src/other.ts")], left: 0 });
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
fn a_plan_beside_a_writer_gets_a_worktree() {
    let mut play = Play::new();
    play.open_thread("a");
    play.open_thread("b");
    play.command(Command::SetMode { thread: "b".into(), mode: Mode::Plan });
    play.say("a", "t1", "Write", SendWhen::Now);
    play.say("b", "t2", "Plan", SendWhen::Now);
    assert_eq!(play.thread("b").cwd, None, "the accepted plan writes where it started");
    assert!(play.took(|e| matches!(e, Effect::Worktree { thread, .. } if thread.as_str() == "b")));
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
    play.agent("a", tool_start("call-1", None));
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
    assert_eq!(last.map(|t| &t.origin), Some(&Origin::Fix { message: message.clone() }));

    let again = FixTarget::New { workspace: "ws".into(), thread: "other".into() };
    assert_eq!(play.refused(Command::Fix { message, thread: again }), RefusalCode::WrongState, "a double click");
    assert_eq!(play.state.pulls[&"p".into()].review.joined, Some("new".into()));
}

#[test]
fn the_messages_of_the_user_follow_their_lines_without_a_conversation() {
    let mut play = Play::new();
    let first = pull("p");
    let pushed = |sha: &str| Pull { head: PullRef { sha: sha.into(), ..first.head.clone() }, ..first.clone() };
    let fetches = |play: &mut Play| play.took(|e| matches!(e, Effect::FetchPull { .. }));
    play.see_pull(first.clone());
    play.see_pull(pushed("2"));
    assert!(!fetches(&mut play), "nothing waits on this pull request");
    play.command(Command::AddMessage {
        pull: "p".into(),
        anchor: Anchor { path: "a".into(), side: DiffSide::New, line: 1, text: "x".into() },
        kind: MessageKind::Question,
        text: "Why?".into(),
    });
    assert!(fetches(&mut play), "the window can show the lines from before the push");
    let message = play.state.messages.values().next().unwrap().clone();
    assert_eq!(message.on, Some((first.base.sha.clone(), "2".into())));
    play.see_pull(pushed("3"));
    assert!(fetches(&mut play));

    play.command(Command::Discard { message: message.id.clone() });
    play.see_pull(pushed("4"));
    assert!(!fetches(&mut play), "a message that is out of the review waits for nothing");
    play.command(Command::Recover { message: message.id.clone() });
    assert!(fetches(&mut play));
    play.command(Command::Discard { message: message.id.clone() });
    play.command(Command::KeepMessages { messages: vec![message.id.clone()] });
    assert!(fetches(&mut play));

    play.command(Command::SendReview { pull: "p".into() });
    play.see_pull(pushed("5"));
    assert!(fetches(&mut play), "a review that waits for its delay has not left");
    let on = (first.base.sha.clone(), "5".to_string());
    let anchor = Anchor { line: 7, ..message.anchor.clone() };
    play.fact(Fact::AnchorsMoved { moves: vec![(message.id.clone(), Some(anchor))], on: on.clone() });
    let held = play.state.messages[&message.id].clone();
    assert!(matches!(held.state, MessageState::Held { .. }), "{:?}", held.state);
    assert_eq!((held.anchor.line, held.on), (7, Some(on.clone())));
    play.now = play.now + Duration::from_secs(6);
    play.fact(Fact::HoldElapsed { pull: "p".into() });
    play.fact(Fact::MessagesSent { pull: "p".into(), sent: vec![(message.id.clone(), 9)] });
    play.see_pull(pushed("6"));
    assert!(!fetches(&mut play), "the forge has the message");
    play.fact(Fact::TakenBack { pull: "p".into(), remotes: vec![9] });
    assert!(fetches(&mut play));
}

#[test]
fn a_review_whose_lines_all_leave_during_the_delay_stays() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    play.command(Command::AddMessage {
        pull: "p".into(),
        anchor: Anchor { path: "a".into(), side: DiffSide::New, line: 1, text: "x".into() },
        kind: MessageKind::Question,
        text: "Why?".into(),
    });
    play.command(Command::SendReview { pull: "p".into() });
    let message = play.state.messages.keys().next().unwrap().clone();
    play.fact(Fact::AnchorsMoved { moves: vec![(message.clone(), None)], on: ("0".into(), "2".into()) });
    play.now = play.now + Duration::from_secs(6);
    play.fact(Fact::HoldElapsed { pull: "p".into() });
    assert!(!play.took(|e| matches!(e, Effect::SendReview { .. })), "nothing is left to send");
    assert_eq!(play.state.messages[&message].state, MessageState::Lost);
    assert_eq!(play.state.pulls[&"p".into()].review.send, SendState::Idle);
}

#[test]
fn messages_leave_after_the_delay() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let thread = play.launch();
    let message = play.draft(&thread, 316);
    play.keep(&message);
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

    play.see_pull(Pull { requested: true, ..pull("p") });
    let stage = |play: &Play| play.state.pulls[&"p".into()].review.stage;
    assert_eq!(stage(&play), ReviewStage::Sent, "the forge says the same request again");
    play.see_pull(Pull { requested: false, ..pull("p") });
    assert_eq!(stage(&play), ReviewStage::Sent);
    play.see_pull(Pull { requested: true, ..pull("p") });
    assert_eq!(stage(&play), ReviewStage::New, "the author asks for another review");
}

#[test]
fn a_refused_send_gives_the_draft_back() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let thread = play.launch();
    let message = play.draft(&thread, 316);
    play.keep(&message);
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
    play.keep(&first);
    play.command(Command::Discard { message: second.clone() });
    play.command(Command::SendReview { pull: "p".into() });
    assert_eq!(play.refused(Command::SendReview { pull: "p".into() }), RefusalCode::WrongState, "one send at a time");
    play.now = play.now + Duration::from_secs(6);
    play.fact(Fact::HoldElapsed { pull: "p".into() });
    assert!(play.took(|e| matches!(e, Effect::SendReview { messages, .. } if *messages == [first.clone()])));
    assert_eq!(play.state.messages[&second].state, MessageState::Discarded);

    play.fact(Fact::MessagesSent { pull: "p".into(), sent: vec![(first, 1)] });
    assert_eq!(play.state.pulls[&"p".into()].review.stage, ReviewStage::Sent);
    play.keep(&second);
    assert_eq!(play.state.pulls[&"p".into()].review.stage, ReviewStage::Ready, "it leaves in a new round");
}

#[test]
fn a_message_that_the_user_did_not_read_does_not_leave() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let thread = play.launch();
    let (first, second) = (play.draft(&thread, 316), play.draft(&thread, 320));
    assert_eq!(play.refused(Command::SendReview { pull: "p".into() }), RefusalCode::Invalid, "nothing is kept");
    play.keep(&first);
    play.command(Command::SendReview { pull: "p".into() });
    play.now = play.now + Duration::from_secs(6);
    play.fact(Fact::HoldElapsed { pull: "p".into() });
    assert!(play.took(|e| matches!(e, Effect::SendReview { messages, .. } if *messages == [first.clone()])));
    assert_eq!(play.state.messages[&second].state, MessageState::Draft, "it still waits for the user");

    play.command(Command::Discard { message: second.clone() });
    play.keep(&second);
    assert_eq!(play.state.messages[&second].state, MessageState::Draft, "a kept message comes back");
    play.fact(Fact::MessagesSent { pull: "p".into(), sent: vec![(first.clone(), 1)] });
    let late = play.refused(Command::KeepMessages { messages: vec![first] });
    assert_eq!(late, RefusalCode::WrongState, "it is on the forge");
    assert_ne!(play.state.pulls[&"p".into()].review.stage, ReviewStage::Sent, "a kept message can leave after");
}

#[test]
fn a_question_about_a_pull_request_opens_its_conversation_without_a_pass() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let talk = || Command::TalkReview { pull: "p".into(), workspace: "ws".into() };
    play.command(talk());
    let review = &play.state.pulls[&"p".into()].review;
    let thread = review.thread.clone().expect("a conversation");
    assert_eq!(review.stage, ReviewStage::New, "no pass started");
    assert!(play.state.turns.is_empty());
    assert!(play.took(|e| matches!(e, Effect::FetchPull { .. })), "Claude reads the commits of the pull request");
    assert!(play.command(talk()).changes.is_empty(), "there is one conversation");
    assert_eq!(play.launch(), thread.as_str(), "the pass goes in the same conversation");
}

#[test]
fn a_merge_leaves_after_the_delay_and_the_user_can_undo_it() {
    let mut play = Play::new();
    play.see_pull(Pull { mine: true, ..pull("p") });
    play.command(Command::MergePull { pull: "p".into() });
    assert!(play.took(|e| matches!(e, Effect::HoldEnd { .. })));
    play.fact(Fact::EndElapsed { pull: "p".into() });
    assert!(!play.took(|e| matches!(e, Effect::EndPull { .. })), "five seconds did not pass");
    assert_eq!(play.refused(Command::ClosePull { pull: "p".into() }), RefusalCode::WrongState, "one end at a time");
    play.command(Command::CancelEnd { pull: "p".into() });
    assert_eq!(play.end_of_pull(), None);

    play.command(Command::MergePull { pull: "p".into() });
    play.now = play.now + Duration::from_secs(6);
    play.fact(Fact::EndElapsed { pull: "p".into() });
    assert!(play.took(|e| matches!(e, Effect::EndPull { how: EndHow::Merge, .. })));
    assert_eq!(play.refused(Command::CancelEnd { pull: "p".into() }), RefusalCode::Expired);
    play.fact(Fact::PullEnded { pull: "p".into(), how: EndHow::Merge });
    assert_eq!(play.state.pulls[&"p".into()].state, PullState::Merged);
    assert_eq!(play.end_of_pull(), None);
    assert_eq!(play.refused(Command::MergePull { pull: "p".into() }), RefusalCode::WrongState);
}

#[test]
fn not_yet_closes_the_question_of_the_merge_and_leaves_the_merge_possible() {
    let mut play = Play::new();
    let waits = |play: &Play| play.state.pulls[&"p".into()].waits_merge();
    let put_off = || Command::PutOffMerge { pull: "p".into() };
    play.see_pull(Pull { mine: true, ..pull("p") });
    assert_eq!(play.refused(put_off()), RefusalCode::WrongState, "nobody approved it");
    let approved = Reviewer { login: "wren".into(), state: ReviewerState::Approved, at: None, old: false };
    let ready = Pull { mine: true, checks: None, reviewers: vec![approved], ..pull("p") };
    play.see_pull(ready.clone());
    assert!(waits(&play));
    play.command(put_off());
    assert!(!waits(&play));
    play.see_pull(ready.clone());
    assert!(!waits(&play), "a read of the forge does not ask again");

    play.command(Command::MergePull { pull: "p".into() });
    assert!(matches!(play.end_of_pull(), Some(SendState::Held { .. })));
    assert_eq!(play.refused(put_off()), RefusalCode::WrongState, "the merge leaves: the user can undo it");
    play.command(Command::CancelEnd { pull: "p".into() });
    play.command(put_off());
    let head = PullRef { sha: "next".into(), ..ready.head.clone() };
    play.see_pull(Pull { head, ..ready });
    assert!(waits(&play), "another commit is another question");
}

#[test]
fn a_sent_review_gives_its_answer_to_the_place_of_the_user() {
    let mut play = Play::new();
    let asked = |login: &str| Reviewer { login: login.into(), state: ReviewerState::Asked, at: None, old: false };
    let said = |play: &Play| -> Vec<_> {
        let pull = &play.state.pulls[&"p".into()];
        pull.reviewers.iter().map(|one| (one.login.clone(), one.state, one.at.is_some())).collect()
    };
    play.see_pull(Pull { mine: true, author: "me".into(), ..pull("own") });
    play.see_pull(Pull { reviewers: vec![asked("wren"), asked("me")], ..pull("p") });
    let thread = play.launch();
    let message = play.draft(&thread, 316);
    play.keep(&message);
    play.command(Command::EditReview { pull: "p".into(), general: None, verdict: Some(Verdict::RequestChanges) });
    play.fact(Fact::MessagesSent { pull: "p".into(), sent: vec![(message, 7)] });
    let wren = ("wren".to_string(), ReviewerState::Asked, false);
    assert_eq!(said(&play), [wren.clone(), ("me".into(), ReviewerState::ChangesRequested, true)]);
    play.fact(Fact::TakenBack { pull: "p".into(), remotes: vec![7] });
    assert_eq!(said(&play), [wren, ("me".into(), ReviewerState::Asked, false)]);
}

#[test]
fn a_draft_or_a_conflict_does_not_merge_and_can_be_closed() {
    let mut play = Play::new();
    play.see_pull(Pull { conflict: true, ..pull("p") });
    assert_eq!(play.refused(Command::MergePull { pull: "p".into() }), RefusalCode::WrongState);
    play.see_pull(Pull { draft: true, ..pull("p") });
    assert_eq!(play.refused(Command::MergePull { pull: "p".into() }), RefusalCode::WrongState);
    play.command(Command::ClosePull { pull: "p".into() });
    play.now = play.now + Duration::from_secs(6);
    play.fact(Fact::EndElapsed { pull: "p".into() });
    play.fact(Fact::PullEnded { pull: "p".into(), how: EndHow::Close });
    assert_eq!(play.state.pulls[&"p".into()].state, PullState::Closed);
}

#[test]
fn a_refused_merge_keeps_its_reason_until_the_user_acts() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    play.command(Command::MergePull { pull: "p".into() });
    play.now = play.now + Duration::from_secs(6);
    play.fact(Fact::EndElapsed { pull: "p".into() });
    play.fact(Fact::EndFailed { pull: "p".into(), reason: "A check fails".into() });
    assert_eq!(play.end_of_pull(), Some(SendState::Failed { reason: "A check fails".into() }));
    play.see_pull(pull("p"));
    assert!(play.end_of_pull().is_some(), "a read of the forge does not remove it");
    play.command(Command::MergePull { pull: "p".into() });
    assert!(matches!(play.end_of_pull(), Some(SendState::Held { .. })), "the user can try again");
    play.command(Command::CancelEnd { pull: "p".into() });
    assert_eq!(play.end_of_pull(), None);
}

#[test]
fn a_restart_gives_back_a_merge_that_waited() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    play.command(Command::MergePull { pull: "p".into() });
    play.fact(Fact::EngineStarted);
    assert_eq!(play.end_of_pull(), None, "nobody was there to undo it");
}

#[test]
fn a_reviewer_is_another_person() {
    let mut play = Play::new();
    let author = pull("p").author;
    play.see_pull(pull("p"));
    let ask = |login: &str| Command::AskReviewer { pull: "p".into(), login: login.into() };
    assert_eq!(play.refused(ask(" ")), RefusalCode::Invalid);
    assert_eq!(play.refused(ask(&author)), RefusalCode::Invalid);
    play.command(ask(" wren "));
    assert!(play.took(|e| matches!(e, Effect::AskReviewer { login, .. } if login == "wren")));
}

#[test]
fn only_a_followed_pull_request_leaves_the_list() {
    let mut play = Play::new();
    play.see_pull(Pull { requested: true, ..pull("p") });
    assert_eq!(play.refused(Command::UnwatchPull { pull: "p".into() }), RefusalCode::WrongState);
    play.see_pull(Pull { requested: false, ..pull("p") });
    play.command(Command::UnwatchPull { pull: "p".into() });
    assert!(play.state.pulls.is_empty());
}

#[test]
fn a_message_taken_back_is_a_draft_with_the_others_of_its_review() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let thread = play.launch();
    let (first, second) = (play.draft(&thread, 316), play.draft(&thread, 320));
    play.fact(Fact::MessagesSent { pull: "p".into(), sent: vec![(first.clone(), 7), (second.clone(), 8)] });
    play.command(Command::TakeBack { message: first });
    assert!(play.took(|e| matches!(e, Effect::TakeBack { remote: 7, .. })));
    play.fact(Fact::TakenBack { pull: "p".into(), remotes: vec![7, 8] });
    assert_eq!(play.state.messages[&second].state, MessageState::Draft);
    play.command(Command::TakeBack { message: second });
    assert!(!play.took(|e| matches!(e, Effect::TakeBack { .. })), "the message is back already");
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
fn a_comment_that_the_user_deletes_leaves_nothing_behind() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    play.command(Command::AddMessage {
        pull: "p".into(),
        anchor: Anchor { path: "a".into(), side: DiffSide::New, line: 1, text: String::new() },
        kind: MessageKind::Question,
        text: "Why?".into(),
    });
    assert_eq!(play.state.pulls[&"p".into()].review.stage, ReviewStage::Ready);
    let mine = play.state.messages.keys().next().cloned().expect("the comment of the user");
    play.command(Command::DeleteMessage { message: mine });
    assert!(play.state.messages.is_empty());
    assert_eq!(play.state.pulls[&"p".into()].review.stage, ReviewStage::New, "the review did not start");
    let thread = play.launch();
    let point = play.draft(&thread, 316);
    assert_eq!(play.refused(Command::DeleteMessage { message: point }), RefusalCode::Invalid);
}

fn stage(play: &Play) -> ReviewStage {
    play.state.pulls[&"p".into()].review.stage
}

fn stop(play: &mut Play, thread: &str) {
    let end = AgentFact::TurnEnd { usage: Usage::default(), stopped: true, error: None, alone: false, reply: None };
    play.agent(thread, end);
}

fn told_ready(play: &Play) -> usize {
    play.state.decisions.values().filter(|d| matches!(d.kind, DecisionKind::MessagesReady { .. })).count()
}

#[test]
fn a_pass_that_stops_before_its_first_point_is_not_a_review_that_is_done() {
    let own = || Command::AddMessage {
        pull: "p".into(),
        anchor: Anchor { path: "a".into(), side: DiffSide::New, line: 1, text: String::new() },
        kind: MessageKind::Question,
        text: "Why?".into(),
    };
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let thread = play.launch();
    stop(&mut play, &thread);
    assert_eq!((stage(&play), told_ready(&play)), (ReviewStage::New, 0));
    play.launch();
    play.end(&thread);
    assert_eq!((stage(&play), told_ready(&play)), (ReviewStage::New, 0), "Claude gave no conclusion");

    play.command(own());
    play.launch();
    stop(&mut play, &thread);
    assert_eq!((stage(&play), told_ready(&play)), (ReviewStage::Ready, 0), "the comment of the user still waits");
    let mine = play.state.messages.keys().next().cloned().expect("the comment of the user");
    play.fact(Fact::MessagesSent { pull: "p".into(), sent: vec![(mine, 7)] });
    play.now = play.now + Duration::from_secs(60);
    play.launch();
    stop(&mut play, &thread);
    assert_eq!((stage(&play), told_ready(&play)), (ReviewStage::Sent, 0), "the review that left is the last word");

    play.now = play.now + Duration::from_secs(60);
    play.launch();
    play.draft(&thread, 316);
    stop(&mut play, &thread);
    assert_eq!((stage(&play), told_ready(&play)), (ReviewStage::Ready, 1), "Claude wrote a point before the stop");
}

#[test]
fn a_review_ends_when_the_agents_that_read_for_it_end() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let thread = play.launch();
    let reader = AgentFact::ToolStart {
        call: "reader".into(),
        name: "Agent".into(),
        verb: ToolVerb::Agent,
        target: "Read the tests".into(),
        input: json!({}),
        parent: None,
    };
    play.agent(&thread, reader);
    play.agent(&thread, AgentFact::Backgrounded { call: "reader".into() });
    play.end(&thread);
    assert_eq!((stage(&play), told_ready(&play)), (ReviewStage::Running, 0), "an agent still reads");
    let summary = Blob::inline("One fault");
    play.agent(&thread, AgentFact::TaskEnd { call: "reader".into(), state: ToolState::Done, summary });
    play.agent(&thread, AgentFact::Woke);
    play.draft(&thread, 316);
    play.tool(&thread, "finish_review", finish("request_changes"));
    play.end(&thread);
    assert_eq!((stage(&play), told_ready(&play)), (ReviewStage::Ready, 1));
}

#[test]
fn a_stop_ends_a_review_that_has_no_turn_at_work() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let thread = play.launch();
    let reader = AgentFact::ToolStart {
        call: "reader".into(),
        name: "Agent".into(),
        verb: ToolVerb::Agent,
        target: "Read the tests".into(),
        input: json!({}),
        parent: None,
    };
    play.agent(&thread, reader);
    play.agent(&thread, AgentFact::Backgrounded { call: "reader".into() });
    play.end(&thread);
    play.command(Command::Stop { thread: thread.as_str().into() });
    assert!(play.took(|effect| matches!(effect, Effect::StopAgents { agent: None, .. })));
    assert_eq!(stage(&play), ReviewStage::New);

    play.now = play.now + Duration::from_secs(60);
    play.launch();
    let id: ThreadId = thread.as_str().into();
    let open = play.state.turns.values().find(|turn| turn.thread == id && turn.state.is_open()).cloned();
    let waits = Turn { state: TurnState::Queued, sent: false, ..open.expect("the pass has a turn") };
    play.state.apply(&Change::Turn(waits));
    play.command(Command::Stop { thread: id });
    assert_eq!(stage(&play), ReviewStage::New, "a pass that only waited has no end to wait for");
}

#[test]
fn a_second_pass_without_a_word_says_nothing_of_the_points_of_the_first_one() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let thread = play.launch();
    play.draft(&thread, 316);
    play.tool(&thread, "finish_review", finish("request_changes"));
    play.end(&thread);
    assert_eq!(told_ready(&play), 1);
    play.now = play.now + Duration::from_secs(60);
    play.launch();
    stop(&mut play, &thread);
    assert_eq!((stage(&play), told_ready(&play)), (ReviewStage::Ready, 0));
}

#[test]
fn a_comment_that_the_user_leaves_out_gives_the_pull_request_back() {
    let mut play = Play::new();
    play.see_pull(Pull { mine: true, remarks: 2, ..pull("p") });
    play.command(Command::AddMessage {
        pull: "p".into(),
        anchor: Anchor { path: "a".into(), side: DiffSide::New, line: 1, text: String::new() },
        kind: MessageKind::Question,
        text: "Why?".into(),
    });
    let mine = play.state.messages.keys().next().cloned().expect("the comment of the user");
    assert_eq!(stage(&play), ReviewStage::Ready);
    play.command(Command::Discard { message: mine.clone() });
    assert_eq!(stage(&play), ReviewStage::New, "the comments of the other people wait for an answer");
    play.command(Command::Recover { message: mine.clone() });
    assert_eq!(stage(&play), ReviewStage::Ready);
    play.command(Command::Discard { message: mine.clone() });
    play.keep(&mine);
    assert_eq!(stage(&play), ReviewStage::Ready);

    let thread = play.launch();
    play.tool(&thread, "finish_review", finish("comment"));
    play.end(&thread);
    play.command(Command::EditReview { pull: "p".into(), general: Some(String::new()), verdict: None });
    play.command(Command::Discard { message: mine });
    assert_eq!(stage(&play), ReviewStage::Ready, "Claude read it, and its verdict waits");
}

#[test]
fn a_draft_follows_its_line_or_is_lost() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let thread = play.launch();
    let message = play.draft(&thread, 316);
    let on = || ("base".to_string(), "2".to_string());
    play.fact(Fact::AnchorsMoved { moves: vec![(message.clone(), None)], on: on() });
    assert_eq!(play.state.messages[&message].state, MessageState::Lost);
    let anchor = Anchor { path: "src/store.py".into(), side: DiffSide::Old, line: 320, text: "x".into() };
    play.fact(Fact::AnchorsMoved { moves: vec![(message.clone(), Some(anchor))], on: on() });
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
    let stat = FileStat { repo: "repo".into(), path: "a.ts".into(), old_path: None, added: 1, removed: 0 };
    play.fact(Fact::Measured { turn: "t1".into(), changed: vec![stat], left: 0 });
    let plan = DeliveryPlan {
        thread: "a".into(),
        follow: false,
        risks: Vec::new(),
        tested: None,
        repos: vec![RepoDelivery {
            repo: "repo".into(),
            branch: "fix".into(),
            base: "main".into(),
            files: vec!["a.ts".into()],
            moved: 0,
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
        moved: 0,
        commit: Some("fix: a".into()),
        pull: Some(PullDraft { title: "fix: a".into(), body: String::new() }),
        push: false,
        parent: None,
    };
    play.command(Command::Deliver(DeliveryPlan {
        thread: "a".into(),
        follow: false,
        risks: Vec::new(),
        tested: None,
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
    let repo = RepoDelivery {
        repo: "repo".into(),
        branch: "fix".into(),
        base: "main".into(),
        files: vec!["a.ts".into()],
        moved: 0,
        commit: Some("fix: a".into()),
        pull: None,
        push: true,
        parent: None,
    };
    let words = PullDraft { title: "fix: a and b".into(), body: String::new() };
    for (id, pull) in [("a", None), ("b", Some(words))] {
        play.open_thread(id);
        let repos = vec![RepoDelivery { pull, ..repo.clone() }];
        let plan = DeliveryPlan { thread: id.into(), follow: true, risks: Vec::new(), tested: None, repos };
        play.command(Command::Deliver(plan));
        let delivery =
            play.state.deliveries.values().find(|delivery| delivery.thread == id.into()).expect("a delivery");
        let kinds: Vec<DeliveryKind> = delivery.steps.iter().map(|step| step.kind).collect();
        assert_eq!(kinds, [DeliveryKind::Commit, DeliveryKind::Push, DeliveryKind::Follow], "{id}");
    }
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
    fn a_correction_that_the_user_refuses_leaves_its_cause() {
        let mut play = linked();
        play.command(Command::ReportFault(fault("a.b")));
        let watcher = watcher(&play);
        play.tool(&watcher, "propose_fix", fix());
        play.end(&watcher);
        play.command(Command::RefuseFix { fault: fault("a.b").id() });
        let refused = &play.state.faults[&fault("a.b").id()];
        assert_eq!((refused.state, refused.cure.is_none()), (FaultState::Studied, true), "no new study starts");
        assert_eq!(refused.verdict.as_ref().map(|verdict| verdict.cause.as_str()), Some("A lock stays."));
        assert!(play.state.decisions.is_empty(), "the notice closes");
    }

    #[test]
    fn an_ignored_error_comes_back_with_its_correction() {
        let mut play = linked();
        play.command(Command::ReportFault(fault("a.b")));
        let watcher = watcher(&play);
        play.tool(&watcher, "propose_fix", fix());
        play.end(&watcher);
        play.command(Command::IgnoreFault { fault: fault("a.b").id(), ignored: true });
        assert_eq!(state_of(&play, "a.b"), FaultState::Ignored);
        play.command(Command::IgnoreFault { fault: fault("a.b").id(), ignored: false });
        assert_eq!(state_of(&play, "a.b"), FaultState::Studied);
        assert!(play.state.faults[&fault("a.b").id()].cure.is_some());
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
        play.agent(&watcher, AgentFact::Exited { code: Some(0), detail: String::new(), memory: None, stopped: false });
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
    assert!(
        play.took(
            |e| matches!(e, Effect::Rewind { turn, end: 1, files: false, text: None, .. } if turn.as_str() == "t1")
        )
    );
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
    play.fact(Fact::Rewound {
        thread: "a".into(),
        at: Some("m1".into()),
        dropped: vec!["t2".into()],
        next: None,
        stay: Vec::new(),
    });
    assert!(!play.state.turns.contains_key(&"t2".into()));
    assert_eq!(play.thread("a").resume_at, Some(ResumeAt { message: "m1".into(), fork: false }));
    assert_eq!(play.thread("a").session.as_deref(), Some("s1"));
    play.agent("a", AgentFact::Ready(SessionFacts { session: "s1".into(), model: None }));
    assert_eq!(play.thread("a").resume_at, None, "a start uses the point once");
}

#[test]
fn the_files_that_stay_changed_wait_for_a_message_that_claude_reads() {
    let mut play = Play::new();
    play.open_thread("a");
    let left = |turn, path: &str| LeftFile { turn, repo: "repo".into(), path: path.into() };
    let gone = |stay| Fact::Rewound { thread: "a".into(), at: None, dropped: Vec::new(), next: None, stay };
    play.fact(gone(vec![left(4, "a.rs")]));
    play.fact(gone(vec![left(2, "a.rs"), left(2, "b.rs")]));
    assert_eq!(play.thread("a").unseen, ["a.rs", "b.rs"]);
    play.say("a", "t1", "/compact", SendWhen::Now);
    play.end("a");
    assert_eq!(play.thread("a").unseen.len(), 2, "Claude does not read a command of Claude Code");
    play.say("a", "t2", "Go on", SendWhen::Now);
    assert_eq!(play.thread("a").unseen.len(), 2, "the message still leaves with them");
    play.end("a");
    assert!(play.thread("a").unseen.is_empty());
    assert_eq!(play.thread("a").left, [left(2, "a.rs"), left(2, "b.rs")], "they stay the work of Claude");
}

#[test]
fn a_changed_message_replaces_its_turn_and_leaves_at_once() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "One", SendWhen::Now);
    play.end("a");
    play.effects.clear();
    let attachments = vec![Attachment::Skill { name: "review".into() }];
    let next =
        Some(core_logic::Again { text: "One, but shorter".into(), attachments: attachments.clone(), step: None });
    play.fact(Fact::Rewound { thread: "a".into(), at: None, dropped: vec!["t1".into()], next, stay: Vec::new() });
    assert_eq!(play.thread("a").session, None, "without an answer to keep, a new conversation starts");
    let turn = play.state.turns.values().find(|turn| turn.text == "One, but shorter").unwrap();
    assert_eq!((&turn.state, &turn.attachments), (&TurnState::Running, &attachments));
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
    play.fact(Fact::Branched { id: "b".into(), thread: "a".into(), turn: 0, answered: 0, at: "m1".into() });
    let (old, new) = (play.thread("a").clone(), play.thread("b").clone());
    assert_eq!((new.title, new.session, new.cwd), (old.title, old.session, old.cwd));
    assert_eq!(new.resume_at, Some(ResumeAt { message: "m1".into(), fork: true }));
    let from = Branched { thread: "a".into(), turn: 0, answered: Some(0), pull: None, work: None };
    assert_eq!(new.branched_from, Some(from));
    play.command(branch());
    assert!(!play.took(|e| matches!(e, Effect::Branch { .. })), "the same branch opens once");
}

fn names(thread: &Thread) -> Vec<String> {
    core_logic::tools::list(thread).iter().filter_map(|tool| Some(tool["name"].as_str()?.to_string())).collect()
}

#[test]
fn a_copy_of_a_review_only_reads_the_pull_request() {
    let mut play = Play::new();
    play.see_pull(pull("p"));
    let review = play.launch();
    play.end(&review);
    let from = |id: &str, thread: &str| Fact::Branched {
        id: id.into(),
        thread: thread.into(),
        turn: 0,
        answered: 0,
        at: "m1".into(),
    };
    play.fact(from("copy", &review));
    play.fact(from("second", "copy"));
    for id in ["copy", "second"] {
        let copy = play.thread(id).clone();
        assert!(!copy.is_review() && copy.reviewed() == Some(&"p".into()), "{copy:?}");
        let tools = names(&copy);
        assert!(tools.contains(&"read_review".into()) && !tools.contains(&"add_point".into()), "{tools:?}");
        let refused = play.tool(id, "finish_review", finish("approve"));
        assert!(matches!(refused, Some(ToolReply::Error(_))), "{refused:?}");
        assert!(matches!(play.tool(id, "read_review", json!({})), Some(ToolReply::Review { .. })));
    }
    assert_eq!(play.state.pulls[&"p".into()].review.thread, Some(review.as_str().into()));
}

#[test]
fn a_pin_goes_on_each_kind_of_work_and_comes_off() {
    let mut play = Play::new();
    play.open_thread("a");
    play.state.apply(&Change::Ticket(Box::new(ticket("t"))));
    play.state.apply(&Change::Pull(Box::new(pull("p"))));
    let pins = |play: &Play| {
        let state = &play.state;
        [state.threads[&"a".into()].pinned, state.tickets[&"t".into()].pinned, state.pulls[&"p".into()].pinned]
    };
    for on in [true, false] {
        for what in [RowOf::Thread("a".into()), RowOf::Ticket("t".into()), RowOf::Review("p".into())] {
            play.command(Command::Pin { what, on });
        }
        assert_eq!(pins(&play), [on; 3]);
    }
}

#[test]
fn a_workspace_takes_its_threads_and_its_works_with_it() {
    let mut play = Play::new();
    play.open_thread("a");
    let ticket = ticket("t");
    play.state.apply(&Change::Ticket(Box::new(ticket.clone())));
    play.state.apply(&Change::Work(Box::new(Work {
        workspace: "ws".into(),
        ..work("w", &play.state.threads[&"a".into()].clone(), &ticket)
    })));
    play.command(Command::RemoveWorkspace { workspace: "ws".into() });
    assert!(play.state.threads.is_empty() && play.state.works.is_empty());
    assert_eq!(play.state.tickets.len(), 1, "a ticket belongs to the tracker");
}

#[test]
fn a_repo_that_comes_back_takes_its_place() {
    let mut play = Play::new();
    for id in ["b", "c"] {
        play.state.apply(&Change::Repo(repo(id, format!("/code/{id}"))));
        play.state.workspaces.get_mut(&"ws".into()).unwrap().repos.push(id.into());
    }
    let repos = |play: &Play| play.state.workspaces[&"ws".into()].repos.clone();
    let before = repos(&play);
    let back = |at| Command::PutRepoBack { workspace: "ws".into(), repo: "b".into(), at };
    play.command(Command::RemoveRepo { workspace: "ws".into(), repo: "b".into() });
    play.command(back(1));
    play.command(back(0));
    assert_eq!(repos(&play), before, "a second time changes nothing");
    play.command(Command::RemoveRepo { workspace: "ws".into(), repo: "b".into() });
    play.command(back(9));
    assert_eq!(repos(&play), ["repo", "c", "b"].map(RepoId::from), "the list is shorter now");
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
fn a_scene_keeps_the_image_of_the_user_until_another_image_or_a_removal() {
    let mut play = Play::new();
    let kept = |play: &mut Play, file: &str| {
        play.fact(Fact::ImageKept { workspace: "ws".into(), slot: ImageSlot::Band, file: file.into() });
        play.state.workspaces[&"ws".into()].look.clone()
    };
    let show = |play: &mut Play, look: &WorkspaceLook| {
        play.command(Command::SetWorkspaceLook { workspace: "ws".into(), look: look.clone() });
        play.took(|e| matches!(e, Effect::SweepImages))
    };
    let own = kept(&mut play, "/state/images/a.png");
    let scene = WorkspaceLook { scene: Some("koi".into()), band_image: None, kept_image: own.band_image, ..own };
    assert!(!show(&mut play, &scene), "the copy stays behind the scene");
    assert_eq!(scene.own(), Some(&Picture::new("/state/images/a.png".into())));

    let other = kept(&mut play, "/state/images/b.png");
    assert_eq!(other.kept_image, None, "the new image takes the place of the one behind");
    assert!(play.took(|e| matches!(e, Effect::SweepImages)));
    assert!(show(&mut play, &WorkspaceLook { band_image: None, ..other }), "a removal drops the copy");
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
    let input = json!({ "text": "The limit is 40 MB.", "to": "you" });
    let refused = play.team("a", None, "share", input.clone());
    assert!(refused.contains("the user reads the conversation"), "Claude answers the user in its text: {refused}");
    assert!(play.team("a", Some("bench"), "share", input).starts_with("Posted."), "an agent has no other place");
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
    assert_eq!(play.thread("a").asks, std::slice::from_ref(&question), "the thread says that its agent waits");
    let main = play.team("a", None, "read_team", json!({}));
    assert!(main.contains("fact from Bench big files") && !main.contains("Stream or map"), "{main}");

    let answer = json!({ "question": question.id.as_str(), "text": "Stream it." });
    play.team("a", None, "answer", answer);
    let read = play.team("a", Some("fix"), "read_team", json!({}));
    assert!(read.contains("answer from claude to \"Stream or map the file?\": Stream it."), "{read}");
    let posts: Vec<&Post> = play.state.posts.values().collect();
    assert!(!question.asks_you(&posts), "the question has its answer");
    assert!(play.thread("a").asks.is_empty());

    play.team("a", Some("bench"), "ask", json!({ "text": "Which size?" }));
    assert_eq!(play.thread("a").asks.len(), 1);
    let end = AgentFact::ToolEnd { call: "bench".into(), output: Blob::inline("40 MB"), state: ToolState::Done };
    play.agent("a", end);
    assert!(play.thread("a").asks.is_empty(), "an agent that ended reads no answer");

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

/// A subagent of the turn `t1` works in the background, and the turn ended.
fn with_background_agent(play: &mut Play) {
    play.open_thread("a");
    play.say("a", "t1", "Measure", SendWhen::Now);
    let AgentFact::ToolStart { call, name, target, input, parent, .. } = tool_start("bench", None) else {
        unreachable!()
    };
    play.agent("a", AgentFact::ToolStart { call, name, verb: ToolVerb::Agent, target, input, parent });
    play.agent("a", AgentFact::Backgrounded { call: "bench".into() });
}

#[test]
fn a_post_that_an_agent_did_not_read_goes_to_claude_when_the_agent_ends() {
    let mut play = Play::new();
    with_background_agent(&mut play);
    let turns = |play: &Play| -> Vec<String> {
        let posts = play.state.turns.values().filter(|turn| matches!(turn.origin, Origin::Post { .. }));
        posts.map(|turn| turn.text.clone()).collect()
    };
    let post = |text: &str| Command::Post {
        thread: "a".into(),
        to: Some(Member::Agent("bench".into())),
        text: text.into(),
        answers: None,
    };
    play.command(post("Measure 100k lines too."));
    assert!(play.team("a", Some("bench"), "read_team", json!({})).contains("100k lines"));
    play.command(post("And the old reader."));
    assert!(turns(&play).is_empty(), "the agent can still read it");
    let summary = Blob::inline("1.9 s");
    play.agent("a", AgentFact::TaskEnd { call: "bench".into(), state: ToolState::Done, summary });
    assert_eq!(turns(&play), ["And the old reader."], "the agent read the other one");
    assert_eq!(play.team("a", None, "read_team", json!({})), "No new posts.", "Claude has it once");
}

#[test]
fn a_question_of_a_subagent_gets_its_answer_after_the_turn_that_started_it() {
    let mut play = Play::new();
    with_background_agent(&mut play);
    let question = json!({ "question": "Which size?", "choices": [{ "label": "Small", "detail": "" }] });
    let start = AgentFact::ToolStart {
        call: "ask".into(),
        name: "mcp__app__ask_decision".into(),
        verb: ToolVerb::Other,
        target: String::new(),
        input: question.clone(),
        parent: Some("bench".into()),
    };
    play.agent("a", start);
    play.end("a");
    assert_eq!(play.tool_from("a", Some("ask"), "ask_decision", question), None, "the subagent waits");
    play.effects.clear();
    play.command(Command::Decide { decision: "call".into(), answer: Answer::Choose { picked: vec![0], text: None } });
    let answer = ToolReply::Text("Small".into());
    assert!(play.effects.iter().any(|e| matches!(e, Effect::AnswerTool { reply, .. } if *reply == answer)));
    assert!(!play.took(|e| matches!(e, Effect::Prompt { .. })), "the main conversation gets no message");
}

#[test]
fn an_agent_answers_only_the_questions_of_its_thread() {
    let mut play = Play::new();
    for thread in ["a", "b"] {
        play.open_thread(thread);
        play.say(thread, &format!("t-{thread}"), "Work", SendWhen::Now);
    }
    play.team("a", None, "ask", json!({ "text": "Which size?" }));
    let question = play.state.posts.values().find(|post| post.kind == PostKind::Question).unwrap().id.clone();
    let answer = json!({ "question": question.as_str(), "text": "Small" });
    let before = play.state.posts.len();
    play.team("b", None, "answer", answer);
    assert_eq!(play.state.posts.len(), before, "the other thread cannot write here");
}

#[test]
fn a_message_that_did_not_leave_leaves_again_when_the_user_resumes() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "Look at this", SendWhen::Now);
    let refusal = Refusal::new(RefusalCode::Failed, "the image is gone");
    play.agent("a", AgentFact::NotSent { turn: "t1".into(), refusal });
    play.effects.clear();
    play.command(Command::Resume { thread: "a".into() });
    assert!(play.took(|e| matches!(e, Effect::Prompt { turn, .. } if turn.as_str() == "t1")));
    assert_eq!(play.state.turns.len(), 1, "Claude does not read `Continue.`");
}

#[test]
fn an_engine_that_stopped_before_claude_answered_keeps_the_message_to_send() {
    for (answered, sent_again) in [(false, true), (true, false)] {
        let mut play = Play::new();
        play.open_thread("a");
        play.say("a", "t1", "Look at this", SendWhen::Now);
        if answered {
            play.agent("a", tool_start("read", None));
        }
        let ended = play.fact(Fact::EngineStarted).changes.into_iter().find_map(|change| match change {
            Change::Turn(turn) => Some(turn),
            _ => None,
        });
        let ended = ended.expect("the turn ends");
        assert_eq!(matches!(ended.failure, Some(TurnFailure::NotSent(_))), sent_again, "{ended:?}");
        play.effects.clear();
        play.command(Command::Resume { thread: "a".into() });
        let is_first = |e: &Effect| matches!(e, Effect::Prompt { turn, .. } if turn.as_str() == "t1");
        assert_eq!(play.took(is_first), sent_again);
    }
}

#[test]
fn a_message_that_runs_an_agent_again_keeps_its_name_its_posts_and_its_stop() {
    let mut play = Play::new();
    play.open_thread("a");
    play.say("a", "t1", "Measure", SendWhen::Now);
    let start = |call: &str, name: &str, target: &str, input: Value| AgentFact::ToolStart {
        call: call.into(),
        name: name.into(),
        verb: ToolVerb::Agent,
        target: target.into(),
        input,
        parent: None,
    };
    play.agent("a", start("bench", "Agent", "Bench big files", json!({})));
    play.agent("a", AgentFact::Task { call: "bench".into(), task: "a1".into() });
    let done =
        |call: &str| AgentFact::ToolEnd { call: call.into(), output: Blob::inline("40 MB"), state: ToolState::Done };
    play.agent("a", done("bench"));

    play.agent("a", start("again", "SendMessage", "Go on", json!({ "to": "a1", "message": "Measure 1k too." })));
    assert_eq!(play.thread("a").launched, 0, "a message alone runs nothing");
    play.agent("a", AgentFact::Task { call: "again".into(), task: "a1".into() });
    play.agent("a", AgentFact::Backgrounded { call: "again".into() });
    assert_eq!(play.thread("a").agents, ["Bench big files"]);
    assert_eq!(play.thread("a").helpers.len(), 1, "it is the same agent");

    let bench = Member::Agent("bench".into());
    play.team("a", Some("bench"), "ask", json!({ "text": "Which size?" }));
    let asks = &play.thread("a").asks;
    assert_eq!(
        asks.iter().map(|post| (&post.from, post.author.as_str())).collect::<Vec<_>>(),
        [(&bench, "Bench big files")]
    );
    let post = Command::Post { thread: "a".into(), to: Some(bench.clone()), text: "1k.".into(), answers: None };
    play.command(post);
    assert!(play.team("a", Some("bench"), "read_team", json!({})).contains("fact from the user: 1k."));
    play.team("a", None, "share", json!({ "text": "Use the new disk.", "to": "Bench big files" }));
    assert!(play.team("a", Some("bench"), "read_team", json!({})).contains("Use the new disk."));

    // A message to an agent that works ends at once. The agent goes on.
    play.agent("a", start("note", "SendMessage", "Hurry", json!({ "to": "Bench big files", "message": "Hurry." })));
    play.agent("a", done("note"));
    assert_eq!((play.thread("a").asks.len(), play.thread("a").launched), (1, 1));

    play.command(Command::StopAgents { thread: "a".into(), agent: Some("bench".into()) });
    let is_the_run =
        |effect: &Effect| matches!(effect, Effect::StopAgents { agent: Some(call), .. } if call == "again");
    assert!(play.took(is_the_run), "Claude Code knows the call that runs now");
    assert!(play.thread("a").asks.is_empty());
}

#[test]
fn a_new_thread_starts_without_the_servers_that_the_user_turned_off() {
    let mut play = Play::new();
    let mut settings = play.state.settings.clone();
    settings.claude.muted = vec!["logs".into()];
    play.command(Command::UpdateSettings(settings.into()));
    play.open_thread("a");
    assert_eq!(play.thread("a").muted, ["logs"]);
    play.command(Command::MuteServer { thread: "a".into(), server: "logs".into(), muted: false });
    assert!(play.thread("a").muted.is_empty(), "the thread has its own choice");
}

#[test]
fn a_file_that_claude_writes_shows_before_its_call_is_whole() {
    let mut play = Play::new();
    play.open_thread("a");
    play.agent("a", AgentFact::Draft { tool: "Write".into() });
    assert_eq!(play.thread("a").activity, Activity::Quiet, "no turn runs");
    play.say("a", "t1", "Write the page", SendWhen::Now);
    play.agent("a", AgentFact::Draft { tool: "Bash".into() });
    assert_ne!(play.thread("a").activity, Activity::Editing { files: 0 });
    play.agent("a", AgentFact::Draft { tool: "Write".into() });
    assert_eq!(play.thread("a").activity, Activity::Editing { files: 0 });
}
