//! What a line does not say alone: the call behind a subagent, and whether the equipment changed.

use crate::{Event, MessageState, Ready, ToolStart, wire::Wire};
use protocol::{ContextFill, SIGNED_OUT};
use serde_json::Value;
use std::collections::HashMap;

/// The events of the hooks that the turn waits for with no tool at work. A hook of a tool shows as its tool.
const WAITS: [&str; 2] = ["Stop", "UserPromptSubmit"];

/// What the session does with a line.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Show(Event),
    /// An answer to a request of the app.
    Reply {
        id: String,
        result: Result<Value, String>,
    },
    /// Claude waits for a word of the app between two steps. `unanswered`: the user wrote during the turn, and Claude
    /// said nothing since.
    Between {
        id: String,
        unanswered: bool,
    },
    /// A request to refuse, so that Claude Code does not wait.
    Refuse {
        id: String,
        kind: String,
    },
    /// The process stops before the first turn.
    Refused {
        cause: String,
        text: String,
    },
}

/// The memory of a session between two lines.
#[derive(Debug, Default)]
pub struct Tracker {
    calls: HashMap<String, String>,
    /// The name of each subagent, by its call.
    names: HashMap<String, String>,
    ready: Option<Box<Ready>>,
    size: u32,
    /// The last message of Claude in this turn.
    said: Option<String>,
    /// The last message of Claude when it read the last message of the user in this turn.
    said_before: Option<String>,
    /// The event of each hook at work, by its id.
    hooks: HashMap<String, String>,
    /// The messages that started the turn. `None`: no turn runs.
    started: Option<Vec<String>>,
    /// The user wrote during the turn, and Claude said nothing since.
    unanswered: bool,
    signed_out: bool,
}

impl Tracker {
    pub fn apply(&mut self, wire: Wire) -> Vec<Step> {
        match wire {
            Wire::Event(Event::Background { mut tasks }) => {
                for task in &mut tasks {
                    task.call = self.calls.get(&task.id).cloned();
                }
                vec![Step::Show(Event::Background { tasks })]
            }
            Wire::Event(Event::ToolStart(mut start)) => {
                self.name(&mut start);
                vec![Step::Show(Event::ToolStart(start))]
            }
            Wire::Event(Event::TurnEnd(mut end)) => {
                // A hook that the user stops does not always say that it ended.
                self.hooks.clear();
                (self.started, self.unanswered, self.said_before) = (None, false, None);
                end.reply = self.said.take();
                if std::mem::take(&mut self.signed_out) && end.error.is_some() {
                    end.error = Some(SIGNED_OUT.into());
                }
                vec![Step::Show(Event::TurnEnd(end))]
            }
            Wire::Event(Event::Message { id, state: MessageState::Taken { .. } }) => {
                let after = self.said.clone().filter(|said| self.said_before.as_ref() != Some(said));
                self.said_before.clone_from(&self.said);
                vec![Step::Show(Event::Message { id, state: MessageState::Taken { after } })]
            }
            Wire::Event(event) => {
                if matches!(&event, Event::Text { text, parent: None } if !text.trim().is_empty()) {
                    self.unanswered = false;
                }
                vec![Step::Show(event)]
            }
            Wire::SignedOut { text } => {
                tracing::info!(text, "Claude Code has no login that works");
                self.signed_out = true;
                Vec::new()
            }
            Wire::Said { uuid } => {
                self.said = Some(uuid);
                Vec::new()
            }
            Wire::Turn { ready, messages } => {
                self.started = Some(messages.clone());
                let start = Step::Show(Event::TurnStart { messages });
                if self.ready.as_ref() == Some(&ready) {
                    return vec![start];
                }
                self.ready = Some(ready.clone());
                vec![Step::Show(Event::Ready(ready)), start]
            }
            Wire::Ask { mut permission, agent } => {
                permission.parent = agent.and_then(|agent| self.calls.get(&agent).cloned());
                vec![Step::Show(Event::Permission(permission))]
            }
            Wire::Task { task, call } => {
                self.calls.insert(task, call);
                Vec::new()
            }
            Wire::Hook { id, event, open } => {
                let before = self.waiting();
                if !open {
                    self.hooks.remove(&id);
                } else if WAITS.contains(&event.as_str()) {
                    self.hooks.insert(id, event);
                }
                let event = self.waiting();
                if event == before { Vec::new() } else { vec![Step::Show(Event::Hook { event })] }
            }
            Wire::Context { tokens } => match self.size {
                0 => Vec::new(),
                size => vec![Step::Show(Event::ContextFill(ContextFill { used: tokens, size }))],
            },
            Wire::Reply { id, result } => vec![Step::Reply { id, result }],
            Wire::Between { id, agent } => {
                vec![Step::Between { id, unanswered: self.unanswered && agent.is_none() }]
            }
            Wire::Request { id, kind, json } => {
                let show = Step::Show(Event::Unknown { kind: format!("control_request.{kind}"), json });
                vec![show, Step::Refuse { id, kind }]
            }
            Wire::Refused { cause, text } => vec![Step::Refused { cause, text }],
        }
    }

