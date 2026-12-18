use crate::{BUILD, Reader, Writer, folder, name, socket_path, split};
use interprocess::local_socket::{Stream, prelude::*};
use protocol::wire::{self, ClientKind, FromEngine, ToEngine, VERSION};
use std::{
    io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Sender},
    },
    thread,
    time::{Duration, Instant},
};

/// How long an engine can take to answer after its start.
const START: Duration = Duration::from_secs(10);
const RETRY: Duration = Duration::from_millis(25);
const PAUSE: Duration = Duration::from_millis(500);

#[derive(Debug)]
pub enum Event {
    Connected,
    Frame(Box<FromEngine>),
    Lost,
    /// An engine of another version ends its work. The connection comes with the next engine.
    Outdated,
}

/// Opens one connection and says hello. It does not start the engine.
pub fn connect(folder: &Path, client: ClientKind) -> io::Result<(Reader, Writer)> {
    hello(folder, client).map(|(reader, writer, _)| (reader, writer))
}

/// The last value is the build of the engine.
fn hello(folder: &Path, client: ClientKind) -> io::Result<(Reader, Writer, String)> {
    let path = socket_path(folder);
    let (mut reader, mut writer) = split(Stream::connect(name(&path)?)?);
    wire::write(&mut writer, &ToEngine::Hello { version: VERSION, client })?;
    match wire::read(&mut reader, &mut Vec::new())? {
        Some(FromEngine::Welcome { version: VERSION, engine, .. }) => Ok((reader, writer, engine)),
        Some(FromEngine::Welcome { version, .. }) => {
            Err(io::Error::new(io::ErrorKind::Unsupported, format!("the engine speaks version {version}")))
        }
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

/// Asks an engine of another version to stop after the turns that run.
fn retire(folder: &Path) -> io::Result<()> {
    let (mut reader, mut writer) = split(Stream::connect(name(&socket_path(folder))?)?);
    wire::write(&mut writer, &ToEngine::Hello { version: VERSION, client: ClientKind::Window })?;
    wire::read::<FromEngine>(&mut reader, &mut Vec::new())?;
    wire::write(&mut writer, &ToEngine::Shutdown { when_idle: true })
}

/// The frames for the engine. A clone sends to the same connection.
#[derive(Clone)]
pub struct Frames {
    sender: Sender<ToEngine>,
    /// The frames that are sent and not written yet.
    waiting: Arc<AtomicUsize>,
}

impl Frames {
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
    thread::spawn(move || {
        // Two windows of two builds would replace the engine of each other without end.
        let mut replaced: Vec<String> = Vec::new();
        loop {
            match open(&folder, &engine) {
                Ok((mut reader, mut writer, build)) => {
                    if build != BUILD && !replaced.contains(&build) {
                        tracing::info!(build, "the engine has another build, so it stops after its work");
                        let _ = wire::write(&mut writer, &ToEngine::Shutdown { when_idle: true });
                        replaced.push(build);
                    }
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
                            Ok(Some(frame)) => on(Event::Frame(Box::new(frame))),
                            Ok(None) => break,
                            Err(error) if error.kind() == io::ErrorKind::InvalidData => {
                                tracing::error!(code = "link.frame", %error, "A frame of the engine has an unknown format");
                            }
                            Err(_) => break,
                        }
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::Unsupported => {
                    if let Err(error) = retire(&folder) {
                        tracing::debug!(%error, "the engine of another version is gone");
                    }
                    on(Event::Outdated);
                    thread::sleep(PAUSE);
                    continue;
                }
                Err(error) => tracing::warn!(%error, "no engine answers"),
            }
            on(Event::Lost);
            thread::sleep(PAUSE);
        }
    });
    Frames { sender, waiting }
}

fn open(folder: &Path, engine: &Path) -> io::Result<(Reader, Writer, String)> {
    match hello(folder, ClientKind::Window) {
        Err(error) if error.kind() != io::ErrorKind::Unsupported => {}
        found => return found,
    }
    start(folder, engine)?;
    let limit = Instant::now() + START;
    loop {
        match hello(folder, ClientKind::Window) {
            Ok(open) => return Ok(open),
            Err(error) if Instant::now() > limit || error.kind() == io::ErrorKind::Unsupported => return Err(error),
            Err(_) => thread::sleep(RETRY),
        }
    }
}

/// The engine has a process group of its own, so the end of the window does not stop it. If two
/// windows start an engine at the same time, the second engine sees the first one and stops.
fn start(state: &Path, engine: &Path) -> io::Result<()> {
    folder::private(state)?;
    let mut command = Command::new(engine);
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // An engine without the variable takes the folders of the system, and its settings go to the folder of the settings.
    if state != folder::state_folder() {
        command.env(folder::FOLDER_VARIABLE, state);
    }
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command.spawn()?;
    thread::spawn(move || child.wait());
    Ok(())
}
