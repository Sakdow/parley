use crate::{
    brain::{self, Brain},
    bridge::Calls,
    checkpoints::Taken,
    code::Code,
    copies::{self, Copies},
    files::Files,
    forge::Desk,
    hub::Hub,
    known::Known,
    login::SignIn,
    memory::Memory,
    repos::Repos,
    rules::Loads,
    sessions::Sessions,
    tracker,
};
use core_logic::{Fact, State};
use git::Git;
use prompts::Prompts;
use protocol::{wire::FromEngine, *};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError, RwLock, RwLockReadGuard},
    time::Duration,
};
use store::{Blobs, Reader};
use tokio::{runtime::Handle, sync::watch};

pub type Shared = Arc<Engine>;

pub struct Options {
    /// The database, the logs, the outputs and the worktrees.
    pub folder: PathBuf,
    /// The settings and the texts that the user changed.
    pub config: PathBuf,
    /// The folder of the user: the skills and the rules of Claude Code, and the place of the repositories.
    pub home: PathBuf,
    /// The program that Claude Code starts for the hooks and for the tools of the app.
    pub bridge: PathBuf,
    /// Variables for `claude`, Git and the shells, for example the `PATH` of the login shell.
    pub env: Vec<(String, String)>,
    pub build: String,
    /// Keeps the token of the forge in a file of the state folder and not in the keyring of the system.
    pub token_file: bool,
    pub notify: bool,
}

/// All that the services share.
pub struct Engine {
    pub options: Options,
    pub started: Timestamp,
    pub brain: Brain,
    pub state: Arc<RwLock<State>>,
    pub hub: Arc<Hub>,
    pub known: Arc<Known>,
    pub blobs: Blobs,
    pub git: Git,
    pub sessions: Sessions,
    pub sign_in: SignIn,
    pub calls: Calls,
    pub forge: Desk,
    pub tracker: tracker::Desk,
    pub repos: Repos,
    pub copies: Copies,
    pub files: Files,
    pub taken: Taken,
    pub loads: Loads,
    pub code: Code,
    pub memory: Memory,
    pub prompts: Prompts,
    pub readers: Readers,
    /// For the threads that are not tasks: the connections and the watchers.
    pub tasks: Handle,
    pub stop: watch::Sender<Stop>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    No,
    WhenIdle,
    Now,
}

/// Connections to the database for the queries. A read never waits for a write.
pub struct Readers {
    pub path: PathBuf,
    pub free: Mutex<Vec<Reader>>,
}

impl Readers {
    pub fn with<T>(&self, read: impl FnOnce(&Reader) -> anyhow::Result<T>) -> Result<T, Refusal> {
        let free = || self.free.lock().unwrap_or_else(PoisonError::into_inner);
        let reader = free().pop();
        let reader = match reader {
            Some(reader) => reader,
            None => Reader::open(&self.path).map_err(failed)?,
        };
        let result = read(&reader);
        free().push(reader);
        result.map_err(failed)
    }
}

