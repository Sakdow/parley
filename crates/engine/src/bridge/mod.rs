//! The calls of Claude Code to the app: its hooks and the tools of the MCP server `app`. Claude Code starts the bridge
//! program, and the bridge passes each call to the engine through the local socket.

mod client;

pub use client::{hook, mcp};

use crate::{Engine, Shared, blocking, brief, checkpoints, config, failed, forge, hub::ClientId, prompt, works};
use core_logic::{
    Fact, ToolReply,
    tools::{self, AppTool},
};
use prompts::Values;
use protocol::{
    wire::{BridgeCall, FromEngine},
    *,
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

/// Claude Code writes a tool call to its output a few milliseconds before it calls the tool, and the two come by
/// different ways. A call of a tool waits at most this long for its step, so the core knows which subagent calls.
const STEP_WAIT: Duration = Duration::from_secs(1);
const STEP_LOOK: Duration = Duration::from_millis(10);

/// The tool calls that wait for an answer. A question to the user can wait for hours.
#[derive(Default)]
pub struct Calls(Mutex<HashMap<RequestId, ClientId>>);

impl Calls {
    fn open(&self) -> MutexGuard<'_, HashMap<RequestId, ClientId>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn leave(&self, client: ClientId) {
        self.open().retain(|_, owner| *owner != client);
    }

    /// Does nothing if Claude Code is gone.
    pub fn answer(&self, engine: &Shared, call: RequestId, reply: ToolReply) {
        let engine = engine.clone();
        match reply {
            ToolReply::Text(text) => self.close(&engine, &call, text, false),
            ToolReply::Error(text) => self.close(&engine, &call, text, true),
            // The app asks the forge and the tracker, so the other effects do not wait for these two.
            ToolReply::Review { thread, pull } => drop(tokio::spawn(async move {
                let read = brief::read_review(&engine, &thread, &pull).await;
                engine.calls.give(&engine, &call, read);
            })),
            ToolReply::Ticket { thread, key } => drop(tokio::spawn(async move {
                let read = brief::read_ticket(&engine, &thread, key.as_deref()).await;
                engine.calls.give(&engine, &call, read);
            })),
        }
    }

    fn give(&self, engine: &Engine, call: &RequestId, read: Result<String, Refusal>) {
        let is_error = read.is_err();
        self.close(engine, call, read.unwrap_or_else(|refusal| refusal.detail), is_error);
    }

    fn close(&self, engine: &Engine, call: &RequestId, text: String, is_error: bool) {
        let Some(client) = self.open().remove(call) else { return };
        let content = json!({ "content": [{ "type": "text", "text": text }], "isError": is_error });
        engine.hub.send(client, &FromEngine::BridgeReply { id: call.clone(), result: Ok(content) });
    }
}

#[tracing::instrument(name = "bridge", skip_all, fields(thread = %thread))]
pub async fn call(engine: Shared, client: ClientId, id: RequestId, thread: ThreadId, call: BridgeCall) {
    let result = match call {
        BridgeCall::Tools => engine.thread(&thread).map(|thread| json!(tools_of(&engine, &thread))),
        BridgeCall::Hook { event, payload } => run_hook(&engine, &thread, &event, payload).await,
        BridgeCall::Tool { name, input, caller } => {
            engine.calls.open().insert(id.clone(), client);
            // Claude reads the text of an error and corrects its call.
            if let Err(error) = run_tool(&engine, thread, id.clone(), (&name, caller), input).await {
                engine.calls.close(&engine, &id, error, true);
            }
            return;
        }
    };
    engine.hub.send(client, &FromEngine::BridgeReply { id, result });
}

/// The tools with the descriptions that the user changed.
fn tools_of(engine: &Engine, thread: &Thread) -> Vec<Value> {
    let scope = engine.scope(thread);
    let mut tools = tools::list(thread);
    for tool in &mut tools {
        let (name, original) =
            (tool["name"].as_str().unwrap_or_default(), tool["description"].as_str().unwrap_or_default());
        let key = config::tool_key(name);
        match engine.prompts.render_text(&key, original, scope.as_deref(), &Values::default()) {
            Ok(text) => tool["description"] = text.into(),
            // A thread without its tools is worse than a thread with the original text.
            Err(error) => {
                tracing::error!(code = "bridge.tool_text", %error, "The text of a tool is not readable");
                engine.trouble(Some(thread.id.clone()), prompt::refused(&error));
            }
        }
    }
    tools
}

