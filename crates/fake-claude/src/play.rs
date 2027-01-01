//! The turns. One thread plays them, and each background task has its own.

use crate::{
    control,
    mcp::Server,
    options::Options,
    scenario::{Action, Scenario},
    tools::{Call, Effect, Output},
    world::{Next, Stopped, World},
};
use rustix::process::getpid;
use serde_json::{Value, json};
use signal_hook::{
    consts::{SIGINT, SIGTERM},
    iterator::Signals,
};
use std::{
    sync::{Arc, PoisonError},
    thread,
    time::{Duration, Instant},
};

const NOT_RUN: &str = "The user doesn't want to proceed with this tool use. The tool use was rejected.";

/// Why a turn ends before its last action.
enum End {
    Stopped { on_tool: bool },
    Failed(String),
    SignedOut,
    Limited,
}

/// What Claude Code says when its login is too old.
const LOGIN_EXPIRED: &str = "Failed to authenticate: this login reached its time limit and cannot be renewed. Run `claude \
                             auth login` to sign in again";

/// What Claude Code says when the plan has nothing left.
const NO_ROOM: &str = "You've hit your session limit";

/// Who plays the actions: the main conversation, or a subagent.
struct Speaker<'a> {
    world: &'a Arc<World>,
    agent: Option<Agent>,
    /// The main conversation reads the messages that come between two tools.
    scenario: Option<&'a mut Scenario>,
    stops: u64,
    messages: Vec<String>,
    later: Vec<Action>,
    said: String,
    output: u64,
    calls: u64,
}

#[derive(Clone)]
struct Agent {
    task: String,
    call: String,
    label: String,
    /// `AGENT` or `COMMAND`.
    kind: &'static str,
}

/// The kinds of a background task, in the words of Claude Code.
const AGENT: &str = "local_agent";
const COMMAND: &str = "local_bash";

pub(crate) fn play(options: Options, mut scenario: Scenario) -> i32 {
    let resumed = options.resumed;
    let mut world = World::new(options, scenario.stubborn);
    world.phone = scenario.phone.take();
    let world = Arc::new(world);
    world.log(&json!({"args": world.options.args, "cwd": world.cwd, "pid": getpid().as_raw_nonzero().get()}));
    if resumed && scenario.lost_session {
        let error = format!("No conversation found with session ID: {}", world.session);
        world.emit(json!({"type": "result", "subtype": "error_during_execution", "is_error": true, "num_turns": 0,
            "duration_ms": 0, "errors": [error], "startup_failure_reason": "resume_target_not_found"}));
        eprintln!("{error}");
        return 1;
    }
    if let Err(error) = listen(world.clone()) {
        eprintln!("The signals are not available: {error}");
        return 1;
    }
    let input = world.clone();
    thread::spawn(move || control::read(&input));
    world.hook("SessionStart", json!({"source": if resumed { "resume" } else { "startup" }}));
    let servers: Vec<Server> = world.options.servers.iter().map(|(name, config)| Server::start(name, config)).collect();
    for server in &servers {
        world.log(&json!({"server": server.name, "tools": server.listed}));
    }
    *world.servers.lock().unwrap_or_else(PoisonError::into_inner) = servers;
    let mut failed = false;
    while let Some((next, stops)) = world.next() {
        failed = turn(&world, &mut scenario, next, stops);
        world.change(|state| state.turns += 1);
    }
    world.servers.lock().unwrap_or_else(PoisonError::into_inner).clear();
    world.end_commands();
    i32::from(failed && !world.state().interrupted)
}

fn listen(world: Arc<World>) -> std::io::Result<()> {
    let mut signals = Signals::new([SIGINT, SIGTERM])?;
    thread::spawn(move || {
        for signal in signals.forever() {
            if world.stubborn {
                continue;
            }
            if signal == SIGTERM {
                world.end_commands();
                std::process::exit(143);
            }
            world.change(|state| {
                state.stops += 1;
                state.closed = true;
                state.interrupted = true;
            });
        }
    });
    Ok(())
}

