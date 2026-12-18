use super::{
    Error, Event, Kind, State, convert,
    program::{self, Program},
    rpc::Rpc,
    session::{Caps, Session, Stage, change_kind, lock},
};
use crate::{
    Install, Language, Root, Toolbox, limits,
    process::{self, Group},
    wire,
};
use lsp_types::Diagnostic;
use protocol::{Heavy, Problem};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    pin::pin,
    process::Stdio,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, BufReader},
    sync::mpsc,
    task::JoinSet,
};

/// The waiting times. The default values are in [`crate::limits`].
#[derive(Debug, Clone, Copy)]
pub struct Timing {
    pub idle: Duration,
    pub start: Duration,
    pub restart: Duration,
    pub quick: Duration,
    pub slow: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            idle: limits::SERVER_IDLE,
            start: limits::SERVER_START,
            restart: limits::RESTART_DELAY,
            quick: limits::QUICK_QUERY,
            slow: limits::SLOW_QUERY,
        }
    }
}

/// The language servers of all the repositories. A clone shares the same servers.
#[derive(Clone)]
pub struct Servers(pub(super) Arc<Inner>);

pub(super) struct Inner {
    pub tools: Toolbox,
    pub timing: Timing,
    events: mpsc::UnboundedSender<Event>,
    state: Mutex<Shared>,
}

#[derive(Default)]
struct Shared {
    slots: HashMap<(Root, Kind), Slot>,
    /// The documents that the window shows, by root and by name.
    documents: HashMap<(Root, String), Arc<str>>,
    shown: HashMap<(Root, String), BTreeMap<Kind, Vec<Problem>>>,
}

#[derive(Default)]
struct Slot {
    session: Option<Arc<Session>>,
    crashes: Vec<Instant>,
    reason: String,
    /// When the program was last looked for without a result.
    absent: Option<Instant>,
}

enum End {
    Stopped,
    Crashed(String),
}

/// A missing program is looked for again after this time, not at each key.
const ABSENT_FOR: Duration = Duration::from_secs(5);

impl Servers {
    /// The methods need a Tokio runtime. The events wait without a limit, so read them all.
    pub fn new(tools: Toolbox) -> (Self, mpsc::UnboundedReceiver<Event>) {
        Self::with_timing(tools, Timing::default())
    }

    pub fn with_timing(tools: Toolbox, timing: Timing) -> (Self, mpsc::UnboundedReceiver<Event>) {
        let (events, receiver) = mpsc::unbounded_channel();
        (Self(Arc::new(Inner { tools, timing, events, state: Mutex::default() })), receiver)
    }

    pub fn tools(&self) -> &Toolbox {
        &self.0.tools
    }

    /// The window opened a document, or changed its text. Starts the servers of its language and never waits.
    /// After the error `Missing`, the document still goes to the server that the user installs later.
    pub fn open(&self, root: &Root, path: &str, text: &str) -> Result<(), Error> {
        let language = Language::of(path).ok_or_else(|| Error::NoLanguage(path.to_owned()))?;
        self.0.keep(root, path, text.into());
        let mut result = Ok(());
        for (index, kind) in language.kinds().iter().enumerate() {
            match self.0.session(root, &root.folder_of(path), *kind) {
                Ok(session) => self.0.sync(&session, path),
                Err(error) if index == 0 => result = Err(error),
                Err(_) => {}
            }
        }
        result
    }

    /// The same as [`Servers::open`]. The server gets only the last text.
    pub fn change(&self, root: &Root, path: &str, text: &str) -> Result<(), Error> {
        self.open(root, path, text)
    }

    /// The file is on the disk with the text of the last change. Some servers check the project now.
    pub fn save(&self, root: &Root, path: &str) {
        self.0.running(root, Language::of(path)).iter().for_each(|session| session.save(path));
    }

    pub fn close(&self, root: &Root, path: &str) {
        lock(&self.0.state).documents.remove(&(root.clone(), path.to_owned()));
        for session in self.0.running(root, Language::of(path)) {
            session.close(path);
            if session.caps().is_some_and(|caps| caps.pull) {
                self.0.replace_problems(root, path, session.kind, Vec::new());
            }
        }
    }

