//! The local socket between the engine and its clients: the windows, the bridge and the tools.
//!
//! A client calls [`keep`]. The connection then comes back by itself, and starts the engine if no
//! engine answers. The engine calls [`listen`].

mod client;
mod folder;
mod install;
mod opening;

use client::answers;
pub use client::{Event, Frames, connect, keep, window_drew, window_starts};
pub use folder::{FOLDER, FOLDER_VARIABLE, app_id, config_folder, log_taken, socket_path, state_folder, take_folders};
pub use install::{Install, PROGRAMS, Trial, dev_build, release_number};
pub use opening::{Opening, tell_opener};

use interprocess::local_socket::{GenericFilePath, Listener, ListenerOptions, Name, Stream, ToFsName as _};
use std::{
    fs::{File, TryLockError},
    io::{self, BufReader, Read, Write},
    path::Path,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

/// How long a new engine waits for the lock of an engine that ended. A program that the old engine starts at the moment
/// of its end has a copy of its files until it runs its own code.
const LOCK_WAIT: Duration = Duration::from_secs(2);
const ANSWER_WAIT: Duration = Duration::from_millis(500);

/// The version and the sources of this program. The window and the engine of one build have the same one.
pub const BUILD: &str = match option_env!("APP_BUILD") {
    Some(build) => build,
    None => concat!(env!("CARGO_PKG_VERSION"), "-dev"),
};

pub type Reader = BufReader<Half>;
pub type Writer = Half;

/// One of the two users of a connection. The connection closes with the last one.
pub struct Half(Arc<Stream>);

impl Read for Half {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        (&*self.0).read(buffer)
    }
}

impl Write for Half {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        (&*self.0).write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        (&*self.0).flush()
    }
}

fn name(path: &Path) -> io::Result<Name<'_>> {
    path.to_fs_name::<GenericFilePath>()
}

/// The state folder, taken by one engine.
pub struct Seat {
    pub listener: Listener,
    /// The engine keeps it until it stops. Another engine cannot take the folder while it exists.
    pub lock: File,
}

/// Takes this state folder and its socket. The result is `AddrInUse` if another engine has the folder.
pub fn listen(folder: &Path) -> io::Result<Seat> {
    folder::private(folder)?;
    let lock = File::options().create(true).write(true).truncate(false).open(folder.join("engine.lock"))?;
    let path = socket_path(folder);
    let start = Instant::now();
    loop {
        match lock.try_lock() {
            Ok(()) => break,
            Err(TryLockError::WouldBlock) if start.elapsed() < LOCK_WAIT && !answers(folder, ANSWER_WAIT) => {
                thread::sleep(Duration::from_millis(20));
            }
            Err(TryLockError::WouldBlock) => return Err(io::ErrorKind::AddrInUse.into()),
            Err(TryLockError::Error(error)) => return Err(error),
        }
    }
    if let Some(parent) = path.parent() {
        folder::private(parent)?;
    }
    match std::fs::remove_file(&path) {
        // An engine that crashed leaves its file.
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    Ok(Seat { listener: ListenerOptions::new().name(name(&path)?).create_sync()?, lock })
}

/// One thread can read while another thread writes.
pub fn split(stream: Stream) -> (Reader, Writer) {
    let stream = Arc::new(stream);
    (BufReader::with_capacity(64 * 1024, Half(stream.clone())), Half(stream))
}
