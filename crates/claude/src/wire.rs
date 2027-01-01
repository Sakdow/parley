//! One line of the output of `claude`, read without any state.

use crate::{
    BackgroundTask, Command, Event, MessageState, Permission, Ready, ToolEnd, ToolStart, TurnEnd, describe_tool, limits,
};
use base64::prelude::{BASE64_STANDARD, Engine as _};
use protocol::{Blob, ClaudeModel, Effort, Server, ServerStatus, Timestamp, ToolState, Usage};
use serde_json::Value;
use std::{path::Path, time::Duration};

/// The name of the hook that Claude Code calls between the results of some calls and the next step of Claude.
pub(crate) const BETWEEN: &str = "between";

/// Claude Code gives as a thought what Claude writes to the user before a call. The signature of the thought starts with
/// the kind of its block.
const NARRATION: &[u8] = b"narration";
/// The kind is in the first bytes. A signature has thousands of letters.
const SIGNATURE_HEAD: usize = 80;

/// The error of a message that Claude Code writes when its login does not work.
const NO_LOGIN: &str = "authentication_failed";
/// The error of a message that a limit refused, of the plan or of the API.
const NO_ROOM: &str = "rate_limit";

/// What a line says. A line that the app does not need gives nothing.
#[derive(Debug, Clone, PartialEq)]
pub enum Wire {
    /// Complete as it is.
    Event(Event),
    /// The start of a turn. Claude Code repeats what the session can use each time.
    Turn { ready: Box<Ready>, messages: Vec<String> },
    /// A permission. `agent` is the task of the subagent that asks.
    Ask { permission: Box<Permission>, agent: Option<String> },
    /// The call that started a subagent or a command in the background.
    Task { task: String, call: String },
    /// The answer to a request of the app. The error is a sentence.
    Reply { id: String, result: Result<Value, String> },
    /// Claude has the results of its calls, and waits for the app before it goes on. `agent` is the subagent that calls.
    Between { id: String, agent: Option<String> },
    /// A request that this crate does not handle.
    Request { id: String, kind: String, json: Value },
    /// The tokens that the last call of the main conversation sent.
    Context { tokens: u32 },
    /// The process stops before the first turn.
    Refused { cause: String, text: String },
    /// Claude Code has no login that works. Its text gives a command for a terminal.
    SignedOut { text: String },
    /// A limit refused the message. The end of the turn has the same text.
    Limited,
    /// A message of Claude in the main conversation. The conversation can start again from its `uuid`.
    Said { uuid: String },
    /// A hook starts, or it ends. `event` is the event of the hook, such as `Stop`.
    Hook { id: String, event: String, open: bool },
}

/// Never fails. A line that is not JSON, or a message that is not known, gives `Event::Unknown`.
pub fn decode(line: &str, cwd: &Path) -> Vec<Wire> {
    if line.trim().is_empty() {
        return Vec::new();
    }
    let Ok(message) = serde_json::from_str::<Value>(line) else {
        return vec![unknown("text", Value::String(line.to_owned()))];
    };
    let parent = string(&message, "parent_tool_use_id");
    match message["type"].as_str().unwrap_or_default() {
        "stream_event" => partial(&message["event"], parent),
        "assistant" if parent.is_none() && string(&message, "error").as_deref() == Some(NO_LOGIN) => {
            let text = message.pointer("/message/content").map(Value::to_string).unwrap_or_default();
            vec![Wire::SignedOut { text }]
        }
        "assistant" if parent.is_none() && string(&message, "error").as_deref() == Some(NO_ROOM) => {
            vec![Wire::Limited]
        }
        "assistant" => {
            let said = string(&message, "uuid").filter(|_| parent.is_none()).map(|uuid| Wire::Said { uuid });
            let mut found = blocks(&message, parent, cwd);
            found.extend(said);
            found
        }
        "user" if message.get("isReplay").and_then(Value::as_bool) == Some(true) => replay(&message, parent.as_deref()),
        "user" => results(&message, parent),
        "result" => vec![result(&message)],
        "system" => system(message),
        "control_request" => request(message, cwd),
        "control_response" => reply(&message["response"]).into_iter().collect(),
        "control_cancel_request" => {
            vec![Wire::Event(Event::PermissionGone { id: text(&message, "request_id") })]
        }
        "rate_limit_event" => {
            vec![Wire::Event(Event::Limits(limits::from_event(&message["rate_limit_info"], Timestamp::now())))]
        }
        "command_lifecycle" => lifecycle(&message),
        "keep_alive" | "tool_progress" | "tool_use_summary" | "prompt_suggestion" | "conversation_reset"
        | "active_goal" => Vec::new(),
        "auth_status" => match string(&message, "error") {
            Some(error) => vec![notice("auth_status", error)],
            None => Vec::new(),
        },
        kind => vec![unknown(kind, message.clone())],
    }
}