    /// Files changed on the disk. `paths` start with [`Root::path`]. Only the servers that run get the news.
    #[tracing::instrument(skip_all, fields(files = paths.len()))]
    pub async fn files_changed(&self, root: &Root, paths: Vec<PathBuf>) {
        let sessions = self.0.running(root, None);
        if sessions.is_empty() || paths.is_empty() {
            return;
        }
        let look = move || paths.into_iter().map(|path| (change_kind(&path), path)).map(|(kind, path)| (path, kind));
        let Ok(changes) = tokio::task::spawn_blocking(move || look().collect::<Vec<_>>()).await else { return };
        sessions.iter().for_each(|session| session.files_changed(&changes));
    }

    /// How to install the main server of a language, or `None` if it is there.
    pub fn missing(&self, root: &Root, language: Language) -> Option<Install> {
        let kind = language.kinds()[0];
        match program::find(&self.0.tools, root, root.path(), kind) {
            Some(_) => None,
            None => Some(program::install(&self.0.tools, language)),
        }
    }

    /// Installs the main server of a language in the private folder, then gives it the open documents.
    pub async fn install(&self, language: Language) -> anyhow::Result<()> {
        program::install(&self.0.tools, language).run(&self.0.tools).await?;
        let waiting: Vec<_> = {
            let mut state = lock(&self.0.state);
            let Shared { slots, documents, .. } = &mut *state;
            slots.values_mut().for_each(|slot| slot.absent = None);
            slots
                .keys()
                .filter(|(root, kind)| kind.language() == language && has_document(documents, root, *kind))
                .cloned()
                .collect()
        };
        for (root, kind) in waiting {
            self.0.start_for_documents(&root, kind);
        }
        Ok(())
    }

    /// Stops the servers of a language and starts them again, also after too many crashes.
    pub async fn restart(&self, root: &Root, language: Language) {
        for kind in language.kinds() {
            let key = (root.clone(), *kind);
            let session = lock(&self.0.state).slots.get_mut(&key).and_then(|slot| slot.session.take());
            if let Some(session) = session {
                session.stop.notify_one();
                session.ended().await;
            }
            // The slot stays, because a question can already have started the next server in it.
            if let Some(slot) = lock(&self.0.state).slots.get_mut(&key) {
                (slot.crashes, slot.absent) = (Vec::new(), None);
            }
            self.0.start_for_documents(root, *kind);
        }
    }

    /// Stops all the servers of a root and forgets its documents, for example before a worktree goes away.
    pub async fn stop(&self, root: &Root) {
        self.halt(Some(root)).await;
    }

    pub async fn stop_all(&self) {
        self.halt(None).await;
    }

    async fn halt(&self, root: Option<&Root>) {
        let wanted = |owner: &Root| root.is_none_or(|root| root == owner);
        let sessions: Vec<_> = {
            let mut state = lock(&self.0.state);
            state.documents.retain(|(owner, _), _| !wanted(owner));
            let slots = state.slots.extract_if(|(owner, _), _| wanted(owner));
            slots.filter_map(|(_, slot)| slot.session).collect()
        };
        sessions.iter().for_each(|session| session.stop.notify_one());
        for session in sessions {
            session.ended().await;
        }
    }
}

fn has_document(documents: &HashMap<(Root, String), Arc<str>>, root: &Root, kind: Kind) -> bool {
    documents.keys().any(|(owner, name)| owner == root && Language::of(name) == Some(kind.language()))
}

impl Inner {
    fn emit(&self, event: Event) {
        let _ = self.events.send(event);
    }

    fn emit_state(&self, session: &Session, state: State) {
        if session.last_state().replace(state.clone()).as_ref() == Some(&state) {
            return;
        }
        self.emit(Event::State { root: session.root.clone(), server: session.kind, state });
    }

    pub fn keep(&self, root: &Root, path: &str, text: Arc<str>) {
        lock(&self.state).documents.insert((root.clone(), path.to_owned()), text);
    }

    pub fn document(&self, root: &Root, path: &str) -> Option<Arc<str>> {
        lock(&self.state).documents.get(&(root.clone(), path.to_owned())).cloned()
    }

    pub fn sync(&self, session: &Session, path: &str) {
        session.sync_window(path, || self.document(&session.root, path));
    }

    pub fn running(&self, root: &Root, language: Option<Language>) -> Vec<Arc<Session>> {
        let state = lock(&self.state);
        let wanted = |kind: Kind| language.is_none_or(|language| kind.language() == language);
        let slots = state.slots.iter().filter(|((owner, kind), _)| owner == root && wanted(*kind));
        slots.filter_map(|(_, slot)| slot.session.clone()).filter(|session| session.caps().is_some()).collect()
    }

