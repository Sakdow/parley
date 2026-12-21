//! A client for the stdio servers of `--mcp-config`.

use serde_json::{Map, Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{Receiver, channel},
    thread,
    time::Duration,
};

const WAIT: Duration = Duration::from_secs(10);

pub(crate) struct Server {
    pub name: String,
    pub tools: Vec<String>,
    /// The answer to `tools/list`, with the descriptions.
    pub listed: Value,
    /// `None` if the server did not start or did not answer.
    link: Option<Link>,
}

struct Link {
    child: Child,
    stdin: ChildStdin,
    answers: Receiver<Value>,
    last: u64,
}

impl Server {
    pub fn start(name: &str, config: &Value) -> Self {
        let mut server =
            Self { name: name.to_owned(), tools: Vec::new(), listed: Value::Null, link: Link::open(config) };
        let listed = server.link.as_mut().and_then(Link::greet);
        match listed {
            Some(listed) => {
                let names = listed.as_array().into_iter().flatten().filter_map(|tool| tool["name"].as_str());
                server.tools = names.map(str::to_owned).collect();
                server.listed = listed;
            }
            None => server.link = None,
        }
        server
    }

    pub fn status(&self) -> &'static str {
        if self.link.is_some() { "connected" } else { "failed" }
    }

    /// The result of the call, or what went wrong. Claude Code gives the id of the `tool_use` in `_meta`.
    pub fn call(&mut self, tool: &str, input: &Value, id: &str) -> Result<Value, String> {
        let link = self.link.as_mut().ok_or_else(|| format!("The server {} is not connected", self.name))?;
        let meta = json!({"claudecode/toolUseId": id});
        let answer = link.ask("tools/call", json!({"name": tool, "arguments": input, "_meta": meta}));
        let answer = answer.ok_or_else(|| format!("The server {} did not answer", self.name))?;
        match answer.get("result") {
            Some(result) if result["isError"] == true => Err(text(&result["content"])),
            Some(result) => Ok(result["content"].clone()),
            None => Err(answer["error"]["message"].as_str().unwrap_or("unknown error").to_owned()),
        }
    }
}

impl Link {
    fn open(config: &Value) -> Option<Self> {
        let args = config["args"].as_array().into_iter().flatten().filter_map(Value::as_str);
        let env = config["env"].as_object().cloned().unwrap_or_else(Map::new);
        let mut child = Command::new(config["command"].as_str()?)
            .args(args)
            .envs(env.iter().filter_map(|(name, value)| Some((name, value.as_str()?))))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let (stdin, stdout) = (child.stdin.take()?, child.stdout.take()?);
        let (sender, answers) = channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Ok(message) = serde_json::from_str::<Value>(&line)
                    && sender.send(message).is_err()
                {
                    return;
                }
            }
        });
        Some(Self { child, stdin, answers, last: 0 })
    }

    fn greet(&mut self) -> Option<Value> {
        let client = json!({"name": "fake-claude", "version": crate::VERSION});
        self.ask("initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": client}))?;
        self.write(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))?;
        let mut listed = self.ask("tools/list", json!({}))?;
        Some(listed["result"]["tools"].take()).filter(Value::is_array)
    }

    fn ask(&mut self, method: &str, params: Value) -> Option<Value> {
        self.last += 1;
        let id = self.last;
        self.write(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        loop {
            let answer = self.answers.recv_timeout(WAIT).ok()?;
            if answer["id"] == id && answer.get("method").is_none() {
                return Some(answer);
            }
        }
    }

    fn write(&mut self, message: &Value) -> Option<()> {
        writeln!(self.stdin, "{message}").and_then(|()| self.stdin.flush()).ok()
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn text(content: &Value) -> String {
    let blocks = content.as_array().into_iter().flatten().filter_map(|block| block["text"].as_str());
    blocks.collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_that_does_not_start_is_failed() {
        let mut server = Server::start("app", &json!({"command": "/nowhere/server"}));
        assert_eq!(server.status(), "failed");
        assert!(server.call("show", &json!({}), "toolu_1").unwrap_err().contains("app"));
        assert_eq!(Server::start("app", &json!({"command": "true"})).status(), "failed");
    }

    #[test]
    fn a_server_lists_its_tools_and_answers() {
        let script = r#"
            while read -r line; do
                id=$(printf %s "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
                case "$line" in
                    *'"initialize"'*) echo '{"jsonrpc":"2.0","id":'$id',"result":{}}' ;;
                    *tools/list*) echo '{"jsonrpc":"2.0","id":'$id',"result":{"tools":[{"name":"show"}]}}' ;;
                    *'"bad"'*) echo '{"jsonrpc":"2.0","id":'$id',"result":{"isError":true,"content":[{"type":"text","text":"no"}]}}' ;;
                    *tools/call*) echo '{"jsonrpc":"2.0","id":'$id',"result":{"content":[{"type":"text","text":"ok"}]}}' ;;
                esac
            done"#;
        let mut server = Server::start("app", &json!({"command": "sh", "args": ["-c", script]}));
        assert_eq!((server.status(), server.tools.as_slice()), ("connected", &["show".to_owned()][..]));
        assert_eq!(server.call("show", &json!({}), "toolu_1").unwrap()[0]["text"], "ok");
        assert_eq!(server.call("bad", &json!({}), "toolu_2"), Err("no".into()));
    }
}
