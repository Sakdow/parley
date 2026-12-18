//! The memory of the app, and the limits of memory of the programs of the user. One of them that fills the memory
//! stops alone.

use crate::{Shared, blocking, brain};
use core_logic::State;
use group::{Group, Groups};
use protocol::{Heavy, Live, MemoryPoint, MemoryReport, MemoryStop, ProcessMemory, Timestamp};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, PoisonError, RwLock},
    time::Duration,
};
use trace::anomaly::{self, Watch, Watched, Watcher};

/// Two hours, one point a minute.
const KEPT: usize = 120;
const MINUTE: Duration = Duration::from_secs(60);

#[derive(Clone)]
pub struct Memory {
    groups: Groups,
    state: Arc<RwLock<State>>,
    history: Arc<Mutex<VecDeque<MemoryPoint>>>,
    watcher: Arc<Mutex<Watcher>>,
}

impl Memory {
    pub fn new(state: Arc<RwLock<State>>) -> Self {
        Self { groups: Groups::new(link::FOLDER), state, history: Arc::default(), watcher: Arc::default() }
    }

    /// The memory of the engine and of its programs, with the last measure of the window process. It reads files of the
    /// kernel, so it blocks for some milliseconds.
    pub fn report(&self, window: Option<ProcessMemory>) -> MemoryReport {
        let history = self.history.lock().unwrap_or_else(PoisonError::into_inner).iter().copied().collect();
        MemoryReport {
            computer_bytes: trace::memory::computer().unwrap_or(0),
            window,
            engine: trace::memory::usage(),
            programs: self.groups.usage(),
            history,
        }
    }

    /// Reports the memory of the engine when it is not normal.
    fn check(&self, memory: &ProcessMemory) {
        let watch = {
            let settings = &brain::read(&self.state).settings.memory;
            Watch::new(settings.engine, settings)
        };
        let found = self.watcher.lock().unwrap_or_else(PoisonError::into_inner).add(memory.bytes(), &watch);
        for anomaly in found {
            anomaly::report(&anomaly, Watched::Engine, memory);
        }
    }

    fn keep(&self, report: &MemoryReport) -> MemoryPoint {
        let point = MemoryPoint {
            minute: Timestamp::now().0 / 60_000,
            window: report.window.as_ref().map_or(0, ProcessMemory::bytes),
            engine: report.engine.bytes(),
            programs: report.programs.iter().map(|program| program.bytes).sum(),
        };
        let mut history = self.history.lock().unwrap_or_else(PoisonError::into_inner);
        history.push_back(point);
        if history.len() > KEPT {
            history.pop_front();
        }
        point
    }

    /// The group of one start of a program, with the limit of the settings. `None` if the program starts alone.
    pub fn open(&self, program: Heavy) -> Option<Group> {
        let (setting, limit) = {
            let settings = &brain::read(&self.state).settings;
            match &program {
                Heavy::Thread { .. } | Heavy::App => ("claude.memory", settings.claude.memory),
                Heavy::Language { .. } => ("code.language_memory", settings.code.language_memory),
                Heavy::Terminal { .. } | Heavy::Test { .. } | Heavy::Debug { .. } => {
                    ("code.program_memory", settings.code.program_memory)
                }
            }
        };
        self.groups.open(program, setting, limit)
    }

    /// Tells the windows about each program that the memory ends. It also prepares the groups before the first start.
    pub fn watch(&self, engine: &Shared) {
        let engine = Arc::downgrade(engine);
        self.groups.watch(move |stop| {
            if let Some(engine) = engine.upgrade() {
                tell(&engine, stop);
            }
        });
    }

    /// Ends the programs that still run. It blocks for a second at most.
    pub fn close(&self) {
        self.groups.close();
    }
}

/// Keeps one point a minute and writes it in the log. The first point waits a minute, so the windows had the time to
/// give their measure.
pub async fn follow(engine: Shared) {
    let mut minute = tokio::time::interval_at(tokio::time::Instant::now() + MINUTE, MINUTE);
    minute.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        minute.tick().await;
        let (memory, window) = (engine.memory.clone(), engine.hub.window_memory());
        let report = blocking(move || {
            let report = memory.report(window);
            trace::memory::log(&report.engine);
            memory.check(&report.engine);
            report
        })
        .await;
        let point = engine.memory.keep(&report);
        tracing::info!(
            target: "memory",
            window_mb = point.window >> 20,
            engine_mb = point.engine >> 20,
            programs_mb = point.programs >> 20,
            programs = report.programs.len(),
            "memory of the app"
        );
    }
}

fn tell(engine: &Shared, stop: MemoryStop) {
    let MemoryStop { program, limit_mb, setting, whole } = &stop;
    if *whole {
        tracing::error!(code = "memory.full", ?program, ?limit_mb, setting, "The memory ended a program");
    } else {
        tracing::warn!(?program, ?limit_mb, setting, "the memory ended a command of a program");
    }
    engine.live(Live::MemoryFull(stop));
}