    /// The server that runs, or a new one. A new server starts in the background.
    pub fn session(self: &Arc<Self>, root: &Root, folder: &Path, kind: Kind) -> Result<Arc<Session>, Error> {
        let mut state = lock(&self.state);
        let slot = state.slots.entry((root.clone(), kind)).or_default();
        if let Some(session) = slot.session.as_ref().filter(|session| !session.is_dead()) {
            session.touch();
            return Ok(session.clone());
        }
        slot.crashes.retain(|at| at.elapsed() < limits::CRASH_WINDOW);
        if slot.crashes.len() >= limits::MAX_CRASHES {
            let reason = format!("It crashed {} times. Restart it by hand. {}", slot.crashes.len(), slot.reason);
            return Err(Error::Down { server: kind, reason });
        }
        let missing = || Error::Missing(Box::new(program::install(&self.tools, kind.language())));
        if slot.absent.is_some_and(|at| at.elapsed() < ABSENT_FOR) {
            return Err(missing());
        }
        let Some(program) = program::find(&self.tools, root, folder, kind) else {
            slot.absent = Some(Instant::now());
            return Err(missing());
        };
        let (session, queue) = Session::new(root.clone(), kind, program);
        slot.session = Some(session.clone());
        self.emit_state(&session, State::Starting);
        tokio::spawn(self.clone().drive(session.clone(), queue));
        Ok(session)
    }

    /// Starts the server if the window shows one of its documents and no server runs.
    fn start_for_documents(self: &Arc<Self>, root: &Root, kind: Kind) {
        let name = {
            let state = lock(&self.state);
            if state.slots.get(&(root.clone(), kind)).is_some_and(|slot| slot.session.is_some()) {
                return;
            }
            let mut names = state.documents.keys().filter(|(owner, _)| owner == root).map(|(_, name)| name);
            names.find(|name| Language::of(name) == Some(kind.language())).cloned()
        };
        if let Some(name) = name {
            let _ = self.session(root, &root.folder_of(&name), kind);
        }
    }

    async fn drive(self: Arc<Self>, session: Arc<Session>, queue: mpsc::UnboundedReceiver<Vec<u8>>) {
        let end = self.live(&session, queue).await;
        session.rpc.close();
        self.clear_problems(&session);
        let (reason, restarts) = match end {
            End::Stopped => {
                self.emit_state(&session, State::Stopped);
                ("It was stopped.".to_owned(), false)
            }
            End::Crashed(reason) => {
                tracing::warn!(server = session.kind.name(), "language server crashed");
                let restarts = self.count_crash(&session, &reason);
                self.emit_state(&session, State::Crashed { reason: reason.clone(), restarts });
                (reason, restarts)
            }
        };
        // The last step, so a new server never starts before the traces of this one are gone.
        session.stage.send_replace(Stage::Dead(reason));
        if restarts {
            tokio::time::sleep(self.timing.restart).await;
            self.start_for_documents(&session.root, session.kind);
        }
    }

