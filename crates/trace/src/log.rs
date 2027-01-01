use protocol::{FaultId, FaultReport, Process};
use serde::Serialize;
use std::{
    cell::Cell,
    collections::HashMap,
    fmt,
    fs::{self, File, OpenOptions},
    io::{self, BufWriter, Write as _},
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    time::{Duration, Instant},
};
use tracing::field::{Field, Visit};

const FILE_BYTES: u64 = 10 * 1024 * 1024;
const FILES: usize = 5;
const GROUP: Duration = Duration::from_secs(1);

/// The values of a span or of an event.
#[derive(Debug, Default, Serialize)]
#[serde(transparent)]
pub struct Fields(Vec<(&'static str, String)>);

impl Fields {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.iter().find(|(key, _)| *key == name).map(|(_, value)| value.as_str())
    }

    /// `name=value` for the flight recorder.
    pub fn line(&self) -> String {
        self.0.iter().map(|(key, value)| format!("{key}={value}")).collect::<Vec<_>>().join(" ")
    }

    fn set(&mut self, field: &Field, value: String) {
        self.0.retain(|(key, _)| *key != field.name());
        self.0.push((field.name(), value));
    }
}

impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.set(field, format!("{value:?}"));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.set(field, value.to_string());
    }
}

#[derive(Serialize)]
pub struct Line<'a> {
    pub at: i64,
    pub level: &'a str,
    pub target: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    #[serde(skip_serializing_if = "<[String]>::is_empty")]
    pub spans: &'a [String],
    pub fields: &'a Fields,
}

/// The name of the log of a process, without its extension.
pub fn file_name(process: Process) -> &'static str {
    match process {
        Process::Window => "window",
        Process::Engine => "engine",
        Process::Bridge => "bridge",
    }
}

enum Work {
    Line(Vec<u8>),
    Fault(Box<FaultReport>),
    Flush(Sender<()>),
}

/// Writes the log on its own thread, so a slow disk never stops a frame.
pub struct Worker(Sender<Work>);

thread_local! {
    static IS_WORKER: Cell<bool> = const { Cell::new(false) };
}

/// What the worker logs goes nowhere. If not, an error of the log writes to the log without end.
pub fn is_worker() -> bool {
    IS_WORKER.get()
}

impl Worker {
    pub fn start(folder: &Path, process: Process, faults: Box<dyn FnMut(FaultReport) + Send>) -> io::Result<Self> {
        let file = LogFile::open(folder, file_name(process))?;
        let (send, receive) = channel();
        std::thread::Builder::new().name("trace".into()).spawn(move || run(receive, file, faults))?;
        Ok(Self(send))
    }

    pub fn line(&self, line: Line) {
        if let Ok(mut bytes) = serde_json::to_vec(&line) {
            bytes.push(b'\n');
            let _ = self.0.send(Work::Line(bytes));
        }
    }

    pub fn fault(&self, report: FaultReport) {
        let _ = self.0.send(Work::Fault(Box::new(report)));
    }

    pub fn flush(&self) {
        let (done, wait) = channel();
        if self.0.send(Work::Flush(done)).is_ok() {
            let _ = wait.recv_timeout(Duration::from_secs(2));
        }
    }
}

struct Group {
    sent_at: Instant,
    next: Option<FaultReport>,
}

fn run(receive: Receiver<Work>, mut file: LogFile, mut faults: Box<dyn FnMut(FaultReport) + Send>) {
    IS_WORKER.set(true);
    let mut groups: HashMap<FaultId, Group> = HashMap::new();
    loop {
        match receive.recv_timeout(GROUP) {
            Ok(Work::Line(bytes)) => file.write(&bytes),
            Ok(Work::Fault(report)) => match groups.get_mut(&report.id()) {
                Some(group) => {
                    let count = group.next.as_ref().map_or(0, |next| next.count) + report.count;
                    group.next = Some(FaultReport { count, ..*report });
                }
                None => {
                    groups.insert(report.id(), Group { sent_at: Instant::now(), next: None });
                    faults(*report);
                }
            },
            Ok(Work::Flush(done)) => {
                groups.values_mut().filter_map(|group| group.next.take()).for_each(&mut faults);
                file.flush();
                let _ = done.send(());
            }
            Err(RecvTimeoutError::Timeout) => file.flush(),
            Err(RecvTimeoutError::Disconnected) => return,
        }
        groups.retain(|_, group| {
            if group.sent_at.elapsed() < GROUP {
                return true;
            }
            group.sent_at = Instant::now();
            group.next.take().map(&mut faults).is_some()
        });
    }
}

struct LogFile {
    folder: PathBuf,
    name: &'static str,
    out: BufWriter<File>,
    size: u64,
}

impl LogFile {
    fn open(folder: &Path, name: &'static str) -> io::Result<Self> {
        let path = folder.join(format!("{name}.jsonl"));
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        let size = file.metadata()?.len();
        Ok(Self { folder: folder.into(), name, out: BufWriter::new(file), size })
    }

    fn write(&mut self, bytes: &[u8]) {
        if self.size > FILE_BYTES {
            self.rotate();
        }
        self.size += bytes.len() as u64;
        let _ = self.out.write_all(bytes);
    }

    fn rotate(&mut self) {
        self.flush();
        let old = |index: usize| self.folder.join(format!("{}.{index}.jsonl", self.name));
        for index in (1..FILES - 1).rev() {
            let _ = fs::rename(old(index), old(index + 1));
        }
        let _ = fs::rename(self.folder.join(format!("{}.jsonl", self.name)), old(1));
        if let Ok(file) = Self::open(&self.folder, self.name) {
            *self = file;
        }
    }

    fn flush(&mut self) {
        let _ = self.out.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_keeps_a_fixed_number_of_files() {
        let folder = tempfile::tempdir().unwrap();
        let mut file = LogFile::open(folder.path(), "engine").unwrap();
        for _ in 0..12 {
            file.size = FILE_BYTES + 1;
            file.write(b"{}\n");
        }
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), FILES);
    }
}