    /// Claude reads a message of the user. One that starts a turn has its answer at the end of the turn at the latest.
    pub fn reads(&mut self, message: &str) {
        let joins = |started: &Vec<String>| started.iter().all(|id| id != message);
        self.unanswered |= self.started.as_ref().is_some_and(joins);
    }

    /// A message to a subagent runs it again under the call of the message. It keeps the name of the subagent, so that
    /// its posts and its row say who writes.
    fn name(&mut self, start: &mut ToolStart) {
        match start.name.as_str() {
            "Agent" | "Task" => {}
            "SendMessage" => {
                let to = start.input.get("to").and_then(Value::as_str).unwrap_or_default();
                let known = self.calls.get(to).and_then(|call| self.names.get(call));
                match known {
                    Some(name) => start.target = name.clone(),
                    None if self.names.values().any(|name| name == to) => start.target = to.to_owned(),
                    None => {}
                }
            }
            _ => return,
        }
        self.names.insert(start.call.clone(), start.target.clone());
    }

    fn waiting(&self) -> Option<String> {
        self.hooks.values().min().cloned()
    }

    /// The answer to `get_context_usage`. The size it gives also serves the next calls of the turn.
    pub fn fill(&mut self, reply: &Value) -> Option<ContextFill> {
        let tokens = |key: &str| reply[key].as_u64().map(|n| n.min(u32::MAX.into()) as u32);
        let fill = ContextFill { used: tokens("totalTokens")?, size: tokens("maxTokens")? };
        self.size = fill.size;
        Some(fill)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::decode;
    use serde_json::json;
    use std::path::Path;

    fn feed(tracker: &mut Tracker, message: Value) -> Vec<Step> {
        decode(&message.to_string(), Path::new("/work")).into_iter().flat_map(|w| tracker.apply(w)).collect()
    }

    #[test]
    fn the_permission_of_a_subagent_points_to_its_call() {
        let mut tracker = Tracker::default();
        let started = json!({"type": "system", "subtype": "task_started", "task_id": "a1", "tool_use_id": "call_1"});
        assert!(feed(&mut tracker, started).is_empty());
        let ask = json!({"type": "control_request", "request_id": "r", "request": {
            "subtype": "can_use_tool", "tool_name": "Bash", "input": {"command": "ls"}, "tool_use_id": "call_2", "agent_id": "a1"}});
        let [Step::Show(Event::Permission(permission))] = &feed(&mut tracker, ask)[..] else { panic!() };
        assert_eq!(permission.parent.as_deref(), Some("call_1"));
        let tasks = json!({"type": "system", "subtype": "background_tasks_changed", "tasks": [
            {"task_id": "a1", "task_type": "local_agent", "description": "Look"}]});
        let [Step::Show(Event::Background { tasks })] = &feed(&mut tracker, tasks)[..] else { panic!() };
        assert_eq!(tasks[0].call.as_deref(), Some("call_1"));
    }

    #[test]
    fn a_message_that_joins_the_turn_waits_for_a_text_of_the_main_conversation() {
        let mut tracker = Tracker::default();
        let turn = |id: &str| json!({"type": "system", "subtype": "init", "user_message_uuids": [id]});
        let between = |agent: Option<&str>| {
            let input = json!({"hook_event_name": "PostToolBatch", "agent_id": agent});
            let request = json!({"subtype": "hook_callback", "callback_id": crate::wire::BETWEEN, "input": input});
            json!({"type": "control_request", "request_id": "r", "request": request})
        };
        let said = |text: &str, parent: Option<&str>| {
            json!({"type": "assistant", "parent_tool_use_id": parent,
                   "message": {"content": [{"type": "text", "text": text}]}})
        };
        let waits = |tracker: &mut Tracker, agent| match feed(tracker, between(agent)).as_slice() {
            [Step::Between { id, unanswered }] if id == "r" => *unanswered,
            other => panic!("{other:?}"),
        };
        tracker.reads("m0");
        feed(&mut tracker, turn("m1"));
        tracker.reads("m1");
        assert!(!waits(&mut tracker, None), "the message that starts a turn has its answer at the end");
        tracker.reads("m2");
        assert!(waits(&mut tracker, None));
        assert!(!waits(&mut tracker, Some("a1")), "a subagent does not answer the user");
        feed(&mut tracker, said("I look at it.", Some("call_1")));
        feed(&mut tracker, said("  ", None));
        assert!(waits(&mut tracker, None), "the user has no answer from a subagent, or from an empty text");
        feed(&mut tracker, said("Because of the cache.", None));
        assert!(!waits(&mut tracker, None));
        tracker.reads("m3");
        feed(&mut tracker, json!({"type": "result", "subtype": "success", "usage": {}}));
        feed(&mut tracker, turn("m4"));
        assert!(!waits(&mut tracker, None), "the end of a turn answers");
    }

    #[test]
    fn a_message_that_joins_the_turn_names_the_last_message_of_claude() {
        let mut tracker = Tracker::default();
        let said = |uuid: &str| json!({"type": "assistant", "uuid": uuid, "message": {"content": [{"type": "text", "text": "Yes."}]}});
        let taken = |tracker: &mut Tracker| {
            let started = json!({"type": "command_lifecycle", "command_uuid": "m", "state": "started"});
            match feed(tracker, started).as_slice() {
                [Step::Show(Event::Message { state: MessageState::Taken { after }, .. })] => after.clone(),
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(taken(&mut tracker), None, "the message starts the turn");
        feed(&mut tracker, said("a1"));
        feed(&mut tracker, said("a2"));
        assert_eq!(taken(&mut tracker).as_deref(), Some("a2"));
        assert_eq!(taken(&mut tracker), None, "Claude said nothing between the two messages");
        feed(&mut tracker, said("a3"));
        assert_eq!(taken(&mut tracker).as_deref(), Some("a3"));
        feed(&mut tracker, json!({"type": "result", "subtype": "success", "usage": {}}));
        assert_eq!(taken(&mut tracker), None);
    }

    #[test]
    fn a_hook_of_the_end_shows_until_the_last_one_ends() {
        let mut tracker = Tracker::default();
        let mut hook = |subtype: &str, id: &str, event: &str| {
            let line =
                json!({"type": "system", "subtype": subtype, "hook_id": id, "hook_name": event, "hook_event": event});
            match &feed(&mut tracker, line)[..] {
                [] => None,
                [Step::Show(Event::Hook { event })] => Some(event.clone()),
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(hook("hook_started", "h0", "PostToolUse"), None, "a hook of a tool shows as its tool");
        assert_eq!(hook("hook_started", "h1", "Stop"), Some(Some("Stop".into())));
        assert_eq!(hook("hook_started", "h2", "Stop"), None);
        assert_eq!(hook("hook_response", "h1", "Stop"), None, "another hook still runs");
        assert_eq!(hook("hook_response", "h2", "Stop"), Some(None));
        hook("hook_started", "h3", "Stop");
        feed(&mut tracker, json!({"type": "result", "subtype": "success", "usage": {}}));
        assert!(tracker.hooks.is_empty(), "the end of the turn forgets a hook that does not say its end");
    }

    #[test]
    fn the_end_of_a_turn_has_the_last_message_of_the_main_conversation() {
        let mut tracker = Tracker::default();
        let said = |uuid: &str, parent: Option<&str>| {
            json!({"type": "assistant", "uuid": uuid, "parent_tool_use_id": parent,
                   "message": {"content": [{"type": "text", "text": "Done."}]}})
        };
        feed(&mut tracker, said("m1", None));
        feed(&mut tracker, said("m2", None));
        feed(&mut tracker, said("sub", Some("call_1")));
        let result = json!({"type": "result", "subtype": "success", "usage": {}});
        let [Step::Show(Event::TurnEnd(end))] = &feed(&mut tracker, result.clone())[..] else { panic!() };
        assert_eq!(end.reply.as_deref(), Some("m2"), "a subagent does not count");
        let [Step::Show(Event::TurnEnd(next))] = &feed(&mut tracker, result)[..] else { panic!() };
        assert_eq!(next.reply, None, "a turn without a message of Claude has none");
    }

    #[test]
    fn a_login_that_ended_gives_its_reason_one_time_and_no_command() {
        let mut tracker = Tracker::default();
        let told = "Failed to authenticate: this login reached its time limit. Run `claude auth login`";
        let refused = |parent: Option<&str>| {
            json!({"type": "assistant", "parent_tool_use_id": parent, "uuid": "u", "error": "authentication_failed",
                   "message": {"content": [{"type": "text", "text": told}]}})
        };
        let result = |error: bool| json!({"type": "result", "subtype": "success", "is_error": error, "result": told, "usage": {}});
        feed(&mut tracker, json!({"type": "assistant", "uuid": "m1", "message": {"content": []}}));
        assert_eq!(feed(&mut tracker, refused(None)), [], "the end of the turn says it");
        let [Step::Show(Event::TurnEnd(end))] = &feed(&mut tracker, result(true))[..] else { panic!() };
        assert_eq!((end.error.as_deref(), end.reply.as_deref()), (Some(SIGNED_OUT), Some("m1")));
        let [Step::Show(Event::TurnEnd(next))] = &feed(&mut tracker, result(true))[..] else { panic!() };
        assert_eq!(next.error.as_deref(), Some(told), "another error keeps its text");
        assert_eq!(feed(&mut tracker, refused(Some("call_1"))).len(), 1, "a subagent shows its own error");
    }

    #[test]
    fn the_equipment_shows_only_when_it_changes() {
        let mut tracker = Tracker::default();
        let init = |status: &str| {
            json!({"type": "system", "subtype": "init", "session_id": "s", "tools": ["Read", "mcp__app__show"],
                   "mcp_servers": [{"name": "app", "status": status}]})
        };
        assert_eq!(feed(&mut tracker, init("pending")).len(), 2);
        assert_eq!(feed(&mut tracker, init("pending")), [Step::Show(Event::TurnStart { messages: vec![] })]);
        let again = feed(&mut tracker, init("connected"));
        let Step::Show(Event::Ready(ready)) = &again[0] else { panic!() };
        assert_eq!(ready.servers[0].tools, 1);
    }

    #[test]
    fn the_fill_needs_a_size() {
        let mut tracker = Tracker::default();
        let call = json!({"type": "stream_event", "parent_tool_use_id": null, "event": {"type": "message_start",
            "message": {"usage": {"input_tokens": 2, "cache_read_input_tokens": 90, "cache_creation_input_tokens": 8}}}});
        assert!(feed(&mut tracker, call.clone()).is_empty());
        let reply = json!({"totalTokens": 50, "maxTokens": 1000});
        assert_eq!(tracker.fill(&reply), Some(ContextFill { used: 50, size: 1000 }));
        let shown = feed(&mut tracker, call);
        assert_eq!(shown, [Step::Show(Event::ContextFill(ContextFill { used: 100, size: 1000 }))]);
        assert_eq!(tracker.fill(&json!({})), None);
    }

    #[test]
    fn a_message_to_a_subagent_keeps_its_name() {
        let mut tracker = Tracker::default();
        let start = |id: &str, name: &str, input: Value| json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": id, "name": name, "input": input}]}});
        feed(&mut tracker, start("call_1", "Agent", json!({"description": "Code the icons", "prompt": "Go"})));
        feed(
            &mut tracker,
            json!({"type": "system", "subtype": "task_started", "task_id": "a1", "tool_use_id": "call_1"}),
        );
        let send =
            |id: &str, to: &str| start(id, "SendMessage", json!({"to": to, "summary": "Go on", "message": "Now"}));
        let target = |steps: Vec<Step>| match &steps[..] {
            [Step::Show(Event::ToolStart(start))] => start.target.clone(),
            _ => panic!("{steps:?}"),
        };
        assert_eq!(target(feed(&mut tracker, send("call_2", "a1"))), "Code the icons");
        assert_eq!(target(feed(&mut tracker, send("call_3", "Code the icons"))), "Code the icons");
        assert_eq!(target(feed(&mut tracker, send("call_4", "a9"))), "Go on", "an unknown agent keeps the summary");
    }
}