fn partial(event: &Value, parent: Option<String>) -> Vec<Wire> {
    let one = |event| vec![Wire::Event(event)];
    match event["type"].as_str().unwrap_or_default() {
        "content_block_delta" => match event["delta"]["text"].as_str() {
            Some(text) if event["delta"]["type"] == "text_delta" && !text.is_empty() => {
                one(Event::TextDelta { text: text.to_owned(), parent })
            }
            _ => Vec::new(),
        },
        "content_block_start" => {
            let block = &event["content_block"];
            match block["type"].as_str().unwrap_or_default() {
                "thinking" | "redacted_thinking" => one(Event::ThinkingStart { parent }),
                "tool_use" => one(Event::ToolDraft { call: text(block, "id"), name: text(block, "name"), parent }),
                _ => Vec::new(),
            }
        }
        "message_start" if parent.is_none() => {
            let usage = &event["message"]["usage"];
            let keys = ["input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens"];
            let tokens = keys.iter().filter_map(|key| usage[*key].as_u64()).sum::<u64>();
            if tokens == 0 { Vec::new() } else { vec![Wire::Context { tokens: tokens.min(u32::MAX.into()) as u32 }] }
        }
        _ => Vec::new(),
    }
}

/// A thought that is a text for the user.
fn is_said(message: &Value, at: usize, block: &Value) -> bool {
    let listed = message.get("narration_block_indexes").and_then(Value::as_array);
    let is_listed = listed.is_some_and(|all| all.iter().any(|one| one.as_u64() == Some(at as u64)));
    let signature = block.get("signature").and_then(Value::as_str).unwrap_or_default();
    // Base64 reads its letters by four.
    let head = signature.get(..signature.len().min(SIGNATURE_HEAD) / 4 * 4).unwrap_or_default();
    let head = BASE64_STANDARD.decode(head).unwrap_or_default();
    is_listed || head.windows(NARRATION.len()).any(|part| part == NARRATION)
}

fn blocks(message: &Value, parent: Option<String>, cwd: &Path) -> Vec<Wire> {
    let mut found = Vec::new();
    for (at, block) in message["message"]["content"].as_array().into_iter().flatten().enumerate() {
        let parent = parent.clone();
        let event = match block["type"].as_str().unwrap_or_default() {
            "text" => Event::Text { text: text(block, "text"), parent },
            "thinking" if is_said(message, at, block) => {
                Event::Text { text: text(block, "thinking").trim().to_owned(), parent }
            }
            "thinking" => Event::Thinking { text: text(block, "thinking").trim().to_owned(), parent },
            "redacted_thinking" => continue,
            "tool_use" | "server_tool_use" | "mcp_tool_use" => {
                let name = text(block, "name");
                let (verb, target) = describe_tool(&name, &block["input"], cwd);
                let (call, input) = (text(block, "id"), block["input"].clone());
                Event::ToolStart(Box::new(ToolStart { call, name, verb, target, input, parent }))
            }
            kind if kind.ends_with("_tool_result") => {
                let (output, images) = output(&block["content"]);
                Event::ToolEnd(ToolEnd {
                    call: text(block, "tool_use_id"),
                    output,
                    images,
                    state: if block["is_error"] == true { ToolState::Failed } else { ToolState::Done },
                    parent,
                })
            }
            kind => Event::Unknown { kind: format!("assistant.{kind}"), json: block.clone() },
        };
        let empty = matches!(&event, Event::Text { text, .. } | Event::Thinking { text, .. } if text.is_empty());
        if !empty {
            found.push(Wire::Event(event));
        }
    }
    found
}

