//! The two programs that Claude Code starts. They know only the socket of the engine and the thread that calls.

use anyhow::{Context as _, Result, bail};
use protocol::{
    RequestId, ThreadId,
    wire::{self, BridgeCall, ClientKind, FromEngine, ToEngine},
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{BufRead as _, Read as _, Write as _},
    path::Path,
    process::ExitCode,
    sync::{Arc, Mutex, PoisonError, mpsc},
    thread,
    time::Duration,
};

/// Less than the limit of Claude Code for a hook.
const HOOK_WAIT: Duration = Duration::from_secs(8);
const REVISION: &str = "2025-06-18";

fn thread_id() -> Result<ThreadId> {
    let id = std::env::var(crate::sessions::THREAD_VARIABLE).context("the variable with the thread is missing")?;
    Ok(id.as_str().into())
}

/// Gives one hook event to the engine and prints the answer. Claude Code continues without the answer of an engine that
/// does not reply.
pub fn hook(folder: &Path) -> ExitCode {
    let mut input = String::new();
    let payload = match std::io::stdin().read_to_string(&mut input).map_err(anyhow::Error::from) {
        Ok(_) => serde_json::from_str::<Value>(&input).map_err(anyhow::Error::from),
        Err(error) => Err(error),
    };
    let event = payload.as_ref().ok().and_then(|p| p["hook_event_name"].as_str()).unwrap_or_default().to_string();
    let (sender, answer) = mpsc::channel();
    let folder = folder.to_path_buf();
    thread::spawn(move || sender.send(payload.and_then(|payload| ask_one(&folder, event, payload))));
    if let Ok(Ok(answer)) = answer.recv_timeout(HOOK_WAIT) {
        print_line(&answer);
    }
    ExitCode::SUCCESS
}

fn ask_one(folder: &Path, event: String, payload: Value) -> Result<Value> {
    let (mut reader, mut writer) = link::connect(folder, ClientKind::Bridge)?;
    let id = RequestId::new();
    let call = BridgeCall::Hook { event, payload };
    wire::write(&mut writer, &ToEngine::Bridge { id: id.clone(), thread: thread_id()?, call })?;
    let mut line = Vec::new();
    while let Some(frame) = wire::read::<FromEngine>(&mut reader, &mut line)? {
        if let FromEngine::BridgeReply { id: answered, result } = frame
            && answered == id
        {
            return Ok(result?);
        }
    }
    bail!("the engine of the app stopped")
}

fn print_line(value: &Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{value}").and_then(|()| out.flush());
}

/// What an answer of the engine becomes in the language of the MCP protocol.
#[derive(Clone, Copy)]
enum Kind {
    List,
    Call,
}

type Waiting = Arc<Mutex<HashMap<RequestId, (Value, Kind)>>>;

/// The MCP server `app`: JSON-RPC on the standard input and output. Many calls can wait at the same time.
pub fn mcp(folder: &Path) -> Result<()> {
    let thread = thread_id()?;
    let (mut reader, mut writer) = link::connect(folder, ClientKind::Bridge)?;
    let waiting = Waiting::default();
    let answers = waiting.clone();
    thread::spawn(move || {
        let mut line = Vec::new();
        while let Ok(Some(frame)) = wire::read::<FromEngine>(&mut reader, &mut line) {
            let FromEngine::BridgeReply { id, result } = frame else { continue };
            let Some((rpc, kind)) = answers.lock().unwrap_or_else(PoisonError::into_inner).remove(&id) else {
                continue;
            };
            let result = result.map(|value| match kind {
                Kind::List => json!({ "tools": value }),
                Kind::Call => value,
            });
            print_line(&match result {
                Ok(result) => json!({ "jsonrpc": "2.0", "id": rpc, "result": result }),
                Err(refusal) => error(&rpc, -32603, &refusal.detail),
            });
        }
        // Without its engine, this session has no window to speak to.
        std::process::exit(1);
    });
    for line in std::io::stdin().lock().lines() {
        let Ok(message) = serde_json::from_str::<Value>(&line?) else { continue };
        let Some(rpc) = message.get("id").filter(|id| !id.is_null()).cloned() else { continue };
        let (call, kind) = match message["method"].as_str().unwrap_or_default() {
            "initialize" => {
                print_line(&json!({ "jsonrpc": "2.0", "id": rpc, "result": hello(&message["params"]) }));
                continue;
            }
            "ping" => {
                print_line(&json!({ "jsonrpc": "2.0", "id": rpc, "result": {} }));
                continue;
            }
            "tools/list" => (BridgeCall::Tools, Kind::List),
            "tools/call" => {
                let name = message["params"]["name"].as_str().unwrap_or_default().to_string();
                let input = message["params"].get("arguments").cloned().unwrap_or_else(|| json!({}));
                // `~1` is the `/` of the key in a JSON pointer.
                let caller = message.pointer("/params/_meta/claudecode~1toolUseId").and_then(Value::as_str);
                let caller = caller.map(str::to_string);
                (BridgeCall::Tool { name, input, caller }, Kind::Call)
            }
            method => {
                print_line(&error(&rpc, -32601, &format!("this server has no method {method}")));
                continue;
            }
        };
        let id = RequestId::new();
        waiting.lock().unwrap_or_else(PoisonError::into_inner).insert(id.clone(), (rpc, kind));
        wire::write(&mut writer, &ToEngine::Bridge { id, thread: thread.clone(), call })?;
    }
    Ok(())
}

fn hello(params: &Value) -> Value {
    json!({
        "protocolVersion": params["protocolVersion"].as_str().unwrap_or(REVISION),
        "capabilities": { "tools": {} },
        "serverInfo": { "name": core_logic::tools::SERVER, "version": env!("CARGO_PKG_VERSION") },
    })
}

fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}
