use crate::{BUILD, Install, Reader, Writer, folder, name, socket_path, split};
use interprocess::local_socket::{Stream, prelude::*};
use protocol::{
    Live,
    wire::{self, ClientKind, FromEngine, ToEngine, VERSION},
};
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Sender},
    },
    thread::{self, Thread},
    time::{Duration, Instant},
};

/// How long an engine can take to answer after its start.
const START: Duration = Duration::from_secs(10);
const RETRY: Duration = Duration::from_millis(25);
const PAUSE: Duration = Duration::from_millis(500);
/// After some failures in a row, the next tries are this far apart.
const REST: Duration = Duration::from_secs(60);
/// The failures before this rest. An engine that does not answer counts for more, because it took `START`.
const QUICK_TRIES: u32 = 4;
const SLOW_TRY: u32 = 2;
/// What the engine says out of its log, before the log is open. The file has only the last start.
const LAST_WORDS: &str = "engine.err";
/// The longest reason that the user reads.
const REASON: usize = 400;
/// A version on trial goes back after this number of failed starts in a row: an engine that stops with an error, or a
/// window that stops before its first image.
const FAILED_STARTS: u32 = 2;

#[derive(Debug)]
pub enum Event {
    Connected,
    Frame(Box<FromEngine>),
    Lost,
    /// No engine of this build answers. `rests` is true once the next try is far away: [`Frames::claim`] makes one now.
    Failed {
        why: String,
        rests: bool,
    },
    /// The engine of `build` ends its work for this program. Then this program starts its own engine.
    Handover {
        build: String,
    },
    /// The engine of `build` has the data. [`Frames::claim`] takes them back.
    Elsewhere {
        build: String,
    },
    /// This version was on trial and its engine did not start. The launcher opens `version` again, and this program
    /// must end. It is the last event.
    WentBack {
        version: String,
    },
}

/// Why no engine of this build answers.
enum Silent {
    /// The engine that this program started stopped with an error. The text is what it said last.
    Stopped(String),
    Other(io::Error),
}

/// What an engine says first.
struct Welcome {
    version: u32,
    build: String,
}

impl Welcome {
    fn ours(&self) -> bool {
        self.version == VERSION && self.build == BUILD
    }
}

/// Opens one connection and says hello. It does not start the engine.
pub fn connect(folder: &Path, client: ClientKind) -> io::Result<(Reader, Writer)> {
    let (reader, writer, welcome) = hello(folder, client)?;
    if welcome.version != VERSION {
        let reason = format!("the engine speaks version {}", welcome.version);
        return Err(io::Error::new(io::ErrorKind::Unsupported, reason));
    }
    Ok((reader, writer))
}

fn hello(folder: &Path, client: ClientKind) -> io::Result<(Reader, Writer, Welcome)> {
    let path = socket_path(folder);
    let (mut reader, mut writer) = split(Stream::connect(name(&path)?)?);
    wire::write(&mut writer, &ToEngine::Hello { version: VERSION, client })?;
    match wire::read(&mut reader, &mut Vec::new())? {
        Some(FromEngine::Welcome { version, engine, .. }) => Ok((reader, writer, Welcome { version, build: engine })),
        _ => Err(io::ErrorKind::ConnectionAborted.into()),
    }
}

/// `true` if an engine answers on the socket of `folder` before `limit`, whatever its version.
pub(crate) fn answers(folder: &Path, limit: Duration) -> bool {
    let Ok(stream) = name(&socket_path(folder)).and_then(Stream::connect) else { return false };
    if stream.set_recv_timeout(Some(limit)).is_err() {
        return false;
    }
    let (mut reader, mut writer) = split(stream);
    wire::write(&mut writer, &ToEngine::Hello { version: VERSION, client: ClientKind::Tool }).is_ok()
        && matches!(wire::read(&mut reader, &mut Vec::new()), Ok(Some(FromEngine::Welcome { .. })))
}

/// Asks the engine of another build to stop after the turns that run, so that this build takes the data. The connection
/// stays open: the window that waits counts as a window of that engine, or the engine stops Claude when its own windows
/// close.
fn retire(folder: &Path) -> io::Result<(Reader, Writer)> {
    let (reader, mut writer, _) = hello(folder, ClientKind::Window)?;
    wire::write(&mut writer, &ToEngine::Shutdown { when_idle: true, by: Some(BUILD.into()) })?;
    Ok((reader, writer))
}

/// The frames for the engine. A clone sends to the same connection.
#[derive(Clone)]
pub struct Frames {
    sender: Sender<ToEngine>,
    /// The frames that are sent and not written yet.
    waiting: Arc<AtomicUsize>,
    claim: Arc<AtomicBool>,
    keeper: Thread,
}