/// A message of the user in the output is the result of a tool, or a copy of what the app already has.
/// A message of the user that Claude Code writes back. Only a message that a person typed elsewhere counts: the app knows
/// its own, and Claude Code marks its own notes as synthetic or gives them another origin.
fn replay(message: &Value, parent: Option<&str>) -> Vec<Wire> {
    let typed = message.pointer("/origin/kind").and_then(Value::as_str).is_none_or(|kind| kind == "human");
    let id = string(message, "uuid").filter(|_| typed && parent.is_none() && message["isSynthetic"] != true);
    let Some(id) = id else { return Vec::new() };
    let content = message.pointer("/message/content").unwrap_or(&Value::Null);
    let text = match content.as_array() {
        Some(blocks) => {
            let texts =
                blocks.iter().filter(|block| block["type"] == "text").filter_map(|block| block["text"].as_str());
            texts.collect::<Vec<_>>().join("\n")
        }
        None => content.as_str().unwrap_or_default().to_owned(),
    };
    if text.trim().is_empty() {
        return Vec::new();
    }
    vec![Wire::Event(Event::Prompted { id, text })]
}

fn results(message: &Value, parent: Option<String>) -> Vec<Wire> {
    let blocks: Vec<&Value> =
        message["message"]["content"].as_array().into_iter().flatten().filter(|b| b["type"] == "tool_result").collect();
    // `tool_use_result` describes the message, so it only tells about a message with one result.
    let launch = blocks.len() == 1 && launched(&message["tool_use_result"]);
    blocks
        .into_iter()
        .map(|block| {
            let call = text(block, "tool_use_id");
            if launch && block["is_error"] != true {
                return Wire::Event(Event::Backgrounded { call });
            }
            let notes = message["tool_result_meta"].as_array().into_iter().flatten();
            let note = notes.into_iter().find(|note| note["id"] == call.as_str()).unwrap_or(&Value::Null);
            let refused = note["non_execution_kind"].is_string() && note["call_ended"] != "stopped_during_run";
            let state = match block["is_error"] == true {
                true if refused => ToolState::Refused,
                true => ToolState::Failed,
                false => ToolState::Done,
            };
            let (output, images) = output(&block["content"]);
            Wire::Event(Event::ToolEnd(ToolEnd { call, output, images, state, parent: parent.clone() }))
        })
        .collect()
}

/// The result of a command or a subagent that Claude Code runs in the background. It comes at once, and
/// a task notification ends the call later.
/// A subagent that runs in the background. A message to a subagent that stopped runs it again in the background.
fn launched(result: &Value) -> bool {
    let resumed = result.get("resumedAgentId").is_some_and(Value::is_string);
    result["backgroundTaskId"].is_string()
        || result["status"] == "async_launched"
        || result["isAsync"] == true
        || resumed
}

/// The text and the images. A block that is neither leaves its kind in the text.
fn output(content: &Value) -> (String, Vec<Vec<u8>>) {
    let Some(blocks) = content.as_array() else {
        return (content.as_str().map(str::to_owned).unwrap_or_default(), Vec::new());
    };
    let (mut texts, mut images) = (Vec::new(), Vec::new());
    for block in blocks {
        match block["type"].as_str().unwrap_or_default() {
            "text" => texts.push(text(block, "text")),
            "tool_reference" => texts.push(text(block, "tool_name")),
            "image" => match image(&block["source"]) {
                Some(image) => images.push(image),
                None => texts.push(Blob::LOST_IMAGE.to_owned()),
            },
            kind => texts.push(format!("[{kind}]")),
        }
    }
    (texts.join("\n"), images)
}

