//! The real program with a false Claude Code, a home folder of its own and the windows that a test opens.

use fake_claude::{Fake, Scenario};
use protocol::{
    replica::Replica,
    wire::{self, ClientKind, FromEngine, ToEngine},
    *,
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command as Program, Output, Stdio},
    sync::mpsc::{Receiver, RecvTimeoutError, channel},
    time::{Duration, Instant},
};
use tempfile::TempDir;

/// A busy computer compiles and tests at the same time.
pub const LONG: Duration = Duration::from_secs(20);
/// The time between two looks at what no message tells.
const LOOK: Duration = Duration::from_millis(50);

pub struct App {
    folder: TempDir,
    pub claude: Fake,
    engine: Option<Child>,
}

impl App {
    /// The engine reads the gauges only after a turn, and it knows the models of the fake. So each `claude` process
    /// belongs to the story of the test.
    pub fn new(scenario: Scenario) -> Self {
        Self::with_settings(scenario, Some(r#"{ "claude": { "limits_mins": 0 } }"#))
    }

    /// `settings` is the settings file that the engine finds when it starts. Without it, the engine writes its own.
    pub fn with_settings(scenario: Scenario, settings: Option<&str>) -> Self {
        let folder = tempfile::tempdir().unwrap();
        for name in ["home", "bin", "state", "repos", "state/config"] {
            fs::create_dir(folder.path().join(name)).unwrap();
        }
        if let Some(settings) = settings {
            fs::write(folder.path().join("state/config/settings.json"), settings).unwrap();
        }
        let models = serde_json::json!({ "version": fake_claude::VERSION, "models": [] });
        fs::write(folder.path().join("state/models.json"), models.to_string()).unwrap();
        std::os::unix::fs::symlink(fake_claude::bin_path(), folder.path().join("bin/claude")).unwrap();
        fs::write(
            folder.path().join("home/.gitconfig"),
            "[user]\n\tname = Dev\n\temail = dev@localhost\n[init]\n\tdefaultBranch = main\n",
        )
        .unwrap();
        let mut app = Self { folder, claude: Fake::new(&scenario), engine: None };
        app.start();
        app
    }

    /// What the next `claude` process does. A scenario with absolute paths needs the folder of the test.
    pub fn play(&self, scenario: &Scenario) {
        let (_, file) = self.claude.env().into_iter().find(|(name, _)| name == fake_claude::SCENARIO_VAR).unwrap();
        fs::write(file, serde_json::to_vec(scenario).unwrap()).unwrap();
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    pub fn state(&self) -> PathBuf {
        self.path("state")
    }

    pub fn program(&self, name: impl AsRef<std::ffi::OsStr>) -> Program {
        let mut program = Program::new(name);
        let path = format!("{}:{}", self.path("bin").display(), std::env::var("PATH").unwrap());
        program
            .env("PATH", path)
            .env("HOME", self.path("home"))
            // With no `.zshrc` in the home folder, `zsh` asks questions before it reads a command.
            .env("SHELL", "/bin/bash")
            .env("APP_STATE", self.state())
            .env("APP_TOKEN_FILE", "1")
            .env("APP_QUIET", "1")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            // Git reads the identity of the test in its home folder, never the one of the computer.
            .env_remove("GIT_CONFIG_GLOBAL")
            .env_remove("GIT_COMMITTER_NAME")
            .env_remove("GIT_COMMITTER_EMAIL")
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("XDG_DATA_HOME")
            .env_remove("XDG_STATE_HOME")
            .envs(self.claude.env());
        program
    }

    pub fn engine(&self) -> Program {
        self.program(env!("CARGO_BIN_EXE_engine"))
    }

    pub fn start(&mut self) {
        self.start_with(&[]);
    }

    /// The same, with these variables, such as the time zone of the user.
    pub fn start_with(&mut self, variables: &[(&str, &str)]) {
        let log = fs::File::options().create(true).append(true).open(self.path("engine.log")).unwrap();
        let mut engine = self.engine();
        engine.envs(variables.iter().copied());
        engine.stdin(Stdio::null()).stdout(Stdio::null()).stderr(log);
        self.engine = Some(engine.spawn().unwrap());
        until("the engine answers", || {
            if let Some(status) = self.engine.as_mut().unwrap().try_wait().unwrap() {
                panic!("the engine ended with {status} before it answered");
            }
            link::connect(&self.state(), ClientKind::Tool).ok()
        });
    }

    pub fn pid(&self) -> u32 {
        self.engine.as_ref().unwrap().id()
    }

    /// The engine has no time to save anything.
    pub fn kill(&mut self) {
        let mut engine = self.engine.take().unwrap();
        engine.kill().unwrap();
        engine.wait().unwrap();
    }

    /// `true` if the engine ends by itself.
    pub fn ends(&mut self) -> bool {
        let start = Instant::now();
        while start.elapsed() < LONG {
            if self.engine.as_mut().unwrap().try_wait().unwrap().is_some() {
                self.engine = None;
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    /// The texts that Claude received, from the oldest.
    pub fn asked(&self) -> Vec<String> {
        let text = |message: serde_json::Value| {
            let content = &message.get("message")?["content"];
            Some(content.as_str().or_else(|| content[0]["text"].as_str())?.to_string())
        };
        self.claude.received().into_iter().filter_map(text).collect()
    }

    pub fn window(&self) -> Window {
        Window::open(&self.state())
    }

    pub fn git(&self, folder: &Path, args: &[&str]) -> String {
        let Output { status, stdout, stderr } = self.program("git").args(args).current_dir(folder).output().unwrap();
        assert!(status.success(), "git {args:?}: {}", String::from_utf8_lossy(&stderr));
        String::from_utf8(stdout).unwrap().trim().to_string()
    }

    /// A repository with one commit.
    pub fn repo(&self, name: &str, files: &[(&str, &str)]) -> PathBuf {
        let folder = self.path("repos").join(name);
        fs::create_dir_all(&folder).unwrap();
        self.git(&folder, &["init", "-q"]);
        for (path, text) in files {
            let file = folder.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        self.git(&folder, &["add", "-A"]);
        self.git(&folder, &["commit", "-q", "-m", "feat: start"]);
        folder
    }
}

impl Drop for App {
    fn drop(&mut self) {
        if let Some(mut engine) = self.engine.take() {
            let slice = format!("{}-{}.slice", link::FOLDER, engine.id());
            let _ = engine.kill();
            let _ = engine.wait();
            // The programs of a test do not stay after it.
            let _ = Program::new("systemctl").args(["--user", "--no-block", "stop", &slice]).output();
        }
        if std::thread::panicking() {
            let logs = fs::read_dir(self.state()).into_iter().flatten().flatten().map(|entry| entry.path());
            let logs = logs.filter(|path| path.extension().is_some_and(|extension| extension == "jsonl"));
            for log in logs.chain([self.path("engine.log")]) {
                let text = fs::read_to_string(&log).unwrap_or_default();
                let last: Vec<&str> = text.lines().rev().take(40).collect();
                eprintln!("--- {}", log.display());
                last.iter().rev().for_each(|line| eprintln!("{line}"));
            }
        }
    }
}

pub fn until<T>(what: &str, mut read: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = read() {
            return value;
        }
        assert!(start.elapsed() < LONG, "{what}: nothing after {LONG:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A window as the engine sees it: a connection and a copy of the state.
pub struct Window {
    writer: link::Writer,
    frames: Receiver<FromEngine>,
    pub replica: Replica,
    pub live: Vec<Live>,
    answers: Vec<FromEngine>,
}

impl Window {
    pub fn open(state: &Path) -> Self {
        let (mut reader, writer) = link::connect(state, ClientKind::Window).unwrap();
        let (sender, frames) = channel();
        std::thread::spawn(move || {
            let mut line = Vec::new();
            while let Ok(Some(frame)) = wire::read(&mut reader, &mut line) {
                if sender.send(frame).is_err() {
                    return;
                }
            }
        });
        let mut window = Self { writer, frames, replica: Replica::default(), live: Vec::new(), answers: Vec::new() };
        let Reply::Snapshot(snapshot) = window.ask(Query::Snapshot).unwrap() else { panic!("no snapshot") };
        let seq = snapshot.seq;
        window.replica.load(*snapshot);
        window.tell(ToEngine::Follow { seq });
        window
    }

    pub fn tell(&mut self, frame: ToEngine) {
        wire::write(&mut self.writer, &frame).unwrap();
    }

    fn take(&mut self, frame: FromEngine) {
        match frame {
            FromEngine::Changes { seq, changes } => {
                assert!(seq > self.replica.seq, "the changes come in their order");
                self.replica.seq = seq;
                for change in changes {
                    self.replica.apply(change);
                }
            }
            FromEngine::Live(live) => {
                self.replica.apply_live(&live);
                self.live.push(live);
            }
            other => self.answers.push(other),
        }
    }

    /// Waits for the state, for a live message or for what a false program wrote, which sends no message.
    pub fn until<T>(&mut self, what: &str, read: impl Fn(&Self) -> Option<T>) -> T {
        let start = Instant::now();
        loop {
            if let Some(value) = read(self) {
                return value;
            }
            match self.frames.recv_timeout(LOOK.min(LONG.saturating_sub(start.elapsed()))) {
                Ok(frame) => self.take(frame),
                Err(RecvTimeoutError::Timeout) if start.elapsed() < LONG => {}
                Err(RecvTimeoutError::Timeout) => panic!("{what}: nothing after {LONG:?}\n{}", self.describe()),
                Err(RecvTimeoutError::Disconnected) => panic!("{what}: the engine left\n{}", self.describe()),
            }
        }
    }

    fn describe(&self) -> String {
        let threads: Vec<_> = self.replica.threads.values().map(|t| (&t.title, &t.status, &t.activity)).collect();
        let turns: Vec<_> =
            self.replica.open.values().flat_map(|o| o.turns.values()).map(|t| (&t.text, &t.state)).collect();
        let troubles: Vec<_> = self.live.iter().filter(|live| matches!(live, Live::Trouble { .. })).collect();
        format!("threads {threads:#?}\nturns {turns:#?}\ntroubles {troubles:#?}")
    }

    pub fn command(&mut self, command: Command) -> Result<(), Refusal> {
        self.command_as(CommandId::new(), command)
    }

    pub fn command_as(&mut self, id: CommandId, command: Command) -> Result<(), Refusal> {
        self.tell(ToEngine::Command { id: id.clone(), command });
        self.until("the answer to a command", |window| {
            window.answers.iter().find_map(|frame| match frame {
                FromEngine::Ack { id: known, result } if *known == id => Some(result.clone()),
                _ => None,
            })
        })
    }

    pub fn ask(&mut self, query: Query) -> Result<Reply, Refusal> {
        let id = RequestId::new();
        self.tell(ToEngine::Query { id: id.clone(), query });
        let at = self.until("the answer to a query", |window| {
            window.answers.iter().position(|frame| matches!(frame, FromEngine::Reply { id: known, .. } if *known == id))
        });
        match self.answers.remove(at) {
            FromEngine::Reply { result, .. } => result,
            _ => unreachable!("the position is the one of a reply"),
        }
    }

    pub fn workspace(&mut self, name: &str, repos: &[&Path]) -> WorkspaceId {
        self.command(Command::CreateWorkspace { name: name.into(), roots: Vec::new() }).unwrap();
        let id = self.until("the workspace", |window| {
            window.replica.workspaces.values().find(|w| w.name == name).map(|w| w.id.clone())
        });
        for path in repos {
            self.command(Command::AddRepo { workspace: id.clone(), path: path.to_path_buf() }).unwrap();
        }
        let count = repos.len();
        self.until("the repositories", |window| (window.replica.workspaces[&id].repos.len() == count).then_some(()));
        id
    }

    pub fn repo(&self, name: &str) -> RepoId {
        self.replica.repos.values().find(|repo| repo.name == name).map(|repo| repo.id.clone()).unwrap()
    }

    pub fn thread(&mut self, workspace: &WorkspaceId, subjects: Vec<Subject>) -> ThreadId {
        let id = ThreadId::new();
        let new = NewThread {
            id: id.clone(),
            workspace: workspace.clone(),
            subjects,
            mode: Mode::Auto,
            model: None,
            effort: None,
        };
        self.command(Command::CreateThread(new)).unwrap();
        self.show(&id);
        id
    }

    /// Reads the thread like a window that opens it.
    pub fn show(&mut self, thread: &ThreadId) {
        let query = Query::Thread { thread: thread.clone(), before: None, limit: 50 };
        let Reply::Thread(page) = self.ask(query).unwrap() else { panic!("no thread") };
        self.replica.load_thread(*page);
    }

    pub fn send(&mut self, thread: &ThreadId, text: &str) -> TurnId {
        self.send_when(thread, text, SendWhen::Now)
    }

    pub fn send_when(&mut self, thread: &ThreadId, text: &str, when: SendWhen) -> TurnId {
        let turn = TurnId::new();
        let outgoing =
            Outgoing { thread: thread.clone(), turn: turn.clone(), text: text.into(), attachments: Vec::new(), when };
        self.command(Command::Send(outgoing)).unwrap();
        turn
    }

    pub fn turn(&self, thread: &ThreadId, turn: &TurnId) -> Option<&Turn> {
        self.replica.open.get(thread)?.turns.values().find(|known| known.id == *turn)
    }

    /// Waits for the end of the turn and gives it.
    pub fn end(&mut self, thread: &ThreadId, turn: &TurnId) -> Turn {
        self.until("the end of the turn", |window| {
            window.turn(thread, turn).filter(|turn| !turn.state.is_open()).cloned()
        })
    }

    pub fn status(&mut self, thread: &ThreadId, status: ThreadStatus) {
        self.until(&format!("the status {status:?}"), |window| {
            (window.replica.threads.get(thread)?.status == status).then_some(())
        });
    }

    /// What Claude said and did in a turn, in one line for each step.
    pub fn story(&self, thread: &ThreadId, turn: &TurnId) -> Vec<String> {
        let words = |step: &Step| match &step.body {
            StepBody::Say { text, .. } => format!("say {text}"),
            StepBody::Think { text, .. } => format!("think {text}"),
            StepBody::Tool(tool) => format!("{:?} {} {:?}", tool.verb, tool.target, tool.state),
            StepBody::Raw { kind, .. } => format!("raw {kind}"),
        };
        self.replica.open[thread].steps_of(turn).map(words).collect()
    }

    /// The question that waits for the user in this thread.
    pub fn question(&mut self, thread: &ThreadId) -> Decision {
        self.until("a question", |window| window.replica.next_decision(thread).cloned())
    }

    pub fn decide(&mut self, decision: &DecisionId, answer: Answer) -> Result<(), Refusal> {
        self.command(Command::Decide { decision: decision.clone(), answer })
    }
}