impl Frames {
    /// Takes the data back from the engine of another build, which stops after the turns that run. Without an engine, it
    /// starts one now and not after the pause.
    pub fn claim(&self) {
        self.claim.store(true, Ordering::Release);
        self.keeper.unpark();
    }

    pub fn send(&self, frame: ToEngine) {
        self.waiting.fetch_add(1, Ordering::AcqRel);
        if self.sender.send(frame).is_err() {
            self.waiting.fetch_sub(1, Ordering::AcqRel);
        }
    }

    /// Waits until the frames sent before are written, or until `limit`. A program that quits calls it, so its last
    /// frames reach the engine.
    pub fn settle(&self, limit: Duration) -> bool {
        let start = Instant::now();
        while self.waiting.load(Ordering::Acquire) > 0 {
            if start.elapsed() >= limit {
                return false;
            }
            thread::sleep(Duration::from_millis(1));
        }
        true
    }
}

/// Keeps a connection for the life of the program. `on` receives the events on a thread of its own.
/// The result sends frames. A frame that leaves during a break is lost, and `on` receives `Lost`.
/// `greeting` leaves first on each connection, before `on` hears of it: the answers do not wait for the thread of `on`.
pub fn keep(
    folder: PathBuf,
    engine: PathBuf,
    greeting: impl Fn() -> Vec<ToEngine> + Send + 'static,
    on: impl Fn(Event) + Send + 'static,
) -> Frames {
    let (sender, frames) = mpsc::channel::<ToEngine>();
    let (writers, next_writer) = mpsc::channel::<Writer>();
    let waiting = Arc::<AtomicUsize>::default();
    let written = waiting.clone();
    thread::spawn(move || {
        let mut writer: Option<Writer> = None;
        for frame in frames {
            while let Ok(next) = next_writer.try_recv() {
                writer = Some(next);
            }
            if let Some(open) = &mut writer
                && let Err(error) = wire::write(open, &frame)
            {
                tracing::debug!(%error, "a frame did not leave");
                writer = None;
            }
            written.fetch_sub(1, Ordering::AcqRel);
        }
    });
    let claim = Arc::new(AtomicBool::new(true));
    let mut owner = Owner::new(claim.clone());
    let keeper = thread::spawn(move || {
        // The failures in a row, and the ones of an engine that stopped with an error.
        let (mut failed, mut stopped) = (0, 0);
        loop {
            let wait = owner.wait(&folder);
            // A close of this window, or a stop that the user asks, goes to the engine that ends.
            if let Some(writer) = owner.writer.take()
                && writers.send(writer).is_err()
            {
                return;
            }
            if let Some(wait) = wait {
                if owner.told.as_ref() != Some(&wait) {
                    on(match wait.clone() {
                        Wait::Handover(build) => Event::Handover { build },
                        Wait::Elsewhere(build) => Event::Elsewhere { build },
                    });
                    owner.told = Some(wait);
                }
                thread::sleep(PAUSE);
                continue;
            }
            owner.told = None;
            match open(&folder, &engine) {
                Ok((mut reader, mut writer, welcome)) if welcome.ours() => {
                    (failed, stopped) = (0, 0);
                    owner.connected();
                    for frame in greeting() {
                        if let Err(error) = wire::write(&mut writer, &frame) {
                            tracing::debug!(%error, "the greeting did not leave");
                        }
                    }
                    if writers.send(writer).is_err() {
                        return;
                    }
                    on(Event::Connected);
                    let mut line = Vec::new();
                    loop {
                        let read = tracing::debug_span!("link.read")
                            .in_scope(|| wire::read::<FromEngine>(&mut reader, &mut line));
                        match read {
                            Ok(Some(frame)) => {
                                if let FromEngine::Live(Live::Handover { to }) = &frame {
                                    owner.taken_by(to);
                                }
                                on(Event::Frame(Box::new(frame)));
                            }
                            Ok(None) => break,
                            Err(error) if error.kind() == io::ErrorKind::InvalidData => {
                                tracing::error!(code = "link.frame", %error, "A frame of the engine has an unknown format");
                            }
                            Err(_) => break,
                        }
                    }
                    owner.lost();
                }
                Ok(_) => continue,
                Err(Silent::Stopped(why)) => {
                    failed += 1;
                    stopped += 1;
                    tracing::warn!(stopped, why, "the engine stopped at its start");
                    if stopped >= FAILED_STARTS
                        && let Some(version) = go_back()
                    {
                        on(Event::WentBack { version });
                        return;
                    }
                    on(Event::Failed { why, rests: failed >= QUICK_TRIES });
                }
                Err(Silent::Other(error)) => {
                    stopped = 0;
                    failed += SLOW_TRY;
                    tracing::warn!(%error, "no engine answers");
                    on(Event::Failed { why: error.to_string(), rests: failed >= QUICK_TRIES });
                }
            }
            on(Event::Lost);
            // `Frames::claim` ends the pause.
            thread::park_timeout(if failed >= QUICK_TRIES { REST } else { PAUSE });
        }
    });
    Frames { sender, waiting, claim, keeper: keeper.thread().clone() }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Wait {
    Handover(String),
    Elsewhere(String),
}

/// Who has the data. A window takes them at its start, when the user asks, and when they are free again. A window
/// whose engine hands them over waits, so two builds never take them from each other without end.
struct Owner {
    claim: Arc<AtomicBool>,
    /// The build that took the data from this window, and when its engine ended.
    taker: Option<(String, Instant)>,
    /// This window saw the engine of the taker. When no engine answers after it, the data are free.
    seen: bool,
    /// The engine that this window asked to stop. It asks one time.
    retired: Option<String>,
    /// The connection to the engine that ends. See [`retire`].
    held: Option<Reader>,
    writer: Option<Writer>,
    told: Option<Wait>,
}

impl Owner {
    fn new(claim: Arc<AtomicBool>) -> Self {
        Self { claim, taker: None, seen: false, retired: None, held: None, writer: None, told: None }
    }

    /// What this window waits for, or `None` when it can connect to its own engine or start one.
    fn wait(&mut self, folder: &Path) -> Option<Wait> {
        let claims = self.claim.load(Ordering::Acquire);
        if claims {
            self.taker = None;
        }
        match hello(folder, ClientKind::Tool).ok().map(|(_, _, welcome)| welcome) {
            Some(welcome) if welcome.ours() => None,
            Some(other) if claims => {
                if self.retired.as_ref() != Some(&other.build) {
                    tracing::info!(build = other.build, "the engine has another build, so it stops after its work");
                    match retire(folder) {
                        Ok((reader, writer)) => {
                            self.retired = Some(other.build.clone());
                            (self.held, self.writer) = (Some(reader), Some(writer));
                        }
                        Err(error) => tracing::debug!(%error, "the engine of another build did not get the stop"),
                    }
                }
                Some(Wait::Handover(other.build))
            }
            Some(other) => {
                self.seen = true;
                Some(Wait::Elsewhere(other.build))
            }
            None if claims => None,
            None => match &self.taker {
                Some((build, ended)) if !self.seen && ended.elapsed() < START => Some(Wait::Elsewhere(build.clone())),
                _ => {
                    self.claim.store(true, Ordering::Release);
                    None
                }
            },
        }
    }

    fn connected(&mut self) {
        self.retired = None;
        self.held = None;
        self.seen = false;
    }

    fn taken_by(&mut self, build: &str) {
        self.claim.store(false, Ordering::Release);
        self.taker = Some((build.to_owned(), Instant::now()));
    }

    fn lost(&mut self) {
        if let Some((_, ended)) = &mut self.taker {
            *ended = Instant::now();
        }
    }
}

fn open(folder: &Path, engine: &Path) -> Result<(Reader, Writer, Welcome), Silent> {
    if let Ok(found) = hello(folder, ClientKind::Window) {
        return Ok(found);
    }
    let start_engine = || {
        start(folder, engine).map_err(|error| {
            Silent::Other(io::Error::new(error.kind(), format!("{} does not start: {error}", engine.display())))
        })
    };
    let mut child = start_engine()?;
    let limit = Instant::now() + START;
    let opened = loop {
        let error = match hello(folder, ClientKind::Window) {
            Ok(found) => break Ok(found),
            Err(error) => error,
        };
        match child.try_wait() {
            Ok(Some(status)) if !status.success() => {
                let said = last_words(folder).unwrap_or_else(|| format!("The engine stopped with {status}"));
                break Err(Silent::Stopped(said));
            }
            _ if Instant::now() > limit => {
                tracing::debug!(%error, "the engine is silent");
                let why = format!("The engine did not answer in {} seconds", START.as_secs());
                break Err(Silent::Other(io::Error::new(io::ErrorKind::TimedOut, why)));
            }
            // The engine before it still had the folder while it ended its programs.
            Ok(Some(_)) => child = start_engine()?,
            _ => {}
        }
        thread::sleep(RETRY);
    };
    thread::spawn(move || child.wait());
    opened
}

/// The last line that the engine wrote out of its log: the reason of a start that failed.
fn last_words(folder: &Path) -> Option<String> {
    let said = fs::read(folder.join(LAST_WORDS)).ok()?;
    let said = String::from_utf8_lossy(&said);
    let line = said.lines().rev().map(str::trim).find(|line| !line.is_empty())?;
    Some(line.chars().take(REASON).collect())
}

/// A window of this version starts. `true` if this version is on trial and its last windows stopped before their first
/// image: the launcher now opens the version before it, and this window must open that version and end.
pub fn window_starts() -> bool {
    let Some(install) = Install::here() else { return false };
    match install.count_start(BUILD) {
        Ok(Some(starts)) if starts > FAILED_STARTS => go_back().is_some(),
        Ok(_) => false,
        Err(error) => {
            tracing::warn!(%error, "a window that stops at its start cannot make this version go back");
            false
        }
    }
}

/// The window drew its first image, so its next starts on trial count from zero.
pub fn window_drew() {
    if let Some(install) = Install::here()
        && let Err(error) = install.window_drew()
    {
        tracing::warn!(%error, "the next starts of the window count the ones before");
    }
}

/// The version on trial is this one and it does not start, so the launcher opens the version before it.
fn go_back() -> Option<String> {
    let install = Install::here()?;
    let trial = install.trial().filter(|trial| trial.version == BUILD)?;
    match install.go_back(&trial) {
        Ok(()) => {
            tracing::warn!(version = trial.version, previous = trial.previous, "the new version did not start");
            Some(trial.previous)
        }
        Err(error) => {
            tracing::warn!(%error, "the app cannot go back to the version before this one");
            None
        }
    }
}

/// The engine has a process group of its own, so the end of the window does not stop it. If two
/// windows start an engine at the same time, the second engine sees the first one and stops.
fn start(state: &Path, engine: &Path) -> io::Result<Child> {
    folder::private(state)?;
    let mut command = Command::new(engine);
    let words = fs::File::create(state.join(LAST_WORDS)).map_or_else(
        |error| {
            tracing::debug!(%error, "nobody will read what the engine says before its log");
            Stdio::null()
        },
        Stdio::from,
    );
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(words);
    // An engine without the variable takes the folders of the system, and its settings go to the folder of the settings.
    if state != folder::state_folder() {
        command.env(folder::FOLDER_VARIABLE, state);
    }
    // Only the next window reads it. The engine and its programs, Claude among them, do not get it.
    command.env_remove(crate::opening::OPENER_VARIABLE);
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    command.spawn()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_engine_that_stops_with_an_error_is_known_before_the_wait_ends() {
        let folder = tempfile::tempdir().unwrap();
        let started = Instant::now();
        let Err(Silent::Stopped(why)) = open(folder.path(), Path::new("false")) else { panic!("it stops") };
        assert!(why.starts_with("The engine stopped with exit status"), "{why}");
        assert!(started.elapsed() < START);
    }

    #[test]
    fn a_program_that_is_not_there_is_the_reason() {
        let folder = tempfile::tempdir().unwrap();
        let Err(Silent::Other(why)) = open(folder.path(), Path::new("/nowhere/engine")) else { panic!("no program") };
        assert!(why.to_string().starts_with("/nowhere/engine does not start: "), "{why}");
    }

    #[test]
    #[cfg(unix)]
    fn an_engine_that_does_not_start_says_why_then_waits_for_the_user() {
        use std::os::unix::fs::PermissionsExt as _;
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("engine");
        fs::write(&program, "#!/bin/sh\necho 'first line' >&2\necho 'the database is read only' >&2\nexit 1\n")
            .unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        let (sender, events) = mpsc::channel();
        let send = move |event| drop(sender.send(event));
        let frames = keep(folder.path().into(), program, Vec::new, send);
        let failure = |wait| {
            let next = std::iter::from_fn(|| events.recv_timeout(wait).ok());
            next.into_iter().find_map(|event| match event {
                Event::Failed { why, rests } => Some((why, rests)),
                _ => None,
            })
        };
        let tries: Vec<_> = (0..QUICK_TRIES).filter_map(|_| failure(START)).collect();
        assert!(tries.iter().all(|(why, _)| why == "the database is read only"), "{tries:?}");
        assert_eq!(tries.iter().filter(|(_, rests)| *rests).count(), 1, "{tries:?}");
        assert_eq!(failure(PAUSE * 4), None, "the next try is far away");
        frames.claim();
        assert_eq!(failure(START).map(|(_, rests)| rests), Some(true), "the user asks for a try now");
    }

    #[cfg(unix)]
    #[test]
    fn an_engine_that_finds_the_folder_taken_starts_again() {
        use std::os::unix::fs::PermissionsExt as _;
        let folder = tempfile::tempdir().unwrap();
        let engine = folder.path().join("engine");
        // The first start ends as when another engine has the folder. The second one shows that it came.
        std::fs::write(&engine, "#!/bin/sh\n[ -e \"$0.once\" ] && exit 1\ntouch \"$0.once\"\n").unwrap();
        std::fs::set_permissions(&engine, std::fs::Permissions::from_mode(0o755)).unwrap();
        let started = Instant::now();
        assert!(matches!(open(folder.path(), &engine), Err(Silent::Stopped(_))));
        assert!(started.elapsed() < START);
    }
}