/// `None` for an image that has only an address: the app loads nothing from the network.
fn image(source: &Value) -> Option<Vec<u8>> {
    BASE64_STANDARD.decode(source["data"].as_str()?).ok().filter(|bytes| !bytes.is_empty())
}

fn result(message: &Value) -> Wire {
    let errors = || {
        let list = message["errors"].as_array().into_iter().flatten().filter_map(Value::as_str);
        list.collect::<Vec<_>>().join("\n")
    };
    if let Some(cause) = string(message, "startup_failure_reason") {
        return Wire::Refused { cause, text: errors() };
    }
    let interrupted = message["terminal_reason"].as_str().is_some_and(|reason| reason.starts_with("aborted"));
    let error = (message["is_error"] == true && !interrupted).then(|| {
        let reasons = [text(message, "result"), errors(), text(message, "terminal_reason"), text(message, "subtype")];
        reasons.iter().map(|reason| reason.trim()).find(|reason| !reason.is_empty()).map(cause).unwrap_or_default()
    });
    let tokens = |key: &str| message["usage"][key].as_u64().unwrap_or_default();
    Wire::Event(Event::TurnEnd(Box::new(TurnEnd {
        usage: Usage {
            input: tokens("input_tokens"),
            output: tokens("output_tokens"),
            cache_read: tokens("cache_read_input_tokens"),
            cache_write: tokens("cache_creation_input_tokens"),
        },
        error,
        interrupted,
        duration: Duration::from_millis(message["duration_ms"].as_u64().unwrap_or_default()),
        messages: strings(message, "user_message_uuids"),
        alone: message["origin"]["kind"].as_str().is_some_and(|kind| kind != "human"),
        reply: None,
    })))
}

/// The reason of an error without the facts that Claude Code gives to its developers about its own crash. The log keeps
/// them.
fn cause(reason: &str) -> String {
    const CRASH: &str = "[session_crash]";
    let is_crash = |line: &&str| line.trim_start().starts_with(CRASH);
    let Some(facts) = reason.lines().find(is_crash) else { return reason.to_owned() };
    tracing::warn!(facts, "Claude Code stopped by itself");
    let words = reason.lines().filter(|line| !is_crash(line)).collect::<Vec<_>>().join("\n");
    match facts.split_whitespace().find_map(|fact| fact.strip_prefix("error_name=")) {
        _ if !words.trim().is_empty() => words.trim().to_owned(),
        Some(name) if name != "none" => format!("Claude Code stopped by itself ({name})"),
        _ => "Claude Code stopped by itself".to_owned(),
    }
}