async fn run_tool(
    engine: &Shared,
    thread: ThreadId,
    call: RequestId,
    (name, caller): (&str, Option<String>),
    input: Value,
) -> Result<(), String> {
    let mut tool = AppTool::parse(name, input)?;
    if let AppTool::ProposeRule(rule) = &mut tool {
        let folder = PathBuf::from(&rule.folder);
        rule.covers = blocking(move || context::rule::covered(&folder, &["**".into()]).count).await;
    }
    if let AppTool::AddPoint(point) = &mut tool
        && let Some(pull) = engine.thread(&thread).ok().and_then(|thread| thread.reviewed().cloned())
    {
        let said =
            Anchor { path: point.path.clone(), side: point.side, line: point.line, text: point.line_text.clone() };
        let Anchor { path, line, text, .. } = forge::settle(engine, &pull, said).await?;
        (point.path, point.line, point.line_text) = (path, line, text);
    }
    if let Some(caller) = &caller {
        step_known(engine, caller).await;
    }
    engine.brain.told(Fact::Tool { thread, call, caller, tool }).await.map_err(|refusal| refusal.detail)
}

pub fn folders_as_repos(engine: &Engine, thread: &Thread) -> Vec<Repo> {
    engine.folders(thread).into_iter().map(|(repo, path)| Repo { path, ..repo }).collect()
}

async fn run_hook(engine: &Shared, thread: &ThreadId, event: &str, payload: Value) -> Result<Value, Refusal> {
    match event {
        "InstructionsLoaded" => {
            let hook: context::InstructionsLoaded = serde_json::from_value(payload).map_err(failed)?;
            let known = engine.thread(thread)?;
            engine.loads.loaded(&folders_as_repos(engine, &known), &hook.file_path);
            engine.sessions.loaded(engine, thread, &hook);
            Ok(json!({}))
        }
        "Stop" => stop(engine, thread, &payload).await,
        _ => Ok(json!({})),
    }
}

/// Claude ends a turn that changed files and gave no report, or a step without its result. The hook asks for it one time.
/// While subagents work in the background, the work is not over yet.
async fn stop(engine: &Shared, thread: &ThreadId, payload: &Value) -> Result<Value, Refusal> {
    let asked = payload.get("stop_hook_active").and_then(Value::as_bool).unwrap_or_default();
    let known = engine.thread(thread)?;
    if !asked
        && !agents_work(engine, thread)
        && let Some(reason) = works::owes(engine, &known)?
    {
        return Ok(json!({ "decision": "block", "reason": reason }));
    }
    let offered =
        tools::list(&known).iter().any(|tool| tool.get("name").and_then(Value::as_str) == Some("report_turn"));
    let turn = engine.running_turn(thread).filter(|turn| !asked && offered && turn.report.is_empty());
    let Some(turn) = turn.filter(|_| !agents_work(engine, thread)) else { return Ok(json!({})) };
    if !checkpoints::turn_changed(engine, &turn).await {
        return Ok(json!({}));
    }
    let reason = engine.write(&prompts::TURN_REPORT, engine.scope(&known).as_deref(), &Values::default())?;
    Ok(json!({ "decision": "block", "reason": reason }))
}

fn agents_work(engine: &Engine, thread: &ThreadId) -> bool {
    let state = engine.state();
    let agent = |body: &StepBody| matches!(body, StepBody::Tool(tool) if tool.verb == ToolVerb::Agent && !tool.stopped);
    state.calls.values().any(|step| step.thread == *thread && agent(&step.body))
}

async fn step_known(engine: &Shared, call: &str) {
    let known = || {
        let state = engine.state();
        state.calls.values().any(|step| matches!(&step.body, StepBody::Tool(tool) if tool.call == call))
    };
    let mut waited = Duration::ZERO;
    while !known() && waited < STEP_WAIT {
        tokio::time::sleep(STEP_LOOK).await;
        waited += STEP_LOOK;
    }
}
