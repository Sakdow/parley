//! What happens with the time and after a change of the state: old data leaves, the folders to follow change, an engine
//! without work stops, and the engine stops after the user closes the last window.

use crate::{Shared, Stop, blocking, checkpoints, config, days, previews, repos, rules, sessions, setup};
use core_logic::Fact;
use protocol::*;
use std::{
    collections::BTreeMap,
    path::PathBuf,
    time::{Duration, Instant},
};
use store::limits::PURGE_EVERY;
use tokio::sync::mpsc::UnboundedReceiver;

const MINUTE: Duration = Duration::from_secs(60);
/// The first look at the rules waits, because the user opens the app to work.
const RULES_AFTER: Duration = Duration::from_secs(5 * 60);
/// An engine without a window or a turn has nothing to do after this time. It happens after a window crashes.
const LONELY: Duration = Duration::from_secs(30 * 60);
const TIMINGS_EVERY: Duration = Duration::from_secs(10 * 60);
/// How often the engine looks if the user closed the last window.
const SECOND: Duration = Duration::from_secs(1);

pub async fn run(engine: Shared) {
    let mut purge = Instant::now();
    let mut rules = Instant::now() + RULES_AFTER;
    let mut timings = Instant::now() + TIMINGS_EVERY;
    let mut lonely = None;
    loop {
        tokio::time::sleep(MINUTE).await;
        engine.brain.tell(Fact::MinutePassed);
        tokio::spawn(sessions::keep_limits(engine.clone()));
        let idle = engine.state().settings.claude.idle_mins;
        engine.sessions.close_idle(MINUTE * idle).await;
        engine.loads.save();
        let now = Instant::now();
        if now >= purge {
            purge = now + PURGE_EVERY;
            engine.brain.purge();
            checkpoints::prune(&engine).await;
            let blobs = engine.blobs.clone();
            let age = days(engine.state().settings.keep.outputs_days);
            if let Err(error) = blocking(move || blobs.purge(Timestamp::now(), age)).await {
                tracing::warn!(%error, "the old outputs were not deleted");
            }
            let copies = previews::folder(&engine.options.folder);
            if let Err(error) = blocking(move || previews::sweep(&copies)).await {
                tracing::warn!(%error, "the old copies of images were not deleted");
            }
        }
        if now >= rules {
            rules = now + Duration::from_secs(u64::from(engine.state().settings.rules.check_hours) * 3600);
            rules::check(&engine).await;
        }
        if now >= timings {
            timings = now + TIMINGS_EVERY;
            keep_timings(&engine).await;
        }
        if has_work(&engine) {
            lonely = None;
        } else if *lonely.get_or_insert(now) + LONELY <= now {
            tracing::info!("no window and no work, so the engine stops");
            engine.ask_stop(Stop::WhenIdle);
        }
    }
}

/// The timings of this run join those of its version on the disk.
pub async fn keep_timings(engine: &Shared) {
    let percent = engine.state().settings.slow.slower_percent;
    blocking(move || trace::keep_timings(percent)).await;
}

fn has_work(engine: &Shared) -> bool {
    engine.hub.windows() > 0 || engine.sessions.busy()
}

/// A user who closes the last window stops working, so the engine stops with Claude. A window that comes back within
/// `stop_secs` keeps the work.
pub async fn stop_when_closed(engine: Shared) {
    loop {
        tokio::time::sleep(SECOND).await;
        let wait = Duration::from_secs(engine.state().settings.stop_secs.into());
        if engine.hub.closed_for().is_some_and(|closed| closed >= wait) {
            tracing::info!("the user closed the last window, so the engine stops with its programs");
            engine.ask_stop(Stop::Now);
            return;
        }
    }
}

/// Reacts to the changes that the services must know.
pub async fn follow(engine: Shared, mut changes: UnboundedReceiver<Vec<Change>>, config: config::File) {
    let mut binary: Option<PathBuf> = engine.state().settings.claude.binary.clone();
    let mut needs = setup_part(&engine.state().settings);
    apply(&engine, &engine.state().settings);
    while let Some(changes) = changes.recv().await {
        let (mut folders, mut setup) = (false, false);
        for change in changes {
            match change {
                Change::Workspace(_) | Change::WorkspaceGone(_) | Change::Repo(_) | Change::RepoGone(_) => {
                    folders = true
                }
                Change::Thread(thread) => folders |= thread.archived || thread.cwd.is_some(),
                Change::Settings(settings) => {
                    apply(&engine, &settings);
                    config.settings_changed();
                    let part = setup_part(&settings);
                    setup |= part != needs;
                    needs = part;
                    if settings.claude.binary != binary {
                        binary = settings.claude.binary;
                        let engine = engine.clone();
                        tokio::spawn(async move {
                            sessions::check(&engine).await;
                            setup::check(&engine).await;
                        });
                    }
                }
                _ => {}
            }
        }
        if folders {
            repos::sync(&engine).await;
        }
        if folders || setup {
            let engine = engine.clone();
            tokio::spawn(async move { setup::check(&engine).await });
        }
    }
}

/// The settings that change what the setup finds.
fn setup_part(settings: &Settings) -> (Option<String>, bool, BTreeMap<String, String>) {
    (settings.forge.url.clone(), settings.forge.has_token, settings.code.programs.clone())
}

/// The settings that a service keeps in its own form.
fn apply(engine: &Shared, settings: &Settings) {
    trace::set_detailed(settings.trace);
    engine.code.servers.tools().choose(settings.code.programs.clone());
}