    /// The whole life of the process. The process and its children are dead when this returns.
    async fn live(self: &Arc<Self>, session: &Arc<Session>, queue: mpsc::UnboundedReceiver<Vec<u8>>) -> End {
        let Program { path, arguments, folder, .. } = &session.program;
        let python = match session.kind {
            Kind::Python => self.tools.python(folder, session.root.path()).await,
            _ => None,
        };
        let settings = program::settings(&self.tools, &session.root, session.kind, &session.program, python.as_deref());
        let _ = session.settings.set(settings);
        let language = session.kind.language().name().to_owned();
        let heavy = Heavy::Language { repo: session.root.repo().clone(), language };
        let (mut command, memory) = self.tools.grouped(path, session.root.path(), heavy);
        command.args(*arguments).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => return End::Crashed(format!("`{}` did not start: {error}.", path.display())),
        };
        let group = Group::of(&child);
        let (Some(stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return End::Crashed("Its streams are closed.".into());
        };
        let errors = Arc::new(Mutex::new(String::new()));
        let mut tasks = JoinSet::new();
        tasks.spawn(wire::write_all(stdin, queue));
        tasks.spawn(keep_errors(stderr, errors.clone()));
        let mut listen = pin!(self.listen(session, stdout));
        let mut greet = pin!(self.greet(session));
        let mut greeted = false;
        let end = loop {
            let idle = self.timing.idle.saturating_sub(session.idle_for());
            tokio::select! {
                fault = &mut listen => {
                    // The last error lines come just before the end of the process.
                    let status = tokio::time::timeout(limits::SERVER_STOP, child.wait()).await;
                    let status = status.ok().and_then(Result::ok).map(|status| {
                        process::memory_stop(memory.as_ref(), status)
                            .unwrap_or_else(|| format!("It ended with {status}."))
                    });
                    tokio::time::sleep(Duration::from_millis(20)).await;
                    let parts = [fault, status, Some(lock(&errors).trim().to_owned())];
                    break End::Crashed(parts.into_iter().flatten().collect::<Vec<_>>().join(" ").trim().to_owned());
                }
                result = &mut greet, if !greeted => match result {
                    Ok(()) => {
                        greeted = true;
                        session.touch();
                        if session.caps().is_some_and(|caps| caps.pull) {
                            tasks.spawn(self.clone().pull(session.clone()));
                        }
                    }
                    Err(reason) => break End::Crashed(reason),
                },
                () = session.stop.notified() => break End::Stopped,
                () = tokio::time::sleep(idle.max(Duration::from_millis(10))), if greeted => {
                    if session.idle_for() >= self.timing.idle && self.retire(session) {
                        break End::Stopped;
                    }
                    if session.idle_for() >= self.timing.idle {
                        session.touch();
                    }
                }
            }
        };
        if matches!(end, End::Stopped) {
            let goodbye = async {
                let _ = session.rpc.request("shutdown", Value::Null).wait().await;
                session.rpc.notify("exit", Value::Null);
            };
            let _ = tokio::time::timeout(limits::SERVER_STOP, async { tokio::join!(goodbye, &mut listen) }).await;
        }
        group.kill();
        let _ = tokio::time::timeout(limits::SERVER_STOP, child.wait()).await;
        end
    }

    /// Takes an idle server out of its slot, so the next use starts a new one. A document of the window keeps it.
    fn retire(&self, session: &Arc<Session>) -> bool {
        let mut state = lock(&self.state);
        let Shared { slots, documents, .. } = &mut *state;
        if has_document(documents, &session.root, session.kind) {
            return false;
        }
        if let Some(slot) = slots.get_mut(&session.key()) {
            slot.session = None;
        }
        true
    }

    /// Frees the slot of a crashed server. `true` if the window needs it and it can start again.
    fn count_crash(&self, session: &Arc<Session>, reason: &str) -> bool {
        let mut state = lock(&self.state);
        let Shared { slots, documents, .. } = &mut *state;
        let wanted = has_document(documents, &session.root, session.kind);
        let slot = slots.entry(session.key()).or_default();
        slot.session.take_if(|current| Arc::ptr_eq(current, session));
        slot.crashes.push(Instant::now());
        reason.clone_into(&mut slot.reason);
        wanted && slot.crashes.len() < limits::MAX_CRASHES
    }

    async fn greet(self: &Arc<Self>, session: &Arc<Session>) -> Result<(), String> {
        let hello = program::initialize(&self.tools, &session.root, session.kind, &session.program);
        let answer = tokio::time::timeout(self.timing.start, session.rpc.request("initialize", hello).wait()).await;
        let answer = match answer {
            Ok(Ok(answer)) => answer,
            Ok(Err(Some(failure))) => return Err(format!("It refused to start: {}", failure.message)),
            // The end of the stream explains the crash better.
            Ok(Err(None)) => return std::future::pending().await,
            Err(_) => return Err(format!("It did not start in {} s.", self.timing.start.as_secs())),
        };
        session.rpc.notify("initialized", json!({}));
        session.rpc.notify("workspace/didChangeConfiguration", json!({"settings": session.settings.get()}));
        session.set_caps(Caps::new(answer, session.program.pulls_problems()));
        let documents: Vec<_> = {
            let state = lock(&self.state);
            let names = state
                .documents
                .keys()
                .filter(|(root, name)| *root == session.root && Language::of(name) == Some(session.kind.language()));
            names.map(|(_, name)| name.clone()).collect()
        };
        documents.iter().for_each(|path| self.sync(session, path));
        if session.kind == Kind::Rust {
            session.stage.send_if_modified(|stage| {
                let loading = *stage == Stage::Starting;
                if loading {
                    *stage = Stage::Loading;
                }
                loading
            });
            self.emit_state(session, State::Loading);
        } else {
            self.set_ready(session, None);
        }
        Ok(())
    }

