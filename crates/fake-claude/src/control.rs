//! The input. A request gets its answer at once, even during a turn.

use crate::{
    VERSION,
    world::{Message, WEEK_RESET, World},
};
use serde_json::{Value, json};
use std::{io::BufRead, sync::PoisonError, thread, time::Duration};

/// A stubborn program must not stay after a failed test.
const STUBBORN_LIFE: Duration = Duration::from_secs(60);

pub(crate) fn read(world: &World) {
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
        world.log(&message);
        match message["type"].as_str().unwrap_or_default() {
            "control_request" => request(world, &message),
            "control_response" => {
                let response = &message["response"];
                let id = response["request_id"].as_str().unwrap_or_default().to_owned();
                world.change(|state| state.answers.insert(id, response.clone()));
            }
            "user" => {
                let id = message["uuid"].as_str().map(str::to_owned);
                world.lifecycle(&id, "queued");
                replay(world, &message["message"], id.as_deref(), None);
                let text = text(&message["message"]["content"]);
                world.change(|state| state.messages.push_back(Message { id, text }));
            }
            _ => {}
        }
    }
    if world.stubborn {
        thread::sleep(STUBBORN_LIFE);
        std::process::exit(1);
    }
    world.change(|state| state.closed = true);
}

fn replay(world: &World, message: &Value, id: Option<&str>, origin: Option<Value>) {
    if world.options.replay {
        let mut line = json!({"type": "user", "message": message, "uuid": id, "session_id": world.session,
            "parent_tool_use_id": null, "isReplay": true});
        if let Some(origin) = origin {
            line["origin"] = origin;
        }
        world.send(&line);
    }
}

/// The user writes in the Claude app. The message comes as a replay with an id that the app never sent.
fn phone(world: &World) {
    let Some(text) = world.phone.clone() else { return };
    let id = world.uuid();
    let message = json!({"role": "user", "content": [{"type": "text", "text": text}]});
    replay(world, &message, Some(&id), Some(json!({"kind": "human"})));
    world.change(|state| state.messages.push_back(Message { id: Some(id), text }));
}

fn text(content: &Value) -> String {
    match content.as_array() {
        Some(blocks) => blocks.iter().filter_map(|block| block["text"].as_str()).collect::<Vec<_>>().join("\n"),
        None => content.as_str().unwrap_or_default().to_owned(),
    }
}

fn request(world: &World, message: &Value) {
    let (id, body) = (&message["request_id"], &message["request"]);
    let kind = body["subtype"].as_str().unwrap_or_default();
    if kind == "interrupt" {
        if !world.stubborn {
            interrupt(world, id, body["cancel_queued"] == true);
        }
        return;
    }
    let mut response = json!({"subtype": "success", "request_id": id});
    match answer(world, kind, body) {
        Some(Value::Null) => {}
        Some(answer) => response["response"] = answer,
        None => {
            response["subtype"] = "error".into();
            response["error"] = format!("Unsupported control request subtype: {kind}").into();
            response["error_code"] = "unsupported_request".into();
        }
    }
    world.send(&json!({"type": "control_response", "response": response}));
    if kind == "remote_control" && body["enabled"] == true {
        world.emit(json!({"type": "system", "subtype": "bridge_state", "state": "connected", "bridge_epoch": 1}));
        phone(world);
    }
}

fn interrupt(world: &World, id: &Value, cancel: bool) {
    let messages: Vec<Message> = match cancel {
        true => world.change(|state| state.messages.drain(..).collect()),
        false => world.state().messages.iter().cloned().collect(),
    };
    let ids: Vec<_> = messages.iter().filter_map(|message| message.id.as_deref()).collect();
    let answer = if cancel {
        messages.iter().for_each(|message| world.lifecycle(&message.id, "cancelled"));
        json!({"still_queued": [], "cancelled": ids})
    } else {
        json!({"still_queued": ids})
    };
    let response = json!({"subtype": "success", "request_id": id, "response": answer});
    world.send(&json!({"type": "control_response", "response": response}));
    world.change(|state| state.stops += 1);
}

fn hello(world: &World) -> Value {
    json!({
        "commands": [
            {"name": "compact", "description": "Summarize the conversation", "argumentHint": "<instructions>"},
            {"name": "code-review", "description": "Review the changes", "argumentHint": ""},
        ],
        "models": [
            {"value": "default", "resolvedModel": "fake-big-2", "displayName": "Default", "description": "The usual model"},
            {"value": "big", "resolvedModel": "fake-big-2", "displayName": "Big 2", "description": "The usual model",
                "supportedEffortLevels": ["low", "medium", "high", "xhigh", "max"]},
            {"value": "small", "resolvedModel": "fake-small-2", "displayName": "Small 2",
                "description": "The fastest model", "supportedEffortLevels": ["low", "medium", "high"]},
            {"value": "fake-small-1", "resolvedModel": "fake-small-1", "displayName": "Small 1",
                "description": "The fastest model", "overflow": true},
        ],
        "agents": [], "output_style": "default", "account": {}, "pid": std::process::id(),
        "claude_code_version": VERSION, "current_permission_mode": world.state().mode,
    })
}

