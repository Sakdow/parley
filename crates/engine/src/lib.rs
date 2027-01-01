//! The engine: the process that owns the state, the `claude` processes and all that the windows ask.
//!
//! A command goes to the [`brain`], which decides with `core_logic`, writes, then tells the windows. Its effects run in
//! the [`lanes`]. What an effect learns comes back as a fact. The other modules are the services behind the effects and
//! behind the queries.

mod brain;
pub mod bridge;
mod brief;
mod checkpoints;
mod clock;
mod code;
mod config;
mod copies;
mod delivery;
pub mod doctor;
mod effects;
mod engine;
mod entries;
mod files;
mod forge;
mod hub;
mod images;
mod known;
mod lanes;
mod login;
mod memory;
mod notify;
mod previews;
mod prompt;
mod queries;
mod releases;
mod repos;
mod rewind;
mod rules;
mod server;
mod services;
mod sessions;
mod setup;
pub mod shell;
mod tracker;
mod works;

use engine::{Engine, Shared, blocking, days, failed, not_found};
pub use engine::{Options, Stop};

use anyhow::{Context as _, Result};
use protocol::{Command, CommandId, FaultReport, Timestamp};
use std::{
    io,
    sync::{Arc, mpsc},
    time::Duration,
};
use store::Store;
use tokio::sync::{mpsc::unbounded_channel, watch};

/// The process keeps its last effects for this time at most.
const STOP_LIMIT: Duration = Duration::from_secs(6);
/// The time that the clients have to read the last frames.
const LAST_FRAMES: Duration = Duration::from_secs(1);

/// Runs until a client or the clock stops the engine. `false` if another engine has the state folder.
pub async fn run(options: Options, faults: mpsc::Receiver<FaultReport>) -> Result<bool> {
    std::fs::create_dir_all(&options.folder).context("cannot make the state folder")?;
    let link::Seat { listener, lock } = match link::listen(&options.folder) {
        Ok(seat) => seat,
        Err(error) if error.kind() == io::ErrorKind::AddrInUse => return Ok(false),
        Err(error) => return Err(error).context("cannot open the socket"),
    };
    let store = match Store::open(&options.folder, &options.build) {
        Err(error) if error.downcast_ref::<store::TooNew>().is_some() => {
            let Some(refused) = releases::went_back() else { return Err(error) };
            let newer = Store::restore_copy(&options.folder, &refused).context(error)?;
            tracing::warn!(refused, newer = %newer.display(), "the update did not start, so its database is aside");
            Store::open(&options.folder, &options.build)?
        }
        opened => opened?,
    };
    let readers = engine::Readers { path: store.path().to_path_buf(), free: Default::default() };
    let (hub, known) = (Arc::<hub::Hub>::default(), Arc::new(known::Known::open(&options.folder)));
    let state = Arc::default();
    let memory = memory::Memory::new(Arc::clone(&state));
    let (jobs, queue) = unbounded_channel();
    let (seen, changes) = unbounded_channel();
    let seat = brain::Seat { store, state: Arc::clone(&state), hub: hub.clone(), known: known.clone(), jobs, seen };
    let (brain, thinking) = brain::start(seat)?;

    let engine: Shared = Arc::new(Engine {
        started: Timestamp::now(),
        brain,
        state,
        hub,
        known,
        blobs: store::Blobs::new(options.folder.join("blobs")),
        git: git::Git::with_env(options.env.clone()),
        sessions: Default::default(),
        sign_in: Default::default(),
        calls: Default::default(),
        forge: forge::Desk::new(&options.folder, options.token_file),
        tracker: tracker::Desk::new(&options.folder, options.token_file),
        repos: repos::Repos::new(),
        copies: Default::default(),
        files: Default::default(),
        taken: Default::default(),
        loads: rules::Loads::open(&options.folder),
        code: code::Code::new(&options.folder, &options.env, memory.clone()),
        memory,
        prompts: prompts::Prompts::new(&options.config),
        readers,
        tasks: tokio::runtime::Handle::current(),
        stop: watch::Sender::new(Stop::No),
        options,
    });

    engine.memory.watch(&engine);
    // The windows wait for the health of Claude Code and for nothing else.
    tokio::spawn({
        let engine = engine.clone();
        async move {
            sessions::check(&engine).await;
            repos::sync(&engine).await;
            setup::check(&engine).await;
        }
    });
    tokio::spawn(lanes::run(engine.clone(), queue));
    let (config, task) = config::File::new();
    let opened = config::open(&engine, task).await;
    tokio::spawn(config::run(engine.clone(), opened));
    tokio::spawn(clock::follow(engine.clone(), changes, config));
    tokio::spawn(clock::run(engine.clone()));
    tokio::spawn(clock::stop_when_closed(engine.clone()));
    tokio::spawn(clock::end_waits(engine.clone()));
    tokio::spawn(repos::run(engine.clone()));
    tokio::spawn(repos::read_missing(engine.clone()));
    tokio::spawn(code::run(engine.clone()));
    tokio::spawn(forge::watch(engine.clone()));
    tokio::spawn(tracker::watch(engine.clone()));
    tokio::spawn(memory::follow(engine.clone()));
    tokio::spawn(releases::keep(engine.clone()));
    watch_faults(&engine, faults);
    server::start(engine.clone(), listener).context("cannot start the server")?;
    tracing::info!(build = engine.options.build, "the engine is ready");
    tokio::spawn(releases::started());

    wait_for_stop(&engine).await;
    let closed = async {
        engine.sessions.close_all().await;
        engine.code.stop().await;
    };
    if tokio::time::timeout(STOP_LIMIT, closed).await.is_err() {
        tracing::warn!("a program did not stop in time");
    }
    let memory = engine.memory.clone();
    blocking(move || memory.close()).await;
    engine.loads.save();
    clock::keep_timings(&engine).await;
    engine.brain.stop();
    let _ = blocking(move || thinking.join()).await;
    let shared = engine.clone();
    blocking(move || shared.hub.remove_all(LAST_FRAMES)).await;
    let _ = std::fs::remove_file(link::socket_path(&engine.options.folder));
    drop(lock);
    tracing::info!("the engine stopped");
    Ok(true)
}

async fn wait_for_stop(engine: &Shared) {
    let mut stop = engine.stop.subscribe();
    let _ = stop.wait_for(|stop| *stop != Stop::No).await;
    while *stop.borrow() == Stop::WhenIdle && engine.sessions.busy() {
        let _ = tokio::time::timeout(Duration::from_millis(250), stop.changed()).await;
    }
    engine.ask_stop(Stop::Now);
}

/// The errors of the engine go to its own state, like the errors of the windows.
fn watch_faults(engine: &Shared, faults: mpsc::Receiver<FaultReport>) {
    let engine = engine.clone();
    std::thread::spawn(move || {
        for report in trace::take_crashes(&engine.options.folder).into_iter().chain(faults) {
            report_fault(&engine, report);
        }
    });
}

fn report_fault(engine: &Shared, report: FaultReport) {
    engine.brain.command(CommandId::new(), Command::ReportFault(report), |result| {
        if let Err(refusal) = result {
            tracing::warn!(%refusal, "an error was not kept");
        }
    });
}