    fn set_ready(&self, session: &Session, warning: Option<String>) {
        session.stage.send_replace(Stage::Ready);
        self.emit_state(session, State::Ready { warning });
    }

    /// Reads all the messages. Returns at the end of the stream, with the fault if there is one.
    async fn listen(&self, session: &Arc<Session>, stdout: impl AsyncRead + Unpin) -> Option<String> {
        let mut reader = BufReader::with_capacity(64 * 1024, stdout);
        let mut progress = HashMap::new();
        let fault = loop {
            let mut message = match wire::read(&mut reader).await {
                Ok(Some(message)) => message,
                Ok(None) => break None,
                Err(error) => break Some(format!("It sent a broken message: {error}.")),
            };
            let Some(method) = message["method"].as_str().map(str::to_owned) else {
                session.rpc.settle(&mut message);
                continue;
            };
            let params = message["params"].take();
            match message.get("id") {
                Some(id) => answer(&session.rpc, session, id, &method, &params),
                None => self.notified(session, &method, params, &mut progress).await,
            }
        };
        session.rpc.close();
        fault
    }

    async fn notified(&self, session: &Session, method: &str, params: Value, progress: &mut HashMap<String, Progress>) {
        match method {
            "textDocument/publishDiagnostics" => {
                let Ok(mut report) = serde_json::from_value::<Report>(params) else { return };
                if let Some(path) = session.root.name_of_uri(&report.uri) {
                    self.show(session, &path, std::mem::take(&mut report.diagnostics)).await;
                }
            }
            "$/progress" => {
                let Some(event) = Progress::read(progress, &params) else { return };
                let Progress { title, detail, percent, done, .. } = event;
                let root = session.root.clone();
                self.emit(Event::Progress { root, server: session.kind, title, detail, percent, done });
            }
            "experimental/serverStatus" => {
                let quiet = params["quiescent"] == true;
                let warning = (params["health"] != "ok").then(|| params["message"].as_str().map(str::to_owned));
                if quiet && session.caps().is_some() {
                    self.set_ready(session, warning.flatten());
                }
            }
            _ => {}
        }
    }

    /// Keeps the diagnostics of one server for one file and sends the problems of all the servers.
    async fn show(&self, session: &Session, path: &str, diagnostics: Vec<Diagnostic>) {
        let Some(caps) = session.caps() else { return };
        // The caches of the packages are not the work of the user.
        if path.starts_with('/') {
            return;
        }
        let problems = if diagnostics.is_empty() {
            Vec::new()
        } else {
            let text = match session.text(path) {
                Some(text) => text,
                None => tokio::fs::read_to_string(session.root.absolute(path)).await.unwrap_or_default().into(),
            };
            convert::problems(&session.root, path, &text, caps.encoding, &diagnostics)
        };
        session.raw().insert(path.to_owned(), diagnostics);
        self.replace_problems(&session.root, path, session.kind, problems);
    }

    fn replace_problems(&self, root: &Root, path: &str, kind: Kind, problems: Vec<Problem>) {
        let mut state = lock(&self.state);
        let key = (root.clone(), path.to_owned());
        let shown = state.shown.entry(key.clone()).or_default();
        let before = if problems.is_empty() { shown.remove(&kind) } else { shown.insert(kind, problems.clone()) };
        let changed = before.unwrap_or_default() != problems;
        let all: Vec<_> = shown.values().flatten().cloned().collect();
        if all.is_empty() {
            state.shown.remove(&key);
        }
        if changed {
            self.emit(Event::Problems { root: root.clone(), path: path.to_owned(), problems: all });
        }
    }

    fn clear_problems(&self, session: &Session) {
        let paths: Vec<_> = {
            let state = lock(&self.state);
            let files = state.shown.iter().filter(|((root, _), _)| *root == session.root);
            files.filter(|(_, shown)| shown.contains_key(&session.kind)).map(|((_, path), _)| path.clone()).collect()
        };
        for path in paths {
            self.replace_problems(&session.root, &path, session.kind, Vec::new());
        }
    }

