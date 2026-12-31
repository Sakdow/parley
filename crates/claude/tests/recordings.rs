//! The decoder on the real output of Claude Code. `PROTOCOL.md` says how `tests/sessions` was recorded.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use claude::{
    BackgroundTask, Event, MessageState, Permission, ToolEnd, ToolStart, TurnEnd, questions,
    track::{Step, Tracker},
    wire::decode,
};
use protocol::{ToolState, ToolVerb};
use serde_json::Value;
use std::{fs, path::Path};

const SESSIONS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/sessions");

fn replay(name: &str) -> Vec<Step> {
    let text = fs::read_to_string(format!("{SESSIONS}/2.1.348-{name}.jsonl")).unwrap();
    let mut tracker = Tracker::default();
    text.lines()
        .flat_map(|line| decode(line, Path::new("/work/demo")))
        .flat_map(|wire| {
            if let claude::wire::Wire::Reply { result: Ok(reply), .. } = &wire {
                tracker.fill(reply);
            }
            tracker.apply(wire)
        })
        .collect()
}

fn events(name: &str) -> Vec<Event> {
    let shown = replay(name).into_iter().filter_map(|step| match step {
        Step::Show(event) => Some(event),
        _ => None,
    });
    shown.collect()
}

fn ends(events: &[Event]) -> Vec<&TurnEnd> {
    events.iter().filter_map(|event| if let Event::TurnEnd(end) = event { Some(&**end) } else { None }).collect()
}

fn permissions(events: &[Event]) -> Vec<&Permission> {
    events.iter().filter_map(|event| if let Event::Permission(asked) = event { Some(&**asked) } else { None }).collect()
}

fn starts(events: &[Event]) -> Vec<&ToolStart> {
    events.iter().filter_map(|event| if let Event::ToolStart(start) = event { Some(&**start) } else { None }).collect()
}

fn results(events: &[Event]) -> Vec<&ToolEnd> {
    events.iter().filter_map(|event| if let Event::ToolEnd(end) = event { Some(end) } else { None }).collect()
}

fn place(events: &[Event], found: impl Fn(&Event) -> bool) -> usize {
    events.iter().position(found).unwrap()
}

#[test]
fn every_message_is_known() {
    let mut count = 0;
    for file in fs::read_dir(SESSIONS).unwrap() {
        let text = fs::read_to_string(file.unwrap().path()).unwrap();
        for line in text.lines() {
            count += 1;
            for wire in decode(line, Path::new("/work/demo")) {
                assert!(
                    !matches!(
                        wire,
                        claude::wire::Wire::Event(Event::Unknown { .. }) | claude::wire::Wire::Request { .. }
                    ),
                    "{wire:?}"
                );
            }
        }
    }
    assert!(count > 500, "{count} lines");
}

/// A call ends with its result, or with its task when it goes on in the background.
#[test]
fn each_call_ends_once() {
    for name in ["permissions", "background", "modes", "hook-refusal", "tasks"] {
        let events = events(name);
        let started: Vec<_> = starts(&events).iter().map(|start| start.call.clone()).collect();
        let away: Vec<_> = events
            .iter()
            .filter_map(|event| if let Event::Backgrounded { call } = event { Some(call.clone()) } else { None })
            .collect();
        let tasks = events.iter().filter_map(|event| match event {
            Event::TaskEnd { call, .. } if away.contains(call) => Some(call.clone()),
            _ => None,
        });
        let ended: Vec<_> = results(&events).iter().map(|end| end.call.clone()).chain(tasks).collect();
        assert_eq!(started.len(), ended.len(), "{name}");
        assert!(started.iter().all(|call| ended.contains(call)), "{name}");
    }
}

#[test]
fn the_live_text_is_the_text_of_the_block() {
    let events = events("permissions");
    let mut live = String::new();
    let mut blocks = 0;
    for event in &events {
        match event {
            Event::TextDelta { text, .. } => live.push_str(text),
            Event::Text { text, .. } => {
                assert_eq!(std::mem::take(&mut live), *text);
                blocks += 1;
            }
            _ => {}
        }
    }
    assert!(blocks >= 3);
}