impl Engine {
    pub fn state(&self) -> RwLockReadGuard<'_, State> {
        brain::read(&self.state)
    }

    pub fn thread(&self, id: &ThreadId) -> Result<Thread, Refusal> {
        self.state().threads.get(id).cloned().ok_or_else(|| not_found("this thread does not exist"))
    }

    pub fn repo(&self, id: &RepoId) -> Result<Repo, Refusal> {
        self.state().repos.get(id).cloned().ok_or_else(|| not_found("this repository is not open"))
    }

    pub fn pull(&self, id: &PullId) -> Result<Pull, Refusal> {
        self.state().pulls.get(id).cloned().ok_or_else(|| not_found("this pull request is not known"))
    }

    /// The state forgets the finished turns, so an old turn comes from the database.
    pub fn turn(&self, id: &TurnId) -> Result<Turn, Refusal> {
        let known = self.state().turns.get(id).cloned();
        match known {
            Some(turn) => Ok(turn),
            None => self.readers.with(|reader| reader.turn(id))?.ok_or_else(|| not_found("this turn does not exist")),
        }
    }

    pub fn running_turn(&self, thread: &ThreadId) -> Option<Turn> {
        let state = self.state();
        state.turns.values().find(|turn| &turn.thread == thread && turn.state == TurnState::Running).cloned()
    }

    pub fn fault(&self, id: &FaultId) -> Result<Fault, Refusal> {
        self.state().faults.get(id).cloned().ok_or_else(|| not_found("this error is not known"))
    }

    /// The repository with this identifier. For a worktree, its path is the folder of the worktree.
    pub fn place(&self, id: &RepoId) -> Result<Repo, Refusal> {
        let repo = self.repo(&id.base())?;
        if let Some(place) = copies::place(self, &repo, id) {
            return place;
        }
        let cwd = id.worktree().and_then(|thread| self.state().threads.get(&thread)?.folder_of(&id.base()).cloned());
        match cwd {
            Some(path) => Ok(Repo { id: id.clone(), path, ..repo }),
            None => Ok(repo),
        }
    }

    /// A session started: its models go to the menus of the windows.
    pub fn show_models(&self, models: Vec<ClaudeModel>) {
        if self.known.set_models(models) {
            self.live(Live::Claude(self.known.claude()));
        }
    }

    /// Tells whether the credits start to pay.
    pub fn show_limits(&self, limits: Limits) -> bool {
        let now = Timestamp::now();
        let before = self.known.limits().map_or(LimitState::Open, |limits| limits.plan(now));
        let limits = self.known.set_limits(limits);
        let after = limits.plan(now);
        self.live(Live::Limits(limits));
        // The credits that start to pay do not start a thread: the user decides what they pay for.
        if matches!((before, after), (LimitState::Waits(_), LimitState::Open | LimitState::Back(_))) {
            self.brain.tell(Fact::LimitLifted);
        }
        matches!(after, LimitState::Paid(_)) && !matches!(before, LimitState::Paid(_))
    }

    pub fn ask_stop(&self, stop: Stop) {
        self.stop.send_if_modified(|now| {
            let change = *now != Stop::Now && *now != stop;
            if change {
                *now = stop;
            }
            change
        });
    }

    /// The stop that a client asks. `by` is the build that takes the data after this engine.
    pub fn ask_shutdown(&self, when_idle: bool, by: Option<String>) {
        if let Some(to) = by.filter(|_| when_idle) {
            self.live(Live::Handover { to });
        }
        self.ask_stop(if when_idle { Stop::WhenIdle } else { Stop::Now });
    }

    pub fn live(&self, live: Live) {
        self.hub.broadcast(&FromEngine::Live(live));
    }

    /// Tells the windows about a failure outside a command.
    /// Shows the failure to the user. The caller logs it as an error with its code, so it reaches the errors of the app.
    pub fn trouble(&self, thread: Option<ThreadId>, refusal: Refusal) {
        self.live(Live::Trouble { thread, refusal });
    }

    /// The repositories of a thread and where Claude works in each one. The first one is the folder where it starts.
    pub fn folders(&self, thread: &Thread) -> Vec<(Repo, PathBuf)> {
        let state = self.state();
        let repos = thread.repos().filter_map(|id| state.repos.get(id));
        repos
            .map(|repo| (repo.clone(), thread.folder_of(&repo.id).cloned().unwrap_or_else(|| repo.path.clone())))
            .collect()
    }
}

pub fn failed(error: impl Into<anyhow::Error>) -> Refusal {
    Refusal::new(RefusalCode::Failed, format!("{:#}", error.into()))
}

pub fn days(count: u32) -> Duration {
    Duration::from_secs(u64::from(count) * 24 * 3600)
}

pub fn not_found(detail: &str) -> Refusal {
    Refusal::new(RefusalCode::NotFound, detail)
}

/// Runs a call that blocks, away from the tasks.
pub async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    match tokio::task::spawn_blocking(work).await {
        Ok(result) => result,
        Err(error) => std::panic::resume_unwind(error.into_panic()),
    }
}