fn system(message: Value) -> Vec<Wire> {
    let one = |event| vec![Wire::Event(event)];
    let kind = text(&message, "subtype");
    match kind.as_str() {
        "init" => {
            vec![Wire::Turn { ready: Box::new(ready(&message)), messages: strings(&message, "user_message_uuids") }]
        }
        "bridge_state" => {
            one(Event::Bridge { state: text(&message, "state"), detail: string(&message, "failure_kind") })
        }
        "task_started" => match (string(&message, "task_id"), string(&message, "tool_use_id")) {
            (Some(task), Some(call)) => vec![Wire::Task { task, call }],
            _ => Vec::new(),
        },
        "task_notification" => match string(&message, "tool_use_id") {
            Some(call) => {
                let state = match message["status"].as_str() {
                    Some("completed") => ToolState::Done,
                    _ => ToolState::Failed,
                };
                one(Event::TaskEnd { call, state, summary: text(&message, "summary") })
            }
            None => Vec::new(),
        },
        "background_tasks_changed" => {
            let tasks = message["tasks"].as_array().into_iter().flatten().filter(|task| task["ambient"] != true);
            let task = |task: &Value| BackgroundTask {
                id: text(task, "task_id"),
                kind: text(task, "task_type"),
                text: text(task, "description"),
                call: None,
            };
            one(Event::Background { tasks: tasks.map(task).collect() })
        }
        "api_retry" => {
            let number = |key: &str| message[key].as_u64().unwrap_or_default();
            let cause = message["error_status"].as_u64().map_or_else(|| text(&message, "error"), |s| s.to_string());
            let seconds = number("retry_delay_ms").div_ceil(1000);
            let (attempt, most) = (number("attempt"), number("max_retries"));
            vec![notice(&kind, format!("Error {cause}. Attempt {attempt} of {most} in {seconds} s."))]
        }
        "compact_boundary" => {
            let tokens = |key: &str| message["compact_metadata"][key].as_u64();
            let before = tokens("pre_tokens").unwrap_or_default();
            let text = match tokens("post_tokens") {
                Some(after) => format!("Context compacted from {before} to {after} tokens."),
                None => format!("Context of {before} tokens compacted."),
            };
            vec![notice(&kind, text)]
        }
        "informational" | "local_command_output" => vec![notice(&kind, text(&message, "content"))],
        "notification" => vec![notice(&kind, text(&message, "text"))],
        "status" if message["compact_error"].is_string() => vec![notice(&kind, text(&message, "compact_error"))],
        "session_writes_lost" => {
            vec![notice(&kind, "Claude Code could not save the conversation. The disk is full.".into())]
        }
        "model_refusal_fallback" | "model_refusal_no_fallback" => {
            vec![notice(&kind, text(&message, "content"))]
        }
        "hook_started" => hook(&message, true),
        "hook_response" => {
            if message["outcome"] == "error" {
                let (hook, code) = (text(&message, "hook_name"), message["exit_code"].as_i64());
                tracing::warn!(hook, code, "a hook failed");
            }
            hook(&message, false)
        }
        "status"
        | "hook_progress"
        | "thinking_tokens"
        | "task_progress"
        | "task_updated"
        | "permission_denied"
        | "permission_check_status"
        | "session_state_changed"
        | "commands_changed"
        | "files_persisted"
        | "plugin_install"
        | "memory_recall"
        | "mirror_error"
        | "elicitation_complete"
        | "worker_shutting_down"
        | "control_request_progress"
        | "session_metadata"
        | "vcs_state_changed" => Vec::new(),
        _ => vec![unknown(&format!("system.{kind}"), message)],
    }
}

fn ready(message: &Value) -> Ready {
    let tools = strings(message, "tools");
    let server = |server: &Value| {
        let name = text(server, "name");
        let prefix = format!("mcp__{}__", tool_name(&name));
        Server {
            status: server_status(server),
            tools: tools.iter().filter(|tool| tool.starts_with(&prefix)).count() as u32,
            calls: 0,
            on: true,
            name,
        }
    };
    Ready {
        session: text(message, "session_id"),
        model: text(message, "model"),
        version: text(message, "claude_code_version"),
        mode: text(message, "permissionMode"),
        servers: message["mcp_servers"].as_array().into_iter().flatten().map(server).collect(),
        skills: strings(message, "skills"),
        commands: strings(message, "slash_commands"),
        tools,
    }
}

/// A server name as it stands in the name of its tools.
fn tool_name(server: &str) -> String {
    server.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect()
}

fn server_status(server: &Value) -> ServerStatus {
    match server["status"].as_str().unwrap_or_default() {
        "connected" => ServerStatus::Connected,
        "pending" => ServerStatus::Pending,
        "needs-auth" => ServerStatus::NeedsAuth,
        "failed" => ServerStatus::Failed { reason: text(server, "error") },
        _ => ServerStatus::Unknown,
    }
}