#[test]
fn a_permission_is_allowed_then_refused_then_stopped() {
    let events = events("permissions");
    let asked = permissions(&events);
    assert_eq!(asked.len(), 3);
    assert_eq!((asked[0].verb, asked[0].target.as_str()), (ToolVerb::Run, "sleep 4 && touch a.txt"));
    assert_eq!(asked[0].rule.as_ref().unwrap()["rules"][0]["toolName"], "Bash");
    let state = |call: &str| results(&events).into_iter().find(|end| end.call == call).unwrap().state;
    assert_eq!(
        asked.iter().map(|asked| state(&asked.call)).collect::<Vec<_>>(),
        [ToolState::Done, ToolState::Refused, ToolState::Refused]
    );
    let refused = results(&events).into_iter().find(|end| end.call == asked[1].call).unwrap();
    assert_eq!(refused.output, "Not this file.");
    let gone = place(&events, |event| matches!(event, Event::PermissionGone { id } if *id == asked[2].id));
    let stopped = place(&events, |event| matches!(event, Event::TurnEnd(end) if end.interrupted));
    assert!(gone < stopped);
    assert!(ends(&events).iter().all(|end| end.error.is_none()));
}

#[test]
fn a_message_joins_the_turn_during_a_tool() {
    let events = events("permissions");
    let first = ends(&events)[0];
    assert_eq!(first.messages.len(), 2);
    let second = &first.messages[1];
    let at = |wanted: fn(&MessageState) -> bool| {
        place(&events, |event| matches!(event, Event::Message { id, state } if id == second && wanted(state)))
    };
    let result = place(&events, |event| matches!(event, Event::ToolEnd(_)));
    let taken = at(|state| matches!(state, MessageState::Taken { .. }));
    assert!(at(|state| *state == MessageState::Queued) < result && result < taken);
    let Event::Message { state: MessageState::Taken { after }, .. } = &events[taken] else { panic!() };
    assert!(after.is_some() && *after != first.reply, "Claude spoke before the message and after it");
    let turns = events.iter().filter(|event| matches!(event, Event::TurnStart { .. })).count();
    assert_eq!(turns, ends(&events).len());
}

#[test]
fn a_message_during_the_last_text_starts_the_next_turn() {
    let events = events("background");
    let messages: Vec<_> = ends(&events).iter().take(2).map(|end| end.messages.len()).collect();
    assert_eq!(messages, [1, 1]);
}

#[test]
fn a_background_agent_asks_after_the_end_of_the_turn() {
    let events = events("background");
    let [asked] = &permissions(&events)[..] else { panic!() };
    let agent = starts(&events).into_iter().find(|start| start.name == "Agent").unwrap();
    assert_eq!(asked.parent.as_ref(), Some(&agent.call));
    let question = place(&events, |event| matches!(event, Event::Permission(_)));
    let before = events[..question].iter().rposition(|event| matches!(event, Event::TurnEnd(_))).unwrap();
    let launch = place(&events, |event| matches!(event, Event::ToolStart(start) if start.call == agent.call));
    assert!(launch < before, "the turn that started the agent is over");
    let inner = starts(&events).into_iter().find(|start| start.call == asked.call).unwrap();
    assert_eq!(inner.parent.as_ref(), Some(&agent.call));
    let tasks: Vec<_> =
        events.iter().filter_map(|e| if let Event::Background { tasks } = e { Some(tasks) } else { None }).collect();
    let calls = |tasks: &Vec<BackgroundTask>| tasks.iter().map(|task| task.call.clone()).collect::<Vec<_>>();
    let told: Vec<_> = tasks.into_iter().map(calls).collect();
    assert_eq!(told, [vec![None], vec![Some(agent.call.clone())], vec![]], "Claude Code tells the call after the task");
    let alone = ends(&events).into_iter().find(|end| end.alone).unwrap();
    assert!(alone.messages.is_empty() && alone.error.is_none());
}