/// Returns whether the turn failed.
fn turn(world: &Arc<World>, scenario: &mut Scenario, next: Next, stops: u64) -> bool {
    let start = Instant::now();
    let (message, actions) = match next {
        Next::Message(message) => {
            let actions = scenario.pick(&message.text);
            (Some(message), actions)
        }
        Next::Wake(actions) => (None, actions),
    };
    let alone = message.is_none();
    let id = message.as_ref().and_then(|message| message.id.clone());
    world.lifecycle(&id, "started");
    let messages = Vec::from_iter(id);
    world.init(&messages);
    if let Some(message) = message {
        world.hook("UserPromptSubmit", json!({"prompt": message.text}));
    }
    let mut speaker = Speaker {
        world,
        agent: None,
        scenario: Some(scenario),
        stops,
        messages,
        later: Vec::new(),
        said: String::new(),
        output: 0,
        calls: 0,
    };
    let mut played = speaker.play(actions);
    while played.is_ok() && !speaker.later.is_empty() {
        let later = std::mem::take(&mut speaker.later);
        played = speaker.play(later);
    }
    if played.is_ok() {
        played = speaker.stop();
    }
    speaker.finish(played, alone, start)
}

impl Speaker<'_> {
    /// A hook at the end of the turn can block it with a reason, and Claude goes on. The scenario answers with its turn
    /// for the reason. Without one, the turn ends.
    fn stop(&mut self) -> Result<(), End> {
        let mut asked = false;
        loop {
            let fields = json!({"stop_hook_active": asked, "last_assistant_message": self.said});
            let answers = self.world.hook("Stop", fields);
            let block = |answer: &Value| answer.get("decision").and_then(Value::as_str) == Some("block");
            let reason = answers.iter().find(|answer| block(answer)).and_then(|answer| answer.get("reason"));
            let reason = reason.and_then(Value::as_str).unwrap_or_default().to_owned();
            let actions = self.scenario.as_mut().filter(|_| !reason.is_empty()).and_then(|s| s.pick_named(&reason));
            let Some(actions) = actions else { return Ok(()) };
            asked = true;
            self.play(actions)?;
        }
    }

    fn play(&mut self, actions: Vec<Action>) -> Result<(), End> {
        for action in actions {
            if self.agent.as_ref().is_some_and(|agent| self.world.state().stopped_tasks.contains(&agent.task)) {
                return Err(End::Stopped { on_tool: false });
            }
            self.one(action)?;
        }
        Ok(())
    }

    fn one(&mut self, action: Action) -> Result<(), End> {
        let idle = |_: Stopped| End::Stopped { on_tool: false };
        match action {
            Action::Say { text, deltas, delay_ms } => self.say(&text, deltas, delay_ms)?,
            Action::Think { text } => self.think(&text),
            Action::Ask { tool, allow, deny } => {
                let call = self.call_of(*tool);
                let then = if self.call(call, true)? { allow } else { deny };
                self.play(then)?;
            }
            Action::Hook { event, fields } => {
                self.world.hook(&event, fields);
            }
            Action::Limits { five_hours, week } => {
                self.world.change(|state| state.limits = [five_hours, week]);
                self.world.show_limits(json!({"status": "allowed"}));
            }
            Action::Credits { used, max } => {
                self.world.change(|state| {
                    state.limits[0] = 100.;
                    state.credits = Some([used, max]);
                });
                self.world.show_limits(json!({
                    "status": "rejected", "overageStatus": "allowed", "isUsingOverage": true
                }));
            }
            Action::Limited { secs } => {
                self.world.change(|state| {
                    state.limits[0] = 100.;
                    state.resets = jiff::Timestamp::now().as_second() + secs;
                });
                self.world.show_limits(json!({"status": "rejected"}));
                return Err(End::Limited);
            }
            Action::Raw { json } => self.world.send(&json),
            Action::Wait { ms } => self.world.sleep(self.stops, ms).map_err(idle)?,
            Action::Hang => {
                self.world.wait(self.stops, None, |_| None::<()>).map_err(idle)?;
            }
            Action::SignedOut => return Err(End::SignedOut),
            Action::Fail { text } => return Err(End::Failed(text)),
            // The kernel gives a page at its first write, so the bytes are not zeros.
            Action::Fill { megabytes } => std::mem::forget(std::hint::black_box(vec![1_u8; megabytes << 20])),
            Action::Crash { code, stderr } => {
                eprintln!("{stderr}");
                std::process::exit(code);
            }
            tool => {
                let call = self.call_of(tool);
                self.call(call, false)?;
            }
        }
        Ok(())
    }

    fn call_of(&self, action: Action) -> Call {
        Call::new(action, &self.world.cwd).unwrap_or_else(|| {
            eprintln!("The scenario asks before an action that is not a tool.");
            std::process::exit(2);
        })
    }

    /// Only the main conversation gives its text piece by piece. A subagent gives whole blocks.
    fn streams(&self) -> bool {
        self.agent.is_none() && self.world.options.partial
    }

    fn event(&self, event: Value) {
        self.world.emit(json!({"type": "stream_event", "event": event, "parent_tool_use_id": null}));
    }

    fn open(&self, block: Value) {
        let usage = self.world.change(|state| {
            state.tokens += 200;
            json!({"input_tokens": 2, "cache_creation_input_tokens": 200, "cache_read_input_tokens": state.tokens - 202})
        });
        if self.streams() {
            self.event(
                json!({"type": "message_start", "message": {"role": "assistant", "content": [], "usage": usage}}),
            );
            self.event(json!({"type": "content_block_start", "index": 0, "content_block": block}));
        }
    }

    fn delta(&self, delta: Value) {
        if self.streams() {
            self.event(json!({"type": "content_block_delta", "index": 0, "delta": delta}));
        }
    }

    fn close(&mut self, block: Value, reason: &str, aborted: bool) {
        self.output += block.to_string().len() as u64 / 4;
        let message = json!({"role": "assistant", "model": self.world.state().model, "content": [block]});
        let mut line = json!({"type": "assistant", "message": message});
        if aborted {
            line["aborted"] = true.into();
        }
        self.emit(line);
        if self.streams() && !aborted {
            self.event(json!({"type": "content_block_stop", "index": 0}));
            self.event(json!({"type": "message_delta", "delta": {"stop_reason": reason}}));
            self.event(json!({"type": "message_stop"}));
        }
    }

    fn emit(&self, mut line: Value) {
        line["parent_tool_use_id"] = Value::Null;
        if let Some(agent) = &self.agent {
            line["parent_tool_use_id"] = agent.call.as_str().into();
            line["agent_id"] = agent.task.as_str().into();
            line["subagent_type"] = "general-purpose".into();
        }
        self.world.emit(line);
    }

    fn say(&mut self, text: &str, deltas: u32, delay_ms: u64) -> Result<(), End> {
        self.open(json!({"type": "text", "text": ""}));
        let mut said = String::new();
        for piece in pieces(text, deltas) {
            let stopped = self.world.sleep(self.stops, delay_ms).is_err();
            if stopped {
                if !said.is_empty() {
                    self.close(json!({"type": "text", "text": said}), "", true);
                }
                return Err(End::Stopped { on_tool: false });
            }
            self.delta(json!({"type": "text_delta", "text": piece}));
            said.push_str(&piece);
        }
        self.close(json!({"type": "text", "text": said}), "end_turn", false);
        self.said = said;
        Ok(())
    }

    fn think(&mut self, text: &str) {
        self.open(json!({"type": "thinking", "thinking": "", "signature": ""}));
        self.delta(json!({"type": "thinking_delta", "thinking": text}));
        self.close(json!({"type": "thinking", "thinking": text, "signature": "c2ln"}), "end_turn", false);
    }

    /// Returns whether the call ran.
    fn call(&mut self, mut call: Call, ask: bool) -> Result<bool, End> {
        let id = self.world.id("toolu");
        call.id.clone_from(&id);
        self.calls += 1;
        self.open(json!({"type": "tool_use", "id": id, "name": call.name, "input": {}}));
        self.delta(json!({"type": "input_json_delta", "partial_json": call.input.to_string()}));
        self.close(json!({"type": "tool_use", "id": id, "name": call.name, "input": call.input}), "tool_use", false);

        if let Some((reason, note)) = self.refusal(&id, &mut call, ask)? {
            self.result(&id, &Output::error(reason), note);
            self.read_messages();
            return Ok(false);
        }
        let launched = matches!(call.effect, Effect::Agent { background: true, .. });
        let output = match &mut call.effect {
            Effect::Agent { label, background, actions, then } => {
                let kind = if call.name == "Bash" { COMMAND } else { AGENT };
                let agent = Agent { task: self.world.id("task"), call: id.clone(), label: std::mem::take(label), kind };
                let (actions, then) = (std::mem::take(actions), std::mem::take(then));
                match background {
                    true => Ok(self.start_task(agent, actions, then)),
                    false => self.delegate(agent, actions),
                }
            }
            _ => call.run(self.world, self.stops).map_err(|_| End::Stopped { on_tool: true }),
        };
        match output {
            Ok(output) => {
                let note = json!({"permission_decision": {"decision": "accept"}});
                match launched {
                    true => {
                        let mut line = result_line(&id, &output, note);
                        line["tool_use_result"] = match call.name.as_str() {
                            "Bash" => json!({"stdout": "", "stderr": "", "backgroundTaskId": "bash_1"}),
                            _ => json!({"isAsync": true, "status": "async_launched"}),
                        };
                        self.emit(line);
                    }
                    false => self.result(&id, &output, note),
                }
                let input = json!({"tool_name": call.name, "tool_input": call.input, "tool_use_id": id,
                                   "tool_response": output.content});
                let event = if output.fails { "PostToolUseFailure" } else { "PostToolUse" };
                self.world.hook(event, input);
                self.between()?;
                self.read_messages();
                Ok(true)
            }
            Err(End::Stopped { .. }) => {
                let note = json!({"non_execution_kind": "user-rejected", "call_ended": "stopped_during_run"});
                self.result(&id, &Output::error(NOT_RUN), note);
                Err(End::Stopped { on_tool: true })
            }
            Err(end) => Err(end),
        }
    }

    /// Why the call must not run, with the note of its result.
    fn refusal(&mut self, id: &str, call: &mut Call, ask: bool) -> Result<Option<(String, Value)>, End> {
        let rule = |by: &str| json!({"non_execution_kind": "permission-rule", "refused_by": by});
        let (denied, allowed, strict) = {
            let state = self.world.state();
            let denied = call.matches(&state.denied) || call.matches(&self.world.options.denied);
            (denied, call.matches(&state.allowed), state.mode == "dontAsk")
        };
        let question = matches!(call.effect, Effect::Question);
        let ask = ask || matches!(call.effect, Effect::Mcp { .. }) || (strict && call.writes());
        let ask = question || (ask && !allowed);
        if denied || (ask && strict && !question) {
            let (kind, by, end) = match denied {
                true => ("rule", "rule", ""),
                false => ("mode", "dont_ask", " because Claude Code is running in don't ask mode"),
            };
            let reason = format!("Permission to use {} has been denied{end}.", call.name);
            self.world.emit(json!({"type": "system", "subtype": "permission_denied", "tool_name": call.name,
                "tool_use_id": id, "decision_reason_type": kind, "message": reason}));
            return Ok(Some((reason, rule(by))));
        }
        if !ask {
            return Ok(None);
        }
        self.ask(id, call, question)
    }

    fn ask(&mut self, id: &str, call: &mut Call, question: bool) -> Result<Option<(String, Value)>, End> {
        let request_id = self.world.uuid();
        let mut request = json!({"subtype": "can_use_tool", "tool_name": call.name, "display_name": call.name,
            "input": call.input, "tool_use_id": id});
        if question {
            request["requires_user_interaction"] = true.into();
        } else {
            request["permission_suggestions"] = call.rule();
        }
        if let Some(agent) = &self.agent {
            request["agent_id"] = agent.task.as_str().into();
        }
        self.world.send(&json!({"type": "control_request", "request_id": request_id, "request": request}));
        let Ok(answer) = self.world.wait(self.stops, None, |state| state.answers.remove(&request_id)) else {
            self.world.send(&json!({"type": "control_cancel_request", "request_id": request_id}));
            let note = json!({"non_execution_kind": "user-rejected", "call_ended": "stopped_before_run"});
            self.result(id, &Output::error(NOT_RUN), note);
            return Err(End::Stopped { on_tool: true });
        };
        let answer = answer.unwrap_or_default();
        let body = &answer["response"];
        if body["behavior"] != "allow" {
            let reason = body["message"].as_str().or_else(|| answer["error"].as_str()).unwrap_or(NOT_RUN).to_owned();
            return Ok(Some((reason, json!({"non_execution_kind": "permission-rule"}))));
        }
        if body["updatedInput"].is_object() {
            call.input = body["updatedInput"].clone();
        }
        let updates = body["updatedPermissions"].as_array().into_iter().flatten();
        let rules = updates.filter(|u| u["type"] == "addRules").filter_map(|u| u["rules"].as_array()).flatten();
        let rules = rules.filter_map(|rule| {
            let name = rule["toolName"].as_str()?;
            Some(rule["ruleContent"].as_str().map_or_else(|| name.to_owned(), |content| format!("{name}({content})")))
        });
        self.world.change(|state| state.allowed.extend(rules));
        Ok(None)
    }

    /// The client can add a note to the results of a step. The scenario answers the note as it answers a message.
    fn between(&mut self) -> Result<(), End> {
        let Some(callback) = self.world.state().between.clone() else { return Ok(()) };
        let request_id = self.world.uuid();
        let mut input = json!({"hook_event_name": "PostToolBatch"});
        if let Some(agent) = &self.agent {
            input["agent_id"] = agent.task.as_str().into();
        }
        let request = json!({"subtype": "hook_callback", "callback_id": callback, "input": input});
        self.world.send(&json!({"type": "control_request", "request_id": request_id, "request": request}));
        let answer = self.world.wait(self.stops, None, |state| state.answers.remove(&request_id));
        let answer = answer.map_err(|_| End::Stopped { on_tool: false })?.unwrap_or_default();
        let note = answer.pointer("/response/hookSpecificOutput/additionalContext").and_then(Value::as_str);
        let actions = note.and_then(|note| self.scenario.as_mut()?.pick_named(note));
        self.later.extend(actions.unwrap_or_default());
        Ok(())
    }

    fn result(&self, id: &str, output: &Output, note: Value) {
        self.emit(result_line(id, output, note));
    }

    /// The messages that came during the tool join the turn.
    fn read_messages(&mut self) {
        let Some(scenario) = self.scenario.as_deref_mut() else { return };
        let messages: Vec<_> = self.world.state().messages.drain(..).collect();
        for message in messages {
            self.world.lifecycle(&message.id, "started");
            self.messages.extend(message.id);
            self.later.extend(scenario.pick_named(&message.text).unwrap_or_default());
        }
    }

    fn child<'b>(world: &'b Arc<World>, agent: Agent, stops: u64) -> Speaker<'b> {
        Speaker {
            world,
            agent: Some(agent),
            scenario: None,
            stops,
            messages: Vec::new(),
            later: Vec::new(),
            said: String::new(),
            output: 0,
            calls: 0,
        }
    }

    fn delegate(&mut self, agent: Agent, actions: Vec<Action>) -> Result<Output, End> {
        started(self.world, &agent, false);
        let mut child = Self::child(self.world, agent.clone(), self.stops);
        let played = child.play(actions);
        let said = std::mem::take(&mut child.said);
        ended(self.world, &agent, played.is_ok(), &said);
        match played {
            Ok(()) => Ok(Output { content: json!([{"type": "text", "text": said}]), fails: false }),
            Err(End::Failed(error)) => Ok(Output::error(error)),
            Err(stopped) => Err(stopped),
        }
    }

    fn start_task(&self, agent: Agent, actions: Vec<Action>, then: Vec<Action>) -> Output {
        let mut row = json!({"task_id": agent.task, "task_type": agent.kind, "description": agent.label,
                             "tool_use_id": agent.call});
        if agent.kind == AGENT {
            row["subagent_type"] = "general-purpose".into();
        }
        let turns = self.world.change(|state| {
            state.tasks.push(row);
            state.turns
        });
        self.world.show_tasks();
        started(self.world, &agent, true);
        let (world, stops) = (self.world.clone(), self.stops);
        thread::spawn(move || {
            let turn_over = world.wait(stops, None, |state| (state.turns > turns).then_some(()));
            let mut child = Speaker::child(&world, agent.clone(), stops);
            let finished = turn_over.is_ok() && child.play(actions).is_ok();
            if world.state().stopped_tasks.contains(&agent.task) {
                return;
            }
            ended(&world, &agent, finished, &child.said);
            world.change(|state| state.tasks.retain(|task| task["task_id"] != agent.task.as_str()));
            world.show_tasks();
            if finished {
                world.change(|state| state.wakeups.push_back(then));
            }
        });
        Output { content: json!([{"type": "text", "text": "Launched in the background."}]), fails: false }
    }

    fn finish(&mut self, played: Result<(), End>, alone: bool, start: Instant) -> bool {
        let (failed, stopped) = (played.is_err(), matches!(played, Err(End::Stopped { .. })));
        let mut result = json!({"type": "result", "subtype": "success", "is_error": false, "result": self.said,
            "terminal_reason": "completed", "stop_reason": "end_turn"});
        match played {
            Ok(()) => {}
            Err(End::Stopped { on_tool }) => {
                let (text, reason) = match on_tool {
                    true => ("[Request interrupted by user for tool use]", "aborted_tools"),
                    false => ("[Request interrupted by user]", "aborted_streaming"),
                };
                self.emit(
                    json!({"type": "user", "message": {"role": "user", "content": [{"type": "text", "text": text}]}}),
                );
                result = json!({"type": "result", "subtype": "error_during_execution", "is_error": true,
                    "terminal_reason": reason, "stop_reason": null, "errors": ["stopped"]});
            }
            Err(end @ (End::SignedOut | End::Limited)) => {
                let (text, error) = match end {
                    End::Limited => (NO_ROOM, "rate_limit"),
                    _ => (LOGIN_EXPIRED, "authentication_failed"),
                };
                let content = json!([{"type": "text", "text": text}]);
                let message = json!({"role": "assistant", "model": "<synthetic>", "content": content});
                self.emit(json!({"type": "assistant", "message": message, "error": error}));
                result["is_error"] = true.into();
                result["result"] = text.into();
                result["terminal_reason"] = "api_error".into();
            }
            Err(End::Failed(error)) => {
                self.close(json!({"type": "text", "text": error}), "end_turn", false);
                result["is_error"] = true.into();
                result["result"] = error.into();
                result["terminal_reason"] = "api_error".into();
            }
        }
        let duration = Duration::as_millis(&start.elapsed()) as u64;
        let tokens = self.world.state().tokens;
        result["duration_ms"] = duration.into();
        result["num_turns"] = (self.calls + 1).into();
        result["usage"] = json!({"input_tokens": 2, "output_tokens": self.output, "cache_read_input_tokens": tokens,
                                 "cache_creation_input_tokens": 200});
        if !self.messages.is_empty() {
            result["user_message_uuids"] = self.messages.clone().into();
        }
        if alone {
            result["origin"] = json!({"kind": "task-notification"});
        }
        self.world.emit(result);
        for id in self.messages.drain(..).rev() {
            self.world.lifecycle(&Some(id), if stopped { "cancelled" } else { "completed" });
        }
        failed
    }
}