    /// Asks for the problems of the open documents after each change, for a server that does not send them.
    async fn pull(self: Arc<Self>, session: Arc<Session>) {
        loop {
            session.pull.notified().await;
            tokio::time::sleep(limits::PULL_DELAY).await;
            for path in session.window_documents() {
                let question = json!({"textDocument": {"uri": session.root.uri(&path)}});
                let pending = session.rpc.request("textDocument/diagnostic", question);
                match tokio::time::timeout(self.timing.slow, pending.wait()).await {
                    // The window can close the document during the question.
                    Ok(Ok(mut report))
                        if report["kind"] != "unchanged" && self.document(&session.root, &path).is_some() =>
                    {
                        let items = serde_json::from_value(report["items"].take()).unwrap_or_default();
                        self.show(&session, &path, items).await;
                    }
                    Ok(Err(Some(failure))) if failure.is_temporary() => session.pull.notify_one(),
                    _ => {}
                }
            }
        }
    }
}

#[derive(serde::Deserialize)]
struct Report {
    uri: String,
    diagnostics: Vec<Diagnostic>,
}

fn answer(rpc: &Rpc, session: &Session, id: &Value, method: &str, params: &Value) {
    let result = match method {
        "workspace/configuration" => {
            let items = params["items"].as_array().into_iter().flatten();
            Ok(items.map(|item| session.setting(item["section"].as_str())).collect())
        }
        "workspace/workspaceFolders" => {
            Ok(json!([{"uri": crate::root::uri(session.root.path()), "name": "repository"}]))
        }
        "workspace/diagnostic/refresh" => {
            session.pull.notify_one();
            Ok(Value::Null)
        }
        // Only the user changes a file. The server gets its edits through the answers.
        "workspace/applyEdit" => Ok(json!({"applied": false, "failureReason": "the user applies the edits"})),
        "window/showDocument" => Ok(json!({"success": false})),
        "client/registerCapability"
        | "client/unregisterCapability"
        | "window/workDoneProgress/create"
        | "window/showMessageRequest"
        | "workspace/codeLens/refresh"
        | "workspace/inlayHint/refresh"
        | "workspace/semanticTokens/refresh"
        | "workspace/foldingRange/refresh"
        | "workspace/inlineValue/refresh" => Ok(Value::Null),
        _ => Err("the client does not know this request"),
    };
    rpc.respond(id, result);
}

#[derive(Debug, Clone)]
struct Progress {
    title: String,
    detail: String,
    percent: Option<u32>,
    done: bool,
    sent: Instant,
}

impl Progress {
    /// The news to send, or `None` if the last one is too recent.
    fn read(known: &mut HashMap<String, Self>, params: &Value) -> Option<Self> {
        let (token, value) = (params["token"].to_string(), &params["value"]);
        let text = |key: &str| value[key].as_str().unwrap_or_default().to_owned();
        let percent = value["percentage"].as_u64().map(|percent| percent.min(100) as u32);
        match value["kind"].as_str()? {
            "begin" => {
                let sent = Instant::now();
                let news = Self { title: text("title"), detail: text("message"), percent, done: false, sent };
                known.insert(token, news.clone());
                Some(news)
            }
            "report" => {
                let news = known.get_mut(&token).filter(|news| news.sent.elapsed() >= limits::PROGRESS_EVERY)?;
                (news.detail, news.percent, news.sent) = (text("message"), percent.or(news.percent), Instant::now());
                Some(news.clone())
            }
            "end" => Some(Self { detail: text("message"), percent: None, done: true, ..known.remove(&token)? }),
            _ => None,
        }
    }
}

async fn keep_errors(mut stderr: impl AsyncRead + Unpin, errors: Arc<Mutex<String>>) {
    let mut buffer = [0; 4096];
    while let Ok(count @ 1..) = stderr.read(&mut buffer).await {
        process::append_plain(&mut lock(&errors), &String::from_utf8_lossy(&buffer[..count]), 2000);
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn progress_is_sent_at_the_start_at_the_end_and_not_too_often() {
        let mut known = HashMap::new();
        let mut read = |value: Value| Progress::read(&mut known, &json!({"token": 1, "value": value}));
        let start = read(json!({"kind": "begin", "title": "Indexing", "percentage": 0})).unwrap();
        assert_eq!((start.title.as_str(), start.percent, start.done), ("Indexing", Some(0), false));
        assert!(read(json!({"kind": "report", "percentage": 10})).is_none());
        let end = read(json!({"kind": "end", "message": "done"})).unwrap();
        assert_eq!((end.title.as_str(), end.detail.as_str(), end.done), ("Indexing", "done", true));
        assert!(read(json!({"kind": "end"})).is_none());
    }
}