#[test]
fn a_question_comes_as_an_interactive_permission() {
    let events = events("modes");
    let asked = permissions(&events).into_iter().find(|asked| asked.interactive).unwrap();
    assert_eq!(asked.tool, claude::ASK_TOOL);
    let question = &questions(&asked.input)[0];
    assert_eq!(question.text, "Tea or coffee?");
    assert_eq!(question.choices.len(), 2);
    let end = results(&events).into_iter().find(|end| end.call == asked.call).unwrap();
    assert!(end.output.contains("Coffee") && end.state == ToolState::Done);
}

#[test]
fn dont_ask_refuses_a_write_and_the_stop_cancels_a_message() {
    let events = events("modes");
    let state = |target: &str| {
        let start = starts(&events).into_iter().find(|start| start.target == target).unwrap();
        results(&events).into_iter().find(|end| end.call == start.call).unwrap().state
    };
    assert_eq!(state("x.txt"), ToolState::Refused);
    assert_eq!(state("echo hi > x.txt"), ToolState::Refused);
    assert_eq!(state("ls"), ToolState::Done);
    let stopped = results(&events).into_iter().rfind(|end| end.state == ToolState::Failed).unwrap();
    assert!(starts(&events).iter().any(|s| s.call == stopped.call && s.target == "sleep 6; echo end"));
    assert!(events.iter().any(|event| matches!(event, Event::Message { state: MessageState::Cancelled, .. })));
}

#[test]
fn a_hook_refuses_with_its_reason() {
    let events = events("hook-refusal");
    let refused = results(&events).into_iter().find(|end| end.state == ToolState::Refused).unwrap();
    assert!(refused.output.ends_with("Not allowed here."), "{}", refused.output);
}

#[test]
fn the_first_turn_gives_the_equipment_and_the_limits() {
    let events = events("permissions");
    let Event::Ready(ready) = &events[place(&events, |event| matches!(event, Event::Ready(_)))] else { panic!() };
    assert_eq!((ready.version.as_str(), ready.model.as_str()), ("2.1.348", "claude-haiku-5-5"));
    assert_eq!((ready.servers[0].name.as_str(), ready.servers[0].tools), ("app", 1));
    let Event::Limits(limits) = &events[place(&events, |event| matches!(event, Event::Limits(_)))] else { panic!() };
    assert_eq!(limits.five_hours.unwrap().percent.round(), 20.0);
    assert_eq!(limits.week.unwrap().percent.round(), 6.0);
    assert!(ends(&events)[0].usage.output > 0);
}

#[test]
fn a_missing_conversation_has_a_cause() {
    let [Step::Refused { cause, text }] = &replay("resume-missing")[..] else { panic!() };
    assert_eq!(cause, "resume_target_not_found");
    assert!(text.starts_with("No conversation found"));
}

#[test]
fn the_recordings_have_no_private_data() {
    for file in fs::read_dir(SESSIONS).unwrap() {
        let text = fs::read_to_string(file.unwrap().path()).unwrap();
        assert!(!text.contains("/home/") && !text.contains("/Users/"));
        for line in text.lines() {
            let message: Value = serde_json::from_str(line).unwrap();
            let account = &message["response"]["response"]["account"];
            if let Some(email) = account["email"].as_str() {
                assert_eq!((email, &account["organization"]), ("dev@example.com", &Value::from("Example")));
            }
        }
    }
}

#[test]
fn a_command_in_the_background_ends_with_its_task_and_a_subagent_with_its_result() {
    let events = events("tasks");
    let calls = starts(&events);
    let (command, agent) = (&calls[0].call, &calls[1].call);
    let away = place(&events, |event| matches!(event, Event::Backgrounded { call } if call == command));
    let end =
        place(&events, |event| matches!(event, Event::TaskEnd { call, state: ToolState::Done, .. } if call == command));
    assert!(away < end);
    assert!(results(&events).iter().any(|end| &end.call == agent && end.state == ToolState::Done));
    assert!(!results(&events).iter().any(|end| &end.call == command));
}