fn started(world: &World, agent: &Agent, background: bool) {
    world.emit(json!({"type": "system", "subtype": "task_started", "task_id": agent.task, "tool_use_id": agent.call,
        "description": agent.label, "task_type": agent.kind, "is_backgrounded": background}));
}

fn ended(world: &World, agent: &Agent, finished: bool, said: &str) {
    let status = if finished { "completed" } else { "killed" };
    world
        .emit(json!({"type": "system", "subtype": "task_updated", "task_id": agent.task, "patch": {"status": status}}));
    world.emit(json!({"type": "system", "subtype": "task_notification", "task_id": agent.task, "status": status,
        "tool_use_id": agent.call, "summary": said}));
}

fn result_line(id: &str, output: &Output, mut note: Value) -> Value {
    note["id"] = id.into();
    let block = json!({"type": "tool_result", "tool_use_id": id, "content": output.content, "is_error": output.fails});
    json!({"type": "user", "message": {"role": "user", "content": [block]}, "tool_result_meta": [note]})
}

/// Never cuts a character.
fn pieces(text: &str, count: u32) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let size = chars.len().div_ceil(count.max(1) as usize).max(1);
    chars.chunks(size).map(|piece| piece.iter().collect()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_cut_in_pieces_of_whole_characters() {
        assert_eq!(pieces("héllo", 2), ["hél", "lo"]);
        assert_eq!(pieces("abc", 10), ["a", "b", "c"]);
        assert_eq!(pieces("abc", 0), ["abc"]);
        assert!(pieces("", 3).is_empty());
    }
}