fn request(mut message: Value, cwd: &Path) -> Vec<Wire> {
    let id = text(&message, "request_id");
    let body = message["request"].take();
    let kind = text(&body, "subtype");
    if kind == "hook_callback" && body.get("callback_id").is_some_and(|callback| callback == BETWEEN) {
        return vec![Wire::Between { id, agent: body.get("input").and_then(|input| string(input, "agent_id")) }];
    }
    if kind != "can_use_tool" {
        return vec![Wire::Request { id, kind, json: body }];
    }
    let tool = text(&body, "tool_name");
    let (verb, target) = describe_tool(&tool, &body["input"], cwd);
    let suggestions = body["permission_suggestions"].as_array().into_iter().flatten();
    let rule = suggestions.into_iter().find(|s| s["type"] == "addRules" && s["behavior"] == "allow");
    let permission = Permission {
        id,
        call: text(&body, "tool_use_id"),
        verb,
        target,
        input: body["input"].clone(),
        rule: rule.filter(|_| body["suppress_always_allow_rule"] != true).cloned(),
        reason: string(&body, "decision_reason").map(|reason| plain(&reason)).filter(|reason| !reason.is_empty()),
        interactive: body["requires_user_interaction"] == true,
        parent: None,
        tool,
    };
    vec![Wire::Ask { permission: Box::new(permission), agent: string(&body, "agent_id") }]
}

/// A reason can carry terminal colors.
fn plain(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            chars.by_ref().find(char::is_ascii_alphabetic);
        } else if !c.is_control() || c == '\n' {
            clean.push(c);
        }
    }
    clean.trim().to_owned()
}

fn reply(response: &Value) -> Option<Wire> {
    let id = string(response, "request_id")?;
    let result = match response["subtype"].as_str() {
        Some("success") => Ok(response["response"].clone()),
        _ => Err(text(response, "error")),
    };
    Some(Wire::Reply { id, result })
}

fn lifecycle(message: &Value) -> Vec<Wire> {
    let state = match message["state"].as_str().unwrap_or_default() {
        "queued" => MessageState::Queued,
        "started" => MessageState::Taken { after: None },
        "completed" => MessageState::Done,
        "cancelled" => MessageState::Cancelled,
        _ => return Vec::new(),
    };
    vec![Wire::Event(Event::Message { id: text(message, "command_uuid"), state })]
}

/// The answer to `initialize`. It also has the account of the user, which stays out.
pub(crate) fn started(reply: &Value) -> Event {
    let commands = reply["commands"].as_array().into_iter().flatten();
    let models = reply["models"].as_array().into_iter().flatten();
    Event::Started {
        version: text(reply, "claude_code_version"),
        commands: commands
            .map(|c| Command { name: text(c, "name"), text: text(c, "description"), hint: text(c, "argumentHint") })
            .collect(),
        models: models.filter(|m| m.get("value").and_then(Value::as_str) != Some(DEFAULT_MODEL)).map(model).collect(),
    }
}

/// The value of the model that Claude Code takes without a choice. The app offers its own choice for it.
const DEFAULT_MODEL: &str = "default";

fn model(model: &Value) -> ClaudeModel {
    let levels = model.get("supportedEffortLevels").and_then(Value::as_array).into_iter().flatten();
    let effort = |level: &str| Effort::ALL.into_iter().find(|effort| effort.flag() == level);
    ClaudeModel {
        value: text(model, "value"),
        name: text(model, "displayName"),
        text: text(model, "description"),
        resolved: text(model, "resolvedModel"),
        older: model.get("overflow").and_then(Value::as_bool).unwrap_or(false),
        efforts: levels.filter_map(Value::as_str).filter_map(effort).collect(),
    }
}

fn notice(kind: &str, text: String) -> Wire {
    Wire::Event(Event::Notice { kind: kind.to_owned(), text })
}

fn unknown(kind: &str, json: Value) -> Wire {
    Wire::Event(Event::Unknown { kind: kind.to_owned(), json })
}

fn hook(message: &Value, open: bool) -> Vec<Wire> {
    let event = text(message, "hook_event");
    string(message, "hook_id").map(|id| Wire::Hook { id, event, open }).into_iter().collect()
}

fn string(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn text(value: &Value, key: &str) -> String {
    string(value, key).unwrap_or_default()
}

fn strings(value: &Value, key: &str) -> Vec<String> {
    let list = value.get(key).and_then(Value::as_array).into_iter().flatten();
    list.filter_map(Value::as_str).map(str::to_owned).collect()
}

#[cfg(test)]
mod tests;
