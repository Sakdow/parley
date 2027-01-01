//! Logs, timings, the flight recorder and the errors of the app.
//!
//! Every process calls [`start`] one time. After that, the code only uses `tracing`:
//!
//! - A span measures an operation. Its name goes to the timings and to the flight recorder.
//! - `tracing::error!(code = "store.commit", %error, "The commit failed")` makes a fault. The code is
//!   stable and the message has no value in it.
//! - [`action`] keeps the name of what the user did, so a fault says how the app got there.

pub mod anomaly;
mod fault;
mod log;
pub mod memory;
mod record;
mod scrub;
mod tail;
mod timing;

pub use fault::{crashes, take_crashes};
pub use record::Slice;
pub use scrub::scrub;
pub use tail::{Said, tail};

use protocol::{FaultReport, Process, Timestamp};
use std::{
    collections::{HashSet, VecDeque},
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, PoisonError},
    time::Instant,
};
use tracing::{Event, Level, Subscriber, span};
use tracing_subscriber::{EnvFilter, Layer, layer::Context, prelude::*, registry::LookupSpan, reload};

/// The environment variable that sets the level of the log, for example `store=debug`.
pub const LEVEL_VARIABLE: &str = "APP_LOG";
/// All the operations of the app, also the short ones that only help to find why it is slow.
const DETAILED_LEVEL: &str = "debug,gpui=info,gpui_component=info,wgpu=warn,naga=warn,blade_graphics=warn,hyper=info,reqwest=info,tokio=info,notify=info";
const DEFAULT_LEVEL: &str = "info,gpui=warn,gpui_component=warn,wgpu=warn,naga=warn,blade_graphics=warn";
const TRAIL: usize = 20;
const TIMINGS: &str = "timings";

pub struct Options {
    pub process: Process,
    /// Version and commit.
    pub build: String,
    /// The folder of the logs and of the crash reports.
    pub folder: PathBuf,
    /// Receives each fault. A fault that repeats comes at most one time each second, with its number.
    pub faults: Box<dyn FnMut(FaultReport) + Send>,
}

struct Trace {
    process: Process,
    build: String,
    folder: PathBuf,
    epoch: Instant,
    started: Timestamp,
    recorder: record::Recorder,
    timings: timing::Timings,
    trail: Mutex<VecDeque<&'static str>>,
    /// The operations that this run reported as slower.
    slower: Mutex<HashSet<String>>,
    worker: log::Worker,
    level: OnceLock<Box<dyn Fn(bool) + Send + Sync>>,
}

static TRACE: OnceLock<Arc<Trace>> = OnceLock::new();

/// Keeps the log open. The last lines go to the disk when it drops.
pub struct Guard(Arc<Trace>);

impl Drop for Guard {
    fn drop(&mut self) {
        self.0.worker.flush();
    }
}

/// Starts the traces of this process. A second call does nothing.
pub fn start(options: Options) -> io::Result<Guard> {
    if let Some(trace) = TRACE.get() {
        return Ok(Guard(trace.clone()));
    }
    let Options { process, build, folder, faults } = options;
    std::fs::create_dir_all(&folder)?;
    let trace = Arc::new(Trace {
        worker: log::Worker::start(&folder, process, faults)?,
        process,
        build,
        folder,
        epoch: Instant::now(),
        started: Timestamp::now(),
        recorder: record::Recorder::default(),
        timings: timing::Timings::default(),
        trail: Mutex::default(),
        slower: Mutex::default(),
        level: OnceLock::new(),
    });
    let chosen = EnvFilter::try_from_env(LEVEL_VARIABLE);
    let free = chosen.is_err();
    let (filter, handle) = reload::Layer::new(chosen.unwrap_or_else(|_| EnvFilter::new(DEFAULT_LEVEL)));
    if free {
        let set = move |on| drop(handle.reload(EnvFilter::new(if on { DETAILED_LEVEL } else { DEFAULT_LEVEL })));
        let _ = trace.level.set(Box::new(set));
    }
    let layer = Collect(trace.clone()).with_filter(filter);
    if tracing_subscriber::registry().with(layer).try_init().is_err() {
        return Err(io::Error::other("another subscriber reads the traces"));
    }
    let _ = TRACE.set(trace.clone());
    fault::catch_panics(trace.clone());
    Ok(Guard(trace))
}

/// Follows the setting « detailed traces ». The level of the environment wins.
pub fn set_detailed(on: bool) {
    if let Some(set) = TRACE.get().and_then(|trace| trace.level.get()) {
        set(on);
    }
}

/// Keeps the name of an action of the user.
pub fn action(name: &'static str) {
    if let Some(trace) = TRACE.get() {
        let mut trail = lock(&trace.trail);
        if trail.len() == TRAIL {
            trail.pop_front();
        }
        trail.push_back(name);
    }
}

