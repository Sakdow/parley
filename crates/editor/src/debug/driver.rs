use super::{
    connection::{Connection, News},
    plan::{Plan, Transport},
};
use crate::{
    Root, Toolbox,
    limits::{
        DEBUG_CHILDREN, DEBUG_FRAMES, DEBUG_LISTEN, DEBUG_OUTPUT_BYTES, DEBUG_START, DEBUG_STATE_EVERY, DEBUG_STOP,
        DEBUG_VALUE_BYTES,
    },
    process::{Group, append_plain, memory_stop},
};
use anyhow::{Context, Result, anyhow};
use group::Group as Memory;
use protocol::{DebugFrame, DebugState, DebugVariable, Heavy};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::Path,
    process::Stdio,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader},
    net::TcpStream,
    process::Child,
    sync::{Notify, mpsc, oneshot},
    time::Instant,
};

pub(super) enum Order {
    Breakpoints(String, Vec<u32>),
    /// `continue` or one of the steps.
    Move(&'static str),
    Pause,
    Frame(i64),
    Expand(i64, oneshot::Sender<Result<Vec<DebugVariable>>>),
}

/// One connection to the adapter. JavaScript opens another one for each process of the program.
struct Session {
    connection: Arc<Connection>,
    exceptions: Vec<String>,
    configured: bool,
}

/// A thread that waits, with its connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Paused {
    session: usize,
    thread: i64,
}

pub(super) struct Driver {
    root: Root,
    adapter: &'static str,
    address: Option<String>,
    sessions: Vec<Session>,
    news: mpsc::UnboundedReceiver<(usize, News)>,
    /// Keeps the channel open for the next connections.
    sender: mpsc::UnboundedSender<(usize, News)>,
    breakpoints: BTreeMap<String, Vec<u32>>,
    /// The last one is on the screen.
    paused: Vec<(Paused, String)>,
    state: DebugState,
    states: mpsc::UnboundedSender<DebugState>,
    errors: Arc<Mutex<String>>,
    child: Child,
    group: Group,
    memory: Option<Memory>,
}

#[derive(PartialEq)]
enum Next {
    Continue,
    End,
}