/// `None` for a request that the program does not know. `Null` for an answer without content.
fn answer(world: &World, kind: &str, body: &Value) -> Option<Value> {
    Some(match kind {
        "initialize" => {
            let between = body.pointer("/hooks/PostToolBatch/0/hookCallbackIds/0").and_then(Value::as_str);
            world.change(|state| state.between = between.map(str::to_owned));
            hello(world)
        }
        "set_permission_mode" => {
            let mode = body["mode"].as_str().unwrap_or("default").to_owned();
            world.change(|state| state.mode = mode.clone());
            world.emit(json!({"type": "system", "subtype": "status", "status": null, "permissionMode": mode}));
            json!({"mode": mode})
        }
        "stop_task" => {
            let task = body["task_id"].as_str().unwrap_or_default().to_owned();
            let row = world.change(|state| {
                let at = state.tasks.iter().position(|row| row["task_id"] == task.as_str())?;
                state.stopped_tasks.insert(task.clone());
                Some(state.tasks.remove(at))
            })?;
            world.emit(json!({"type": "system", "subtype": "task_notification", "task_id": task, "status": "stopped",
                "tool_use_id": row["tool_use_id"], "summary": "Stopped by the user."}));
            world.show_tasks();
            Value::Null
        }
        "remote_control" if body["enabled"] == true => json!({
            "session_url": format!("https://claude.ai/code/{}", world.session),
            "bridge_session_id": world.session, "bridge_epoch": 1,
        }),
        "remote_control" | "rename_session" => Value::Null,
        "set_model" => {
            let model = body["model"].as_str().unwrap_or(&world.options.model).to_owned();
            world.change(|state| state.model = model.clone());
            json!({"model": model})
        }
        "mcp_toggle" => {
            let name = body["serverName"].as_str().unwrap_or_default().to_owned();
            world.change(|state| match body["enabled"] == true {
                true => state.servers_off.remove(&name),
                false => state.servers_off.insert(name),
            });
            Value::Null
        }
        "get_usage" => {
            let (five_hours, resets, week, credits) = {
                let state = world.state();
                let (percent, resets) = state.first_limit();
                (percent, resets, state.limits[1], state.credits)
            };
            let window = |percent: f64, resets: i64| {
                let resets = jiff::Timestamp::from_second(resets).unwrap_or_default().to_string();
                json!({"utilization": percent, "resets_at": resets})
            };
            let credits = credits.map_or(json!({"is_enabled": false}), |[used, max]| {
                json!({"is_enabled": true, "used_credits": used, "monthly_limit": max, "currency": "EUR",
                       "decimal_places": 2, "utilization": used as f64 / max as f64 * 100.})
            });
            json!({
                "rate_limits_available": true,
                "rate_limits": {
                    "five_hour": window(five_hours, resets),
                    "seven_day": window(week, WEEK_RESET),
                    "model_scoped": [], "extra_usage": credits,
                },
                "behaviors": {"week": {"behaviors": [{"key": "long_context", "pct": 40}], "recommendations": [
                    {"key": "long_context", "pct": 40, "title": "Start a new session for a new subject"}]}},
            })
        }
        "get_context_usage" => {
            let used = world.state().tokens;
            let servers = world.servers.lock().unwrap_or_else(PoisonError::into_inner);
            let tools = servers.iter().flat_map(|server| {
                server.tools.iter().map(|tool| {
                    let name = format!("mcp__{}__{tool}", server.name);
                    json!({"name": name, "serverName": server.name, "tokens": 100, "isLoaded": true})
                })
            });
            json!({
                "categories": [
                    {"id": "system_prompt", "name": "System prompt", "tokens": 18_000, "kind": "used"},
                    {"id": "messages", "name": "Messages", "tokens": used - 18_000, "kind": "used"},
                    {"id": "free_space", "name": "Free space", "tokens": 200_000 - used.min(200_000), "kind": "free"},
                ],
                "totalTokens": used, "maxTokens": 200_000, "percentage": used / 2_000,
                "mcpTools": tools.collect::<Vec<_>>(),
            })
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options::Options;

    #[test]
    fn the_text_of_a_message_with_an_image() {
        assert_eq!(text(&json!("hi")), "hi");
        assert_eq!(text(&json!([{"type": "text", "text": "hi"}, {"type": "image", "source": {}}])), "hi");
    }

    #[test]
    fn a_request_changes_the_session() {
        let world = World::new(Options { model: "first".into(), ..Options::default() }, false);
        assert_eq!(answer(&world, "set_model", &json!({"model": "small"})).unwrap()["model"], "small");
        assert_eq!(answer(&world, "set_model", &json!({"model": null})).unwrap()["model"], "first");
        answer(&world, "mcp_toggle", &json!({"serverName": "app", "enabled": false}));
        assert!(world.state().servers_off.contains("app"));
        assert_eq!(answer(&world, "other", &Value::Null), None);
    }
}