/// Name, count, median and 99th percentile in microseconds of each span.
pub fn timings() -> Vec<(String, u64, u64, u64)> {
    TRACE.get().map(|t| t.timings.read()).unwrap_or_default()
}

/// Keeps the timings of this run with those of its version, then compares each run with the version before. An
/// operation that became slower by more than `percent` in two runs is an error of the app, one time in each run. A
/// debug build is slow everywhere, so it keeps nothing.
pub fn keep_timings(percent: u32) {
    let Some(trace) = TRACE.get().filter(|_| !cfg!(debug_assertions) && percent > 0) else { return };
    let folder = trace.folder.join(TIMINGS).join(format!("{:?}", trace.process).to_lowercase());
    match timing::keep(&trace.timings, &folder, &trace.build, trace.started.0, percent) {
        Ok(Some(timing::Slower { name, before_us, now_us })) => {
            if lock(&trace.slower).insert(name.clone()) {
                let part = name.as_str();
                tracing::error!(code = "trace.slower", part, before_us, now_us, "This version is slower");
            }
        }
        Ok(None) => {}
        Err(error) => tracing::warn!(%error, "the timings were not kept"),
    }
}

/// Adds a duration that no span measured, for example a frame.
pub fn measure(name: &'static str, start: Instant, end: Instant) {
    if let Some(trace) = TRACE.get() {
        trace.keep(name, String::new(), start, end);
    }
}

/// Writes the flight recorder to a file that <https://ui.perfetto.dev> opens.
pub fn dump(path: &Path) -> io::Result<usize> {
    let trace = TRACE.get().ok_or_else(|| io::Error::other("the traces did not start"))?;
    trace.recorder.write(path, trace.process, trace.started)
}

/// The folder of the logs of this process.
pub fn folder() -> Option<PathBuf> {
    TRACE.get().map(|t| t.folder.clone())
}

pub fn flush() {
    if let Some(trace) = TRACE.get() {
        trace.worker.flush();
    }
}

impl Trace {
    fn keep(&self, name: &'static str, detail: String, start: Instant, end: Instant) {
        let took = end.saturating_duration_since(start);
        self.timings.add(name, took);
        self.recorder.add(Slice {
            name,
            detail,
            thread: record::thread(),
            start_us: start.saturating_duration_since(self.epoch).as_micros() as u64,
            took_us: took.as_micros() as u64,
        });
    }

    fn trail(&self) -> Vec<String> {
        lock(&self.trail).iter().map(|name| name.to_string()).collect()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Collect(Arc<Trace>);

struct Opened {
    at: Instant,
    fields: log::Fields,
}

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for Collect {
    fn on_new_span(&self, attributes: &span::Attributes<'_>, id: &span::Id, cx: Context<'_, S>) {
        let mut fields = log::Fields::default();
        attributes.record(&mut fields);
        if let Some(span) = cx.span(id) {
            span.extensions_mut().insert(Opened { at: Instant::now(), fields });
        }
    }

    fn on_record(&self, id: &span::Id, values: &span::Record<'_>, cx: Context<'_, S>) {
        if let Some(span) = cx.span(id)
            && let Some(opened) = span.extensions_mut().get_mut::<Opened>()
        {
            values.record(&mut opened.fields);
        }
    }

    fn on_close(&self, id: span::Id, cx: Context<'_, S>) {
        let Some(span) = cx.span(&id) else { return };
        let Some(opened) = span.extensions_mut().remove::<Opened>() else { return };
        self.0.keep(span.name(), opened.fields.line(), opened.at, Instant::now());
    }

    fn on_event(&self, event: &Event<'_>, cx: Context<'_, S>) {
        if log::is_worker() {
            return;
        }
        let mut fields = log::Fields::default();
        event.record(&mut fields);
        let mut spans = Vec::new();
        let mut thread = fields.get("thread").map(str::to_string);
        if let Some(scope) = cx.event_scope(event) {
            for span in scope.from_root() {
                spans.push(span.name().to_string());
                if let Some(opened) = span.extensions().get::<Opened>()
                    && let Some(id) = opened.fields.get("thread")
                {
                    thread = Some(id.to_string());
                }
            }
        }
        let meta = event.metadata();
        self.0.worker.line(log::Line {
            at: Timestamp::now().0,
            level: meta.level().as_str(),
            target: meta.target(),
            place: meta.file().map(|file| format!("{file}:{}", meta.line().unwrap_or(0))),
            spans: &spans,
            fields: &fields,
        });
        if *meta.level() == Level::ERROR {
            self.0.worker.fault(fault::from_event(&self.0, meta, &fields, spans, thread));
        }
    }
}