impl Driver {
    pub async fn start(
        tools: &Toolbox,
        root: Root,
        plan: Plan,
        breakpoints: BTreeMap<String, Vec<u32>>,
        states: mpsc::UnboundedSender<DebugState>,
    ) -> Result<Self> {
        let heavy = Heavy::Debug { repo: root.repo().clone() };
        let (mut command, memory) = tools.grouped(&plan.program, &plan.folder, heavy);
        command.args(&plan.arguments).envs(plan.variables.iter().map(|(name, value)| (name, value)));
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn().context("The debugger did not start.")?;
        let group = Group::of(&child);
        let (Some(stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(anyhow!("The streams of the debugger are closed."));
        };
        let errors = Arc::new(Mutex::new(String::new()));
        tokio::spawn(keep(stderr, errors.clone()));
        let (sender, news) = mpsc::unbounded_channel();
        let (connection, address) = match plan.transport {
            Transport::Stdio => (Connection::open(stdout, stdin, 0, sender.clone()), None),
            Transport::Port => {
                let mut lines = BufReader::new(stdout);
                let address = tokio::time::timeout(DEBUG_LISTEN, listening(&mut lines)).await;
                let address = address
                    .ok()
                    .flatten()
                    .with_context(|| format!("The debugger did not open its port. {}", lock(&errors).trim()))?;
                tokio::spawn(keep(lines, Arc::default()));
                (connect(&address, 0, sender.clone()).await?, Some(address))
            }
        };
        let mut driver = Self {
            root,
            adapter: plan.adapter,
            address,
            sessions: Vec::new(),
            news,
            sender,
            breakpoints,
            paused: Vec::new(),
            state: DebugState { running: true, ..DebugState::default() },
            states,
            errors,
            child,
            group,
            memory,
        };
        driver.greet(connection, "launch", plan.launch).await?;
        Ok(driver)
    }

    /// Sends `initialize` and the launch. The answer to the launch comes after the configuration, so nobody waits here.
    async fn greet(&mut self, connection: Arc<Connection>, command: &str, launch: Value) -> Result<()> {
        let hello = json!({
            "clientID": "editor",
            "clientName": "editor",
            "adapterID": self.adapter,
            "locale": "en",
            "pathFormat": "path",
            "linesStartAt1": true,
            "columnsStartAt1": true,
            "supportsVariableType": true,
            "supportsStartDebuggingRequest": true,
        });
        let index = self.sessions.len();
        self.sessions.push(Session { connection: connection.clone(), exceptions: Vec::new(), configured: false });
        let abilities = connection.request("initialize", hello).await?;
        let filters = abilities["exceptionBreakpointFilters"].as_array().into_iter().flatten();
        let filters = filters.filter(|filter| filter["default"] == true);
        self.sessions[index].exceptions =
            filters.filter_map(|filter| filter["filter"].as_str().map(str::to_owned)).collect();
        let answer = connection.ask(command, launch);
        let sender = self.sender.clone();
        tokio::spawn(async move {
            let fault = match tokio::time::timeout(DEBUG_START, answer).await {
                Ok(Ok(Ok(_))) => return,
                Ok(Ok(Err(reason))) => reason,
                // The end of the stream brings its own news.
                Ok(Err(_)) => return,
                Err(_) => format!("The program did not start in {} s.", DEBUG_START.as_secs()),
            };
            let body = json!({"reason": fault});
            let _ = sender.send((index, News::Event { name: "launchFailed".into(), body }));
        });
        Ok(())
    }

    pub async fn run(mut self, mut orders: mpsc::UnboundedReceiver<Order>, stop: Arc<Notify>) {
        let mut shown = DebugState::default();
        let mut due = Instant::now();
        loop {
            let changed = self.state != shown;
            tokio::select! {
                biased;
                () = stop.notified() => break,
                () = tokio::time::sleep_until(due), if changed => {
                    shown = self.state.clone();
                    let _ = self.states.send(shown.clone());
                    due = Instant::now() + DEBUG_STATE_EVERY;
                }
                Some((session, news)) = self.news.recv() => {
                    // A stop does not wait for an adapter that no longer answers.
                    let next = tokio::select! {
                        next = self.receive(session, news) => next,
                        () = stop.notified() => break,
                    };
                    if next == Next::End {
                        break;
                    }
                }
                Some(order) = orders.recv() => tokio::select! {
                    () = self.obey(order) => {}
                    () = stop.notified() => break,
                },
            }
        }
        let goodbye =
            self.sessions.iter().rev().map(|session| {
                session.connection.ask("disconnect", json!({"restart": false, "terminateDebuggee": true}))
            });
        let answers: Vec<_> = goodbye.collect();
        let ended = tokio::time::timeout(DEBUG_STOP, async {
            for answer in answers {
                let _ = answer.await;
            }
            self.child.wait().await
        })
        .await;
        let status = ended.ok().and_then(Result::ok);
        if let Some(stop) = status.and_then(|status| memory_stop(self.memory.as_ref(), status)) {
            append_plain(&mut self.state.output, &format!("\n{stop}\n"), DEBUG_OUTPUT_BYTES);
        }
        self.group.kill();
        let _ = tokio::time::timeout(DEBUG_STOP, self.child.wait()).await;
        self.state = DebugState { output: std::mem::take(&mut self.state.output), ..DebugState::default() };
        let _ = self.states.send(self.state);
    }

    async fn receive(&mut self, session: usize, news: News) -> Next {
        match news {
            News::Event { name, body } => return self.event(session, &name, body).await,
            News::Request { seq, command, arguments } => {
                let error = match command.as_str() {
                    "startDebugging" => self.follow(arguments).await.err().map(|error| error.to_string()),
                    _ => Some("the client does not know this request".to_owned()),
                };
                self.sessions[session].connection.respond(seq, &command, error.as_deref());
            }
            News::Closed => {
                self.forget(session, None).await;
                if session == 0 {
                    let errors = lock(&self.errors).trim().to_owned();
                    self.print(&format!("The debugger stopped. {errors}\n"));
                    return Next::End;
                }
            }
        }
        Next::Continue
    }

    async fn event(&mut self, session: usize, name: &str, body: Value) -> Next {
        match name {
            "initialized" => self.configure(session).await,
            "stopped" => {
                let text = ["description", "text", "reason"].iter().find_map(|key| body[*key].as_str());
                let thread = body["threadId"].as_i64().unwrap_or_default();
                let paused = Paused { session, thread };
                self.paused.retain(|(other, _)| *other != paused);
                self.paused.push((paused, text.unwrap_or("stopped").to_owned()));
                self.show().await;
            }
            "continued" => {
                let all = body["allThreadsContinued"] != false;
                self.forget(session, body["threadId"].as_i64().filter(|_| !all)).await;
            }
            "output" if body["category"] != "telemetry" => {
                let text = body["output"].as_str().unwrap_or_default().to_owned();
                self.print(&text);
            }
            "exited" => {
                let code = body["exitCode"].as_i64().unwrap_or_default();
                self.print(&format!("The program ended with the code {code}.\n"));
            }
            "terminated" => {
                self.forget(session, None).await;
                if session == 0 {
                    return Next::End;
                }
            }
            "launchFailed" => {
                let reason = body["reason"].as_str().unwrap_or_default().to_owned();
                self.print(&format!("{reason}\n"));
                if session == 0 {
                    // The compiler errors can come just after the answer.
                    self.drain().await;
                    return Next::End;
                }
            }
            _ => {}
        }
        Next::Continue
    }

    async fn drain(&mut self) {
        let late = tokio::time::sleep(Duration::from_millis(100));
        let mut late = std::pin::pin!(late);
        loop {
            tokio::select! {
                () = &mut late => return,
                Some((_, news)) = self.news.recv() => {
                    if let News::Event { name, body } = news && name == "output" {
                        self.print(body["output"].as_str().unwrap_or_default());
                    }
                }
            }
        }
    }

    /// Opens the connection for another process of the program.
    async fn follow(&mut self, arguments: Value) -> Result<()> {
        let address = self.address.clone().context("the adapter has no port")?;
        let connection = connect(&address, self.sessions.len(), self.sender.clone()).await?;
        let command = if arguments["request"] == "attach" { "attach" } else { "launch" };
        self.greet(connection, command, arguments["configuration"].clone()).await
    }

    async fn configure(&mut self, index: usize) {
        let files: Vec<_> = self.breakpoints.keys().cloned().collect();
        for path in files {
            self.send_breakpoints(index, &path).await;
        }
        let session = &mut self.sessions[index];
        session.configured = true;
        let _ = session.connection.request("setExceptionBreakpoints", json!({"filters": session.exceptions})).await;
        let _ = session.connection.request("configurationDone", json!({})).await;
    }

    async fn send_breakpoints(&mut self, index: usize, path: &str) {
        let lines = self.breakpoints.get(path).cloned().unwrap_or_default();
        let points: Vec<_> = lines.iter().map(|line| json!({"line": line})).collect();
        let name = Path::new(path).file_name().unwrap_or_default().to_string_lossy();
        let source = json!({"name": name, "path": self.root.absolute(path)});
        let question = json!({"source": source, "breakpoints": points, "lines": lines, "sourceModified": false});
        if let Err(error) = self.sessions[index].connection.request("setBreakpoints", question).await {
            self.print(&format!("{error}\n"));
        }
    }

    async fn obey(&mut self, order: Order) {
        match order {
            Order::Breakpoints(path, lines) => {
                self.breakpoints.insert(path.clone(), lines);
                for index in 0..self.sessions.len() {
                    if self.sessions[index].configured {
                        self.send_breakpoints(index, &path).await;
                    }
                }
            }
            Order::Move(command) => {
                let Some((paused, _)) = self.paused.last().cloned() else { return };
                let question = json!({"threadId": paused.thread});
                match self.sessions[paused.session].connection.request(command, question).await {
                    Ok(_) => self.resumed(paused).await,
                    Err(error) => self.print(&format!("{error}\n")),
                }
            }
            Order::Pause => self.pause().await,
            Order::Frame(frame) => self.state.variables = self.variables_of(frame).await.unwrap_or_default(),
            Order::Expand(variable, answer) => {
                let children = self.children(variable).await;
                if let Ok(children) = &children {
                    insert_children(&mut self.state.variables, variable, children);
                }
                let _ = answer.send(children);
            }
        }
    }

    /// The thread left its place before the events of the adapter arrived.
    async fn resumed(&mut self, paused: Paused) {
        let before = self.paused.len();
        self.paused.retain(|(other, _)| *other != paused);
        if self.paused.len() != before {
            self.show().await;
        }
    }

    async fn pause(&mut self) {
        for session in self.sessions.iter().rev() {
            let Ok(answer) = session.connection.request("threads", json!({})).await else { continue };
            if let Some(thread) = answer["threads"][0]["id"].as_i64() {
                let _ = session.connection.request("pause", json!({"threadId": thread})).await;
                return;
            }
        }
    }

    /// Forgets one thread, or all the threads of a session.
    async fn forget(&mut self, session: usize, thread: Option<i64>) {
        let before = self.paused.len();
        self.paused
            .retain(|(paused, _)| paused.session != session || thread.is_some_and(|thread| thread != paused.thread));
        if self.paused.len() != before {
            self.show().await;
        }
    }

    /// Puts the last paused thread in the state, or says that the program runs.
    async fn show(&mut self) {
        self.state.frames.clear();
        self.state.variables.clear();
        self.state.running = self.paused.is_empty();
        self.state.stopped = self.paused.last().map(|(_, reason)| reason.clone());
        let Some((paused, _)) = self.paused.last() else { return };
        let question = json!({"threadId": paused.thread, "startFrame": 0, "levels": DEBUG_FRAMES});
        let answer = self.sessions[paused.session].connection.request("stackTrace", question).await;
        match answer {
            Ok(answer) => self.state.frames = frames(&self.root, &answer),
            Err(error) => return self.print(&format!("{error}\n")),
        }
        if let Some(frame) = self.state.frames.first().map(|frame| frame.id) {
            self.state.variables = self.variables_of(frame).await.unwrap_or_default();
        }
    }

    async fn variables_of(&self, frame: i64) -> Result<Vec<DebugVariable>> {
        let connection = self.shown()?;
        let answer = connection.request("scopes", json!({"frameId": frame})).await?;
        let mut variables = Vec::new();
        for (index, scope) in answer["scopes"].as_array().into_iter().flatten().enumerate() {
            let (name, reference) = (scope["name"].as_str().unwrap_or_default(), scope["variablesReference"].as_i64());
            let local = ["Local", "Argument", "Block", "Catch", "With"].iter().any(|start| name.starts_with(start));
            if scope["expensive"] != true && (index == 0 || local) {
                variables.extend(self.children(reference.unwrap_or_default()).await?);
            } else {
                let (name, kind) = (name.to_owned(), "scope".to_owned());
                variables.push(DebugVariable { name, value: String::new(), kind, children: reference.unwrap_or(0) });
            }
        }
        Ok(variables)
    }

    async fn children(&self, reference: i64) -> Result<Vec<DebugVariable>> {
        if reference <= 0 {
            return Ok(Vec::new());
        }
        let question = json!({"variablesReference": reference});
        let answer = self.shown()?.request("variables", question).await?;
        Ok(answer["variables"].as_array().into_iter().flatten().take(DEBUG_CHILDREN).map(variable).collect())
    }

    fn shown(&self) -> Result<&Connection> {
        let (paused, _) = self.paused.last().context("The program runs. Pause it first.")?;
        Ok(&self.sessions[paused.session].connection)
    }

    fn print(&mut self, text: &str) {
        append_plain(&mut self.state.output, text, DEBUG_OUTPUT_BYTES);
    }
}

fn frames(root: &Root, answer: &Value) -> Vec<DebugFrame> {
    let frames = answer["stackFrames"].as_array().into_iter().flatten();
    frames
        .map(|frame| {
            // A source with a reference exists only in the adapter.
            let on_disk = frame["source"]["sourceReference"].as_i64().unwrap_or(0) == 0;
            let path = frame["source"]["path"].as_str().filter(|path| on_disk && path.starts_with('/'));
            DebugFrame {
                id: frame["id"].as_i64().unwrap_or_default(),
                name: frame["name"].as_str().unwrap_or_default().to_owned(),
                path: path.map(|path| root.name(Path::new(path))),
                line: frame["line"].as_u64().unwrap_or_default() as u32,
            }
        })
        .collect()
}

fn variable(value: &Value) -> DebugVariable {
    let text = |key: &str| value[key].as_str().unwrap_or_default().to_owned();
    let mut shown = text("value");
    if shown.len() > DEBUG_VALUE_BYTES {
        let end = (0..=DEBUG_VALUE_BYTES).rev().find(|end| shown.is_char_boundary(*end)).unwrap_or_default();
        shown.truncate(end);
        shown.push('…');
    }
    DebugVariable {
        name: text("name"),
        value: shown,
        kind: text("type"),
        children: value["variablesReference"].as_i64().unwrap_or_default(),
    }
}

/// Puts the children after their parent, with the path from it. Does nothing if they are already there.
fn insert_children(variables: &mut Vec<DebugVariable>, parent: i64, children: &[DebugVariable]) {
    let Some(index) = variables.iter().position(|variable| variable.children == parent) else { return };
    let name = variables[index].name.clone();
    let full = |child: &DebugVariable| {
        let sign = if child.name.starts_with('[') { "" } else { "." };
        DebugVariable { name: format!("{name}{sign}{}", child.name), ..child.clone() }
    };
    let new: Vec<_> = children.iter().map(full).collect();
    if variables.get(index + 1).map(|next| &next.name) != new.first().map(|first| &first.name) {
        variables.splice(index + 1..index + 1, new);
    }
}

async fn connect(address: &str, index: usize, news: mpsc::UnboundedSender<(usize, News)>) -> Result<Arc<Connection>> {
    let stream = TcpStream::connect(address).await.context("The port of the debugger is closed.")?;
    stream.set_nodelay(true)?;
    let (reader, writer) = stream.into_split();
    Ok(Connection::open(reader, writer, index, news))
}

/// Reads the output of the adapter until it says where it listens.
async fn listening(lines: &mut (impl tokio::io::AsyncBufRead + Unpin)) -> Option<String> {
    let mut line = String::new();
    while lines.read_line(&mut line).await.ok()? > 0 {
        let port = line.trim().rsplit_once(':').and_then(|(_, port)| port.parse::<u16>().ok());
        if let Some(port) = port.filter(|_| line.contains("listening")) {
            return Some(format!("127.0.0.1:{port}"));
        }
        line.clear();
    }
    None
}

async fn keep(mut source: impl AsyncRead + Unpin, text: Arc<Mutex<String>>) {
    let mut buffer = [0; 4096];
    while let Ok(count @ 1..) = source.read(&mut buffer).await {
        append_plain(&mut lock(&text), &String::from_utf8_lossy(&buffer[..count]), 2000);
    }
}

fn lock(text: &Mutex<String>) -> std::sync::MutexGuard<'_, String> {
    text.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod test {
    use super::*;
    use protocol::RepoId;

    fn variable_of(name: &str, children: i64) -> DebugVariable {
        DebugVariable { name: name.into(), value: String::new(), kind: String::new(), children }
    }

    #[test]
    fn children_go_after_their_parent_once() {
        let mut variables = vec![variable_of("a", 1), variable_of("b", 0)];
        insert_children(&mut variables, 1, &[variable_of("x", 2), variable_of("[0]", 0)]);
        insert_children(&mut variables, 1, &[variable_of("x", 2), variable_of("[0]", 0)]);
        insert_children(&mut variables, 2, &[variable_of("y", 0)]);
        let names: Vec<_> = variables.iter().map(|variable| variable.name.as_str()).collect();
        assert_eq!(names, ["a", "a.x", "a.x.y", "a[0]", "b"]);
    }

    #[test]
    fn a_long_value_is_cut_between_two_characters() {
        let shown = variable(&json!({"name": "a", "value": "é".repeat(DEBUG_VALUE_BYTES), "type": "str"}));
        assert!(shown.value.len() < DEBUG_VALUE_BYTES + 5 && shown.value.ends_with("é…"));
    }

    #[test]
    fn a_frame_without_a_file_has_no_path() {
        let root = Root::new(RepoId::from("repo_1"), "/work/app");
        let answer = json!({"stackFrames": [
            {"id": 1, "name": "main", "line": 3, "source": {"path": "/work/app/a.go"}},
            {"id": 2, "name": "run", "line": 4, "source": {"path": "/usr/lib/go/proc.go"}},
            {"id": 3, "name": "eval", "line": 5, "source": {"path": "<eval>/VM1", "sourceReference": 4}},
            {"id": 4, "name": "native"},
        ]});
        let paths: Vec<_> = frames(&root, &answer).into_iter().map(|frame| frame.path).collect();
        assert_eq!(paths, [Some("a.go".into()), Some("/usr/lib/go/proc.go".into()), None, None]);
    }

    #[tokio::test]
    async fn finds_the_port_in_the_first_lines() {
        let mut lines: &[u8] = b"starting\nDebug server listening at ::1:8123\n";
        assert_eq!(listening(&mut lines).await.as_deref(), Some("127.0.0.1:8123"));
        let mut lines: &[u8] = b"DAP server listening at: 127.0.0.1:41\n";
        assert_eq!(listening(&mut lines).await.as_deref(), Some("127.0.0.1:41"));
        let mut lines: &[u8] = b"no go\n";
        assert_eq!(listening(&mut lines).await, None);
    }
}
