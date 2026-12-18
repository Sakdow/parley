use crate::lock;
use protocol::{Process, Timestamp};
use serde_json::json;
use std::{
    cell::Cell,
    collections::{BTreeMap, VecDeque},
    fs::File,
    io::{self, BufWriter, Write as _},
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicU32, Ordering},
    },
};

/// About one minute of work. The memory is at most 10 MB.
const SLICES: usize = 100_000;

/// One operation that ended.
#[derive(Debug, Clone, PartialEq)]
pub struct Slice {
    pub name: &'static str,
    pub detail: String,
    pub thread: u32,
    /// Microseconds since the start of the process.
    pub start_us: u64,
    pub took_us: u64,
}

/// The last operations of the process, always on. So a slow moment can be read after it occurred.
#[derive(Default)]
pub struct Recorder {
    slices: Mutex<VecDeque<Slice>>,
}

static NAMES: Mutex<BTreeMap<u32, String>> = Mutex::new(BTreeMap::new());

/// A small number for the current thread. The first call keeps its name.
pub fn thread() -> u32 {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    thread_local!(static ID: Cell<u32> = const { Cell::new(0) });
    ID.with(|id| {
        if id.get() == 0 {
            id.set(NEXT.fetch_add(1, Ordering::Relaxed));
            lock(&NAMES).insert(id.get(), std::thread::current().name().unwrap_or("worker").to_string());
        }
        id.get()
    })
}

impl Recorder {
    pub fn add(&self, slice: Slice) {
        let mut slices = lock(&self.slices);
        if slices.len() == SLICES {
            slices.pop_front();
        }
        slices.push_back(slice);
    }

    /// Writes the trace event format of Chrome. The times are those of the clock, so the traces of two
    /// processes line up in one view.
    pub fn write(&self, path: &Path, process: Process, started: Timestamp) -> io::Result<usize> {
        let slices: Vec<Slice> = lock(&self.slices).iter().cloned().collect();
        let pid = std::process::id();
        let base = started.0.max(0) as u64 * 1000;
        let mut out = BufWriter::new(File::create(path)?);
        let name = format!("{process:?}").to_lowercase();
        write!(out, "[{}", json!({ "ph": "M", "name": "process_name", "pid": pid, "args": { "name": name } }))?;
        for (tid, name) in lock(&NAMES).iter() {
            let line = json!({ "ph": "M", "name": "thread_name", "pid": pid, "tid": tid, "args": { "name": name } });
            write!(out, ",\n{line}")?;
        }
        for slice in &slices {
            let line = json!({
                "ph": "X", "name": slice.name, "pid": pid, "tid": slice.thread,
                "ts": base + slice.start_us, "dur": slice.took_us, "args": { "detail": slice.detail },
            });
            write!(out, ",\n{line}")?;
        }
        writeln!(out, "]")?;
        out.flush()?;
        Ok(slices.len())
    }
}
