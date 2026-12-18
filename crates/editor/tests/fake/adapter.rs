//! A program of three lines that stops at each breakpoint. Files in the folder of the program change the story:
//! `broken` refuses the launch, `stuck` never gives the stack, `fall` ends the adapter at the first step.

use crate::{read, write};
use serde_json::{Value, json};
use std::{
    io::{BufReader, Read, Write, stdin, stdout},
    net::TcpListener,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

pub fn run(name: &str) {
    if name == "python" {
        return Adapter::new(stdout(), false).serve(stdin());
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    println!("fake adapter listening at: {}", listener.local_addr().unwrap());
    let mut first = true;
    loop {
        let (stream, _) = listener.accept().unwrap();
        // The first connection of the JavaScript adapter only opens the second one.
        let parent = name == "node" && first;
        let main = std::mem::take(&mut first);
        let writer = stream.try_clone().unwrap();
        std::thread::spawn(move || {
            Adapter::new(writer, parent).serve(stream);
            if main {
                std::process::exit(0);
            }
        });
    }
}

struct Adapter<W> {
    writer: Arc<Mutex<W>>,
    parent: bool,
    folder: PathBuf,
    breakpoints: Vec<u64>,
    line: u64,
}

impl<W: Write> Adapter<W> {
    fn new(writer: W, parent: bool) -> Self {
        Self { writer: Arc::new(Mutex::new(writer)), parent, folder: PathBuf::new(), breakpoints: Vec::new(), line: 0 }
    }

    fn serve(mut self, reader: impl Read) {
        let mut reader = BufReader::new(reader);
        while let Some(message) = read(&mut reader) {
            if message["type"] == "request" && !self.handle(&message) {
                return;
            }
        }
    }

    fn send(&self, message: Value) {
        write(&mut *self.writer.lock().unwrap(), &message);
    }

    fn event(&self, name: &str, body: Value) {
        self.send(json!({"seq": 0, "type": "event", "event": name, "body": body}));
    }

    fn story(&self, name: &str) -> bool {
        self.folder.join(name).exists()
    }

    /// `false` at the end of the session.
    fn handle(&mut self, message: &Value) -> bool {
        let (command, arguments) = (message["command"].as_str().unwrap_or_default(), &message["arguments"]);
        let mut success = true;
        let body = match command {
            "initialize" => {
                json!({"exceptionBreakpointFilters": [{"filter": "uncaught", "default": true}, {"filter": "raised"}]})
            }
            "launch" => {
                let program = Path::new(arguments["program"].as_str().unwrap_or_default());
                self.folder =
                    if program.is_dir() { program.to_owned() } else { program.parent().unwrap_or(program).to_owned() };
                if self.story("broken") {
                    self.event("output", json!({"category": "stderr", "output": "a.go:3: syntax error\n"}));
                    success = false;
                } else {
                    self.event("initialized", json!({}));
                }
                json!({"error": {"format": "The build failed."}})
            }
            "setBreakpoints" => {
                self.breakpoints = arguments["breakpoints"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(|point| point["line"].as_u64())
                    .collect();
                json!({"breakpoints": []})
            }
            "threads" => json!({"threads": if self.parent { json!([]) } else { json!([{"id": 7, "name": "main"}]) }}),
            "stackTrace" if self.story("stuck") => return true,
            "stackTrace" => json!({"stackFrames": [
                {"id": 100, "name": "main", "line": self.line, "source": {"path": self.folder.join("main.go")}},
                {"id": 101, "name": "start", "line": 9, "source": {"path": "/usr/lib/start.go"}},
            ]}),
            "scopes" if arguments["frameId"] == 101 => {
                json!({"scopes": [{"name": "Locals", "variablesReference": 30}]})
            }
            "scopes" => json!({"scopes": [
                {"name": "Locals", "variablesReference": 10},
                {"name": "Globals", "variablesReference": 20},
            ]}),
            "variables" => json!({"variables": variables(arguments["variablesReference"].as_i64().unwrap())}),
            _ => Value::Null,
        };
        self.send(json!({"seq": 0, "type": "response", "request_seq": message["seq"], "command": command, "success": success, "body": body}));
        match command {
            "configurationDone" if self.parent => {
                let configuration =
                    json!({"type": "pwa-node", "program": self.folder.join("main.js"), "__pendingTargetId": "1"});
                let arguments = json!({"request": "launch", "configuration": configuration});
                self.send(json!({"seq": 50, "type": "request", "command": "startDebugging", "arguments": arguments}));
            }
            "configurationDone" => {
                self.event("output", json!({"category": "stdout", "output": "\u{1b}[32mstarted\u{1b}[0m\n"}));
                self.event("output", json!({"category": "telemetry", "output": "secret"}));
                self.advance();
            }
            "continue" => self.advance(),
            "next" | "stepIn" | "stepOut" => {
                if self.story("fall") {
                    eprintln!("the fake adapter fell");
                    std::process::exit(3);
                }
                self.line += 1;
                self.event("stopped", json!({"reason": "step", "threadId": 7, "allThreadsStopped": true}));
            }
            "pause" => self.event("stopped", json!({"reason": "pause", "threadId": 7, "allThreadsStopped": true})),
            "disconnect" => return false,
            _ => {}
        }
        true
    }

    /// Goes to the next breakpoint, or to the end. A program with the file `loop` never ends.
    fn advance(&mut self) {
        if let Some(line) = self.breakpoints.iter().copied().find(|line| *line > self.line) {
            self.line = line;
            let body = json!({"reason": "breakpoint", "description": "Paused on breakpoint", "threadId": 7});
            return self.event("stopped", body);
        }
        if !self.story("loop") {
            self.event("exited", json!({"exitCode": 0}));
            self.event("terminated", json!({}));
        }
    }
}

fn variables(reference: i64) -> Value {
    match reference {
        10 => json!([
            {"name": "n", "value": "1", "type": "int", "variablesReference": 0},
            {"name": "cart", "value": "Cart {…}", "type": "Cart", "variablesReference": 11},
        ]),
        11 => json!([
            {"name": "items", "value": "len: 1", "type": "[]string", "variablesReference": 12},
            {"name": "total", "value": "3", "type": "int", "variablesReference": 0},
        ]),
        12 => json!([{"name": "[0]", "value": "\"a\"", "type": "string", "variablesReference": 0}]),
        30 => json!([{"name": "argc", "value": "1", "type": "int", "variablesReference": 0}]),
        _ => json!([]),
    }
}
