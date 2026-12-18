#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use fake_claude::{Fake, Scenario, Turn, run, tool};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Output, Stdio},
};

struct Run {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: BufReader<ChildStdout>,
}

impl Run {
    fn start(fake: &Fake, args: &[&str]) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_fake-claude"))
            .args(["-p", "--include-partial-messages"])
            .args(args)
            .envs(fake.env())
            .current_dir(fake.cwd())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (stdin, stdout) = (child.stdin.take(), child.stdout.take().unwrap());
        Self { child, stdin, lines: BufReader::new(stdout) }
    }

    fn write(&mut self, message: Value) {
        writeln!(self.stdin.as_mut().unwrap(), "{message}").unwrap();
    }

    fn say(&mut self, id: &str, text: &str) {
        self.write(json!({"type": "user", "uuid": id, "message": {"role": "user", "content": text}}));
    }

    fn until(&mut self, found: impl Fn(&Value) -> bool) -> Vec<Value> {
        let mut messages = Vec::new();
        loop {
            let mut line = String::new();
            assert_ne!(self.lines.read_line(&mut line).unwrap(), 0, "the output ended after {messages:#?}");
            messages.push(serde_json::from_str(&line).unwrap());
            if found(messages.last().unwrap()) {
                return messages;
            }
        }
    }

    fn until_result(&mut self) -> Vec<Value> {
        self.until(|message| message["type"] == "result")
    }

    fn end(mut self) -> Option<i32> {
        drop(self.stdin.take());
        self.child.wait().unwrap().code()
    }
}

fn version(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fake-claude")).args(args).output().unwrap()
}

fn tool_result(messages: &[Value]) -> (String, bool) {
    let blocks = messages.iter().filter(|message| message["type"] == "user").map(|m| &m["message"]["content"][0]);
    let block = blocks.into_iter().find(|block| block["type"] == "tool_result").unwrap();
    let text = block["content"].as_str().or_else(|| block["content"][0]["text"].as_str()).unwrap();
    (text.to_owned(), block["is_error"] == true)
}

#[test]
fn the_version_has_the_shape_of_the_program() {
    let output = version(&["--version"]);
    assert_eq!(String::from_utf8(output.stdout).unwrap().trim(), format!("{} (Claude Code)", fake_claude::VERSION));
}

#[test]
fn a_message_without_a_turn_is_repeated() {
    let fake = Fake::new(&Scenario::new());
    let mut run = Run::start(&fake, &["--session-id", "s1"]);
    run.say("m1", "hello world");
    let messages = run.until_result();
    let deltas = messages.iter().filter_map(|m| m["event"]["delta"]["text"].as_str()).collect::<Vec<_>>();
    assert!(deltas.len() > 1);
    assert_eq!(deltas.concat(), "hello world");
    let result = messages.last().unwrap();
    assert_eq!((&result["result"], &result["session_id"]), (&json!("hello world"), &json!("s1")));
    assert_eq!(result["user_message_uuids"], json!(["m1"]));
    assert_eq!(run.end(), Some(0));
    assert_eq!(fake.starts()[0][2..], ["--session-id", "s1"]);
    assert_eq!(fake.received()[0]["message"]["content"], "hello world");
}

#[test]
fn the_hooks_of_the_settings_run_around_a_tool() {
    let scenario = Scenario::new().turn(Turn::new().write_file("a.txt", "one").instructions(
        "/work/CLAUDE.md",
        "nested_traversal",
        Some("/work/a.rs"),
    ));
    let fake = Fake::new(&scenario);
    let record = json!([{"hooks": [{"type": "command", "command": "cat >> hooks.jsonl"}]}]);
    let settings = json!({"hooks": {"PostToolUse": record, "InstructionsLoaded": record, "SessionStart": record,
                                    "Stop": record}});
    let mut run = Run::start(&fake, &["--settings", &settings.to_string()]);
    run.say("m", "go");
    run.until_result();
    assert_eq!(run.end(), Some(0));
    assert_eq!(fs::read_to_string(fake.cwd().join("a.txt")).unwrap(), "one");
    let hooks = fs::read_to_string(fake.cwd().join("hooks.jsonl")).unwrap();
    let hooks: Vec<Value> = hooks.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    let events: Vec<_> = hooks.iter().map(|hook| hook["hook_event_name"].as_str().unwrap()).collect();
    assert_eq!(events, ["SessionStart", "PostToolUse", "InstructionsLoaded", "Stop"]);
    assert_eq!(hooks[1]["tool_name"], "Write");
    assert_eq!(hooks[2]["trigger_file_path"], "/work/a.rs");
}

#[test]
fn a_tool_of_the_app_goes_through_the_server() {
    let server = r#"while read -r line; do
        id=$(printf %s "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
        case "$line" in
            *'"initialize"'*) echo '{"jsonrpc":"2.0","id":'$id',"result":{}}' ;;
            *tools/list*) echo '{"jsonrpc":"2.0","id":'$id',"result":{"tools":[{"name":"show"}]}}' ;;
            *tools/call*) echo '{"jsonrpc":"2.0","id":'$id',"result":{"content":[{"type":"text","text":"'$MARK'"}]}}' ;;
        esac
    done"#;
    let config = json!({"mcpServers": {"app": {"command": "sh", "args": ["-c", server], "env": {"MARK": "shown"}}}});
    let fake = Fake::new(&Scenario::new().turn(Turn::new().mcp("app", "show", json!({"path": "a.rs"}))));
    let mut run = Run::start(&fake, &["--mcp-config", &config.to_string(), "--allowedTools", "mcp__app"]);
    run.say("m", "go");
    let messages = run.until_result();
    let init = messages.iter().find(|message| message["subtype"] == "init").unwrap();
    assert_eq!(init["mcp_servers"][0]["status"], "connected");
    assert!(init["tools"].as_array().unwrap().contains(&json!("mcp__app__show")));
    assert_eq!(tool_result(&messages), ("shown".into(), false));
    assert_eq!(run.end(), Some(0));
}

#[test]
fn an_allowed_command_is_not_asked_twice() {
    let ask = |turn: Turn| turn.ask(run("echo hi"), |t| t.say("ran"), |t| t.say("refused"));
    let fake = Fake::new(&Scenario::new().turn(ask(Turn::new())).turn(ask(Turn::new())));
    let mut run = Run::start(&fake, &[]);
    run.say("m1", "one");
    let request = run.until(|message| message["type"] == "control_request").pop().unwrap();
    let rule = &request["request"]["permission_suggestions"][0];
    let allow = json!({"behavior": "allow", "updatedPermissions": [rule]});
    run.write(json!({"type": "control_response", "response": {
        "subtype": "success", "request_id": request["request_id"], "response": allow}}));
    assert_eq!(run.until_result().last().unwrap()["result"], "ran");
    run.say("m2", "two");
    let second = run.until_result();
    assert!(second.iter().all(|message| message["type"] != "control_request"));
    assert_eq!(second.last().unwrap()["result"], "ran");
}

#[test]
fn the_end_of_the_input_ends_a_turn_that_waits() {
    for turn in [Turn::new().hang(), Turn::new().ask(tool("Read", json!({}), ""), |t| t, |t| t)] {
        let fake = Fake::new(&Scenario::new().turn(turn));
        let mut run = Run::start(&fake, &[]);
        run.say("m", "go");
        run.until(|message| message["subtype"] == "init");
        assert_eq!(run.end(), Some(1), "the turn is stopped");
    }
}

#[test]
fn the_binary_is_found_from_a_test() {
    assert!(fake_claude::bin_path().is_file());
}
